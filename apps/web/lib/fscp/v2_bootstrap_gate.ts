/**
 * UI-independent logic of the FCS-2 v2 bootstrap gate (`FCS2-5a`, web slice 60a).
 *
 * The gate answers one question on chat entry and after a failed send: does this browser hold v2
 * device material for the account, and if not, which bootstrap flow applies? The decision matrix
 * maps the server account FSM onto a closed action, the probe reads the local store without
 * mutating it, and the submit orchestration runs step-up and the kernel bootstrap in the frozen
 * order. Copy, layout and React stay out of this module; the Messages shell wiring is slice 60b.
 */

import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2BootstrapOutcome,
} from "@flora/client-core/fscp/v2";
import { apiRequestStepUp, isStepUpTwoFactorChallenge, type StepUpResult } from "@/lib/auth";
import type { MsgE2EState } from "@/lib/messaging_api";
import { bootstrapV2Epoch, type V2BootstrapParams } from "./v2_bootstrap";

/** Server account FSM states the gate understands. */
export type V2BootstrapGateState = MsgE2EState["state"];

/**
 * One-time pre-keys a genesis device publishes.
 *
 * A device with an empty pool cannot be leased: `GET .../pre-key` has no OPK to reserve and the
 * sender has no other source of the recipient bundle, so the first contact would never start.
 * 16 keeps the published bundle (~18 KiB fixed + ~1.5 KiB per key) well under the 128 KiB limit.
 */
export const V2_GENESIS_ONE_TIME_PREKEY_COUNT = 16;

/** Fresh genesis OPK ids for the bootstrap request, in pool order. */
export function buildGenesisOneTimePreKeyIds(newUuid: () => string): string[] {
  return Array.from({ length: V2_GENESIS_ONE_TIME_PREKEY_COUNT }, () => newUuid());
}

/** Closed action of the gate for one account state and one local-material answer. */
export type V2BootstrapGateAction =
  | "none"
  | "bootstrap-new"
  | "bootstrap-step-up"
  | "recovery-required"
  | "wait"
  | "frozen"
  | "provisioning"
  | "awaiting-device"
  | "enroll-step-up"
  | "provision-password"
  | "provisioning-error";

/**
 * Map the account state and the local v2 material onto the gate action.
 *
 * `not_initialized` always starts the first-epoch flow regardless of material: a pending attempt
 * resumes inside the kernel. The account stays `active` after a v1 cutover, so the local material
 * is the discriminator there. `locked`/`active_new_epoch` without material need account recovery,
 * which is staged until a recovery session can be issued.
 */
export function decideV2BootstrapGate(
  state: V2BootstrapGateState | null | undefined,
  hasLocalMaterial: boolean,
): V2BootstrapGateAction {
  switch (state) {
    case null:
    case undefined:
      return "none";
    case "frozen":
      return "frozen";
    case "recovering":
    case "rotating":
      return "wait";
    case "not_initialized":
      return "bootstrap-new";
    case "active":
      return hasLocalMaterial ? "none" : "bootstrap-step-up";
    case "locked":
    case "active_new_epoch":
      return hasLocalMaterial ? "none" : "recovery-required";
    default:
      // A state newer than this bridge has no gate action yet.
      return "none";
  }
}

/** The read-only facade surface the material probe needs. */
export type V2MaterialFacade = { deviceBundle(): Record<string, unknown> };

/**
 * Whether `ownerUserUuid` holds usable v2 device material in the local store.
 *
 * Only `deviceBundle()` is called: the probe must neither create material nor persist. A
 * `missingDeviceMaterial` facade failure is the expected "no material" answer; every other error
 * propagates unchanged so the caller keeps the gate in its unknown branch.
 */
export async function probeLocalV2Material(
  ownerUserUuid: string,
  getFacade: (ownerUserUuid: string) => Promise<V2MaterialFacade>,
): Promise<boolean> {
  const facade = await getFacade(ownerUserUuid);
  try {
    facade.deviceBundle();
    return true;
  } catch (error) {
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial
    ) {
      return false;
    }
    throw error;
  }
}

/** What the gate UI knows about the attempted bootstrap. */
export type V2BootstrapSubmitInput = {
  state: V2BootstrapGateState;
  ownerUserUuid: string;
  deviceUuid: string;
  passphrase: string;
  uxConfirmationId: string;
  /** Fresh account-recovery session for `locked`/`active_new_epoch`. */
  accountRecoverySessionId?: string;
  /** Pre-acquired fresh step-up token for `active`; skips the password exchange when present. */
  stepUpToken?: string;
  password?: string;
  twoFactorCode?: string;
};

/** Closed outcome of {@link submitV2Bootstrap}. */
export type V2BootstrapSubmitResult =
  | { status: "bootstrapped"; newKeyEpochId: string }
  | { status: "requiresTwoFactor"; error?: string }
  | { status: "rejected"; code: string }
  | { status: "recovery-required" }
  | { status: "unsupported-state" }
  | { status: "invalid-input"; error: string };

