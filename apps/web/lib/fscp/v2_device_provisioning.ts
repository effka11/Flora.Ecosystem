/**
 * Runtime composition of the automatic web v2 device provisioning.
 *
 * One pass: reads the account FSM state, runs the portable existing-epoch lifecycle
 * ({@link provisionV2DeviceOnce}), auto-bootstraps the first epoch for `not_initialized` using the
 * account password as the backup passphrase, and reports a closed UI-facing verdict. Overlapping
 * triggers for the same owner share one in-flight pass. It never throws, never logs secrets and
 * never returns a token or password.
 *
 * `active` legacy accounts without a v2 primary epoch need an explicit data-loss confirmation, so
 * this runtime reports `bootstrap-required` instead of silently creating a new epoch.
 */

import { FSCP_V2_FACADE_ERROR_CODES, FscpV2FacadeError } from "@flora/client-core/fscp/v2";
import type { MsgE2EState } from "@/lib/messaging_api";
import { msgGetE2EState } from "@/lib/messaging_api";
import {
  getV2DeviceApprovalV2,
  getV2DeviceBundleV2,
  getV2RecoveryEnvelopeV2,
} from "@/lib/messaging_d2d_v2_api";
import { getUserDevicesV2 } from "@/lib/messaging_e2e_v2_api";
import { putV2DeviceBundleV2 } from "@/lib/messaging_epochs_v2_api";
import { apiGetSecurityStatus } from "@/lib/auth";
import { bootstrapV2InitialAccount } from "./v2_auto_bootstrap";
import { peekV2AccountPassword } from "./v2_account_password_store";
import { createWebFscpTransport } from "./transport";
import { postV2AutoApproveConsent } from "./v2_auto_approve_consent";
import { getOrCreateV2DeviceUuid } from "./v2_device_identity";
import {
  provisionV2DeviceOnce,
  type V2ProvisioningCoreResult,
  type V2WebProvisioningStage,
} from "./v2_device_provisioning_core";
import { emitV2ProvisioningEvent, subscribeV2ProvisioningEvents } from "./v2_provisioning_events";
import { clearV2StepUp, peekV2StepUp } from "./v2_step_up_store";
import { getV2Facade } from "./v2_facade";
import { syncV2HistoryBackupForOwner } from "./v2_history_backup";
import type { V2BootstrapSubmitResult } from "./v2_bootstrap_gate";

export type { V2ProvisioningEvent } from "./v2_provisioning_events";
export { subscribeV2ProvisioningEvents } from "./v2_provisioning_events";

/** UI-facing failure stage (core stages plus the state/bootstrap reads). */
export type V2WebProvisioningFailureStage = V2WebProvisioningStage | "state" | "bootstrap";

/** Closed runtime verdict of one provisioning pass. */
export type V2WebProvisioningOutcome =
  | Readonly<{ kind: "active" }>
  | Readonly<{
      kind: "pending";
      keyEpochId: string;
      consent: "registered" | "needs-step-up" | "failed";
    }>
  | Readonly<{ kind: "bootstrap-required"; state: "active"; requiresStepUp: boolean }>
  | Readonly<{ kind: "password-required"; purpose: "restore" | "bootstrap" }>
  | Readonly<{ kind: "recovery-required" }>
  | Readonly<{ kind: "wait" }>
  | Readonly<{ kind: "frozen" }>
  | Readonly<{ kind: "unsupported" }>
  | Readonly<{ kind: "failed"; stage: V2WebProvisioningFailureStage; code: string | null }>;

/** Injectable seams of the runtime; production uses the live clients below. */
export type V2WebProvisioningRuntimeDeps = Readonly<{
  readState: () => Promise<Pick<MsgE2EState, "state">>;
  provisionOnce: (ownerUserUuid: string) => Promise<V2ProvisioningCoreResult>;
  bootstrapInitial: (
    ownerUserUuid: string,
    accountPassword: string,
  ) => Promise<V2BootstrapSubmitResult>;
  getAccountPassword: (ownerUserUuid: string) => string | null;
  hasLocalMaterial: (ownerUserUuid: string) => Promise<boolean>;
  peekStepUpToken: (ownerUserUuid: string) => string | null;
  emit: (ownerUserUuid: string, event: "active" | "pending") => void;
  /** Best-effort history backup sync after the device is active; never rejects. */
  syncHistory: (ownerUserUuid: string) => Promise<void>;
}>;

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

async function liveProvisionOnce(owner: string): Promise<V2ProvisioningCoreResult> {
  return provisionV2DeviceOnce({
    ownerUserUuid: owner,
    deviceUuid: getOrCreateV2DeviceUuid,
    getFacade: getV2Facade,
    getDevices: (ownerUserUuid) => getUserDevicesV2(ownerUserUuid),
    getDeviceBundle: (params) => getV2DeviceBundleV2(params),
    putDeviceBundle: (params) => putV2DeviceBundleV2(params),
    getApproval: (deviceUuid) => getV2DeviceApprovalV2(deviceUuid),
    getRecoveryEnvelope: (params) => getV2RecoveryEnvelopeV2(params),
    postConsent: (params) => postV2AutoApproveConsent(params),
    peekStepUpToken: (ownerUserUuid) => peekV2StepUp(ownerUserUuid),
    clearStepUpToken: (ownerUserUuid) => clearV2StepUp(ownerUserUuid),
    getRequireNewDeviceApproval: (ownerUserUuid) =>
      apiGetSecurityStatus().then((status) => status.requireNewDeviceApproval),
    getAccountPassword: (ownerUserUuid) => peekV2AccountPassword(ownerUserUuid),
    setTransport: (facade) =>
      facade.setTransport(
        createWebFscpTransport(undefined, { deviceUuid: getOrCreateV2DeviceUuid }),
      ),
  });
}