/** Injectable seams of the submit orchestration; production uses the live clients. */
export type V2BootstrapSubmitDeps = {
  /** Fresh-auth exchange; defaults to {@link apiRequestStepUp}. */
  requestStepUp?: (password: string, twoFactorCode?: string) => Promise<StepUpResult>;
  /** Kernel first-epoch flow; defaults to {@link bootstrapV2Epoch}. */
  bootstrap?: (params: V2BootstrapParams) => Promise<FscpV2BootstrapOutcome>;
  /** Genesis one-time pre-key id source; defaults to `crypto.randomUUID`. */
  newPreKeyId?: () => string;
};

function invalidInput(error: string): V2BootstrapSubmitResult {
  return { status: "invalid-input", error };
}

function fromBootstrapOutcome(outcome: FscpV2BootstrapOutcome): V2BootstrapSubmitResult {
  return outcome.status === "bootstrapped"
    ? { status: "bootstrapped", newKeyEpochId: outcome.newKeyEpochId }
    : { status: "rejected", code: outcome.code };
}

/**
 * Run the bootstrap flow the gate decided on.
 *
 * `not_initialized` creates the first epoch without step-up and passes `stepUpToken: null`.
 * `active` first exchanges the account password (+ optional TOTP code) for a step-up token and
 * only then bootstraps; a 2FA challenge ends the attempt without touching the kernel.
 * `locked`/`active_new_epoch` bootstrap only with a fresh account-recovery session and pass
 * `stepUpToken: null`; without a session the attempt ends as `recovery-required`.
 * `recovering`, `rotating` and `frozen` are outside this flow; all of them return without a
 * dependency call. The passphrase travels verbatim; no credential appears in a returned message.
 */
export async function submitV2Bootstrap(
  input: V2BootstrapSubmitInput,
  deps: V2BootstrapSubmitDeps = {},
): Promise<V2BootstrapSubmitResult> {
  const ownerUserUuid = input.ownerUserUuid.trim();
  const deviceUuid = input.deviceUuid.trim();
  const uxConfirmationId = input.uxConfirmationId.trim();
  if (!ownerUserUuid) return invalidInput("Не указан аккаунт.");
  if (!deviceUuid) return invalidInput("Не указан идентификатор устройства.");
  if (!uxConfirmationId) return invalidInput("Не подтверждено создание новой эпохи.");
  if (input.passphrase.trim().length === 0) return invalidInput("Введите парольную фразу.");

  const oneTimePreKeyIds = buildGenesisOneTimePreKeyIds(
    deps.newPreKeyId ?? (() => crypto.randomUUID()),
  );

  switch (input.state) {
    case "not_initialized": {
      const outcome = await (deps.bootstrap ?? bootstrapV2Epoch)({
        ownerUserUuid,
        passphrase: input.passphrase,
        uxConfirmationId,
        deviceUuid,
        oneTimePreKeyIds,
        stepUpToken: null,
      });
      return fromBootstrapOutcome(outcome);
    }
    case "active": {
      const providedToken = input.stepUpToken?.trim() ?? "";
      let stepUpToken: string;
      if (providedToken.length > 0) {
        stepUpToken = providedToken;
      } else {
        const password = input.password;
        if (password === undefined || password.trim().length === 0) {
          return invalidInput("Введите пароль.");
        }
        const stepUp = await (deps.requestStepUp ?? apiRequestStepUp)(
          password,
          input.twoFactorCode,
        );
        if (isStepUpTwoFactorChallenge(stepUp)) {
          return stepUp.error === undefined
            ? { status: "requiresTwoFactor" }
            : { status: "requiresTwoFactor", error: stepUp.error };
        }
        stepUpToken = stepUp.stepUpToken;
      }
      const outcome = await (deps.bootstrap ?? bootstrapV2Epoch)({
        ownerUserUuid,
        passphrase: input.passphrase,
        uxConfirmationId,
        deviceUuid,
        oneTimePreKeyIds,
        stepUpToken,
      });
      return fromBootstrapOutcome(outcome);
    }
    case "locked":
    case "active_new_epoch": {
      const accountRecoverySessionId = input.accountRecoverySessionId?.trim() ?? "";
      if (accountRecoverySessionId.length === 0) return { status: "recovery-required" };
      const outcome = await (deps.bootstrap ?? bootstrapV2Epoch)({
        ownerUserUuid,
        passphrase: input.passphrase,
        uxConfirmationId,
        deviceUuid,
        oneTimePreKeyIds,
        accountRecoverySessionId,
        stepUpToken: null,
      });
      return fromBootstrapOutcome(outcome);
    }
    case "recovering":
    case "rotating":
    case "frozen":
      return { status: "unsupported-state" };
    default:
      return { status: "unsupported-state" };
  }
}