async function liveHasLocalMaterial(ownerUserUuid: string): Promise<boolean> {
  try {
    const facade = await getV2Facade(ownerUserUuid);
    facade.deviceBundle();
    return true;
  } catch (error) {
    if (
      error instanceof FscpV2FacadeError &&
      error.code === FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial
    ) {
      return false;
    }
    return false;
  }
}

const liveDeps: V2WebProvisioningRuntimeDeps = {
  readState: () => msgGetE2EState(),
  provisionOnce: liveProvisionOnce,
  bootstrapInitial: (owner, accountPassword) =>
    bootstrapV2InitialAccount({ ownerUserUuid: owner, password: accountPassword }),
  getAccountPassword: (owner) => peekV2AccountPassword(owner),
  hasLocalMaterial: liveHasLocalMaterial,
  peekStepUpToken: (owner) => peekV2StepUp(owner),
  emit: (owner, event) => emitV2ProvisioningEvent(owner, event),
  syncHistory: (owner) => syncV2HistoryBackupForOwner(owner),
};

/**
 * Create a provisioning runtime over injected seams.
 *
 * The returned `provisionV2DeviceForOwner` / `retryV2DeviceProvisioning` share an in-flight map
 * keyed by the normalized owner and never reject.
 */
export function createV2WebProvisioningRuntime(
  overrides: Partial<V2WebProvisioningRuntimeDeps> = {},
): {
  provisionV2DeviceForOwner: (ownerUserUuid: string) => Promise<V2WebProvisioningOutcome>;
  retryV2DeviceProvisioning: (ownerUserUuid: string) => Promise<V2WebProvisioningOutcome>;
} {
  const deps: V2WebProvisioningRuntimeDeps = { ...liveDeps, ...overrides };
  const inFlight = new Map<string, Promise<V2WebProvisioningOutcome>>();

  async function run(ownerUserUuid: string): Promise<V2WebProvisioningOutcome> {
    const owner = normalizeOwner(ownerUserUuid);
    if (!owner) return { kind: "failed", stage: "params", code: null };

    let serverState: MsgE2EState["state"];
    try {
      serverState = (await deps.readState()).state;
    } catch {
      return { kind: "failed", stage: "state", code: null };
    }

    try {
      switch (serverState) {
        case "recovering":
        case "rotating":
          return { kind: "wait" };
        case "frozen":
          return { kind: "frozen" };
        case "locked":
          return { kind: "recovery-required" };
        case "active":
        case "active_new_epoch":
        case "not_initialized":
          break;
        default:
          return { kind: "unsupported" };
      }

      const core = await deps.provisionOnce(owner);
      if (core.kind === "active") {
        deps.emit(owner, "active");
        void deps.syncHistory(owner).catch(() => undefined);
        return { kind: "active" };
      }
      if (core.kind === "pending") {
        deps.emit(owner, "pending");
        return core;
      }
      if (core.kind === "password-required") {
        return { kind: "password-required", purpose: core.purpose };
      }
      if (core.kind === "failed") {
        return { kind: "failed", stage: core.stage, code: core.code };
      }

      // core.kind === "needs-bootstrap": account has no v2 primary epoch.
      if (serverState === "not_initialized") {
        const accountPassword = deps.getAccountPassword(owner);
        if (accountPassword === null || accountPassword.trim().length === 0) {
          return { kind: "password-required", purpose: "bootstrap" };
        }
        let bootstrapped: V2BootstrapSubmitResult;
        try {
          bootstrapped = await deps.bootstrapInitial(owner, accountPassword);
        } catch {
          return { kind: "failed", stage: "bootstrap", code: null };
        }
        if (bootstrapped.status === "bootstrapped") {
          deps.emit(owner, "active");
          void deps.syncHistory(owner).catch(() => undefined);
          return { kind: "active" };
        }
        if (bootstrapped.status === "rejected") {
          return { kind: "failed", stage: "bootstrap", code: bootstrapped.code };
        }
        return { kind: "failed", stage: "bootstrap", code: bootstrapped.status };
      }
      if (serverState === "active_new_epoch") {
        return { kind: "recovery-required" };
      }

      // Active account without a v2 primary epoch: explicit data-loss confirmation is required.
      return {
        kind: "bootstrap-required",
        state: "active",
        requiresStepUp: deps.peekStepUpToken(owner) === null,
      };
    } catch {
      return { kind: "failed", stage: "unexpected", code: null };
    }
  }

  const provision = (ownerUserUuid: string): Promise<V2WebProvisioningOutcome> => {
    const owner = normalizeOwner(ownerUserUuid);
    if (!owner) return Promise.resolve({ kind: "failed", stage: "params", code: null });
    const existing = inFlight.get(owner);
    if (existing !== undefined) return existing;
    const created = run(owner).finally(() => {
      if (inFlight.get(owner) === created) inFlight.delete(owner);
    });
    inFlight.set(owner, created);
    return created;
  };

  return {
    provisionV2DeviceForOwner: provision,
    retryV2DeviceProvisioning: provision,
  };
}

const defaultRuntime = createV2WebProvisioningRuntime();

/**
 * One automatic provisioning attempt for `ownerUserUuid`; overlapping calls share the in-flight
 * result. Never rejects.
 */
export function provisionV2DeviceForOwner(
  ownerUserUuid: string,
): Promise<V2WebProvisioningOutcome> {
  return defaultRuntime.provisionV2DeviceForOwner(ownerUserUuid);
}

/** Background retry alias sharing the same in-flight attempt and never rejecting. */
export function retryV2DeviceProvisioning(
  ownerUserUuid: string,
): Promise<V2WebProvisioningOutcome> {
  return defaultRuntime.retryV2DeviceProvisioning(ownerUserUuid);
}
