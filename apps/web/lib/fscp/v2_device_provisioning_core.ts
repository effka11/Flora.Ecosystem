/**
 * Portable web device-provisioning choreographer for an account with an existing v2 primary epoch.
 *
 * Mirrors the mobile lifecycle without native FFI: probes the sealed facade material, ensures the
 * device material for the server primary epoch, publishes the pending §3.2 bundle when the server
 * does not know this device yet, registers the auto-approve consent with a fresh step-up token,
 * applies the stored D2D recovery envelope from an active source device and publishes the active
 * bundle. Every outside call is injected; this module owns no HTTP, storage, React or wasm imports
 * (only types and error classes), so it runs in node tests and in the browser bundle.
 *
 * Every failure maps onto the closed result union and never throws. No token or key material is
 * logged or placed into a returned message.
 */

import { isApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2Facade,
} from "@flora/client-core/fscp/v2";
import type { V2DeviceApprovalReadV2, V2DeviceBundleReadV2, V2RecoveryEnvelopeReadV2 } from "../messaging_d2d_v2_api";
import type { UserDevicesV2 } from "../messaging_e2e_v2_api";
import type { PutV2DeviceBundleResult } from "../messaging_epochs_v2_api";
import type { V2AutoApproveConsentResult } from "./v2_auto_approve_consent";

/** One-time pre-key ids of a web pending enrollment (same pool size as mobile). */
export const V2_WEB_ENROLL_ONE_TIME_PREKEY_COUNT = 16;

/** Server codes that classify a bundle PUT refusal. */
export const V2_WEB_BUNDLE_CODES = Object.freeze({
  bundleRevisionConflict: "messaging.e2e.devices.bundle_revision_conflict",
  notAllowedInAccountState: "messaging.e2e.devices.not_allowed_in_current_account_state",
} as const);

/** Stable stage names of a failed provisioning attempt. */
export type V2WebProvisioningStage =
  | "params"
  | "material"
  | "epoch"
  | "bundle"
  | "enroll"
  | "backup"
  | "approve"
  | "recovery"
  | "source"
  | "apply"
  | "activate"
  | "unexpected";

/** Consent registration outcome of a pending device. */
export type V2ConsentStatus = "registered" | "needs-step-up" | "failed";

/** Closed terminal verdict of one provisioning pass over the existing v2 lifecycle. */
export type V2ProvisioningCoreResult =
  | Readonly<{ kind: "active" }>
  | Readonly<{ kind: "pending"; keyEpochId: string; consent: V2ConsentStatus }>
  | Readonly<{ kind: "needs-bootstrap" }>
  | Readonly<{ kind: "password-required"; purpose: "restore" }>
  | Readonly<{
      kind: "failed";
      stage: V2WebProvisioningStage;
      code: string | null;
      status?: number;
    }>;

/** Injectable seams of one provisioning pass. */
export type V2ProvisioningCoreDeps = Readonly<{
  ownerUserUuid: string;
  deviceUuid: () => string;
  getFacade: (ownerUserUuid: string) => Promise<FscpV2Facade>;
  getDevices: (ownerUserUuid: string) => Promise<UserDevicesV2>;
  getDeviceBundle: (params: Readonly<{ keyEpochId: string; deviceUuid: string }>) => Promise<V2DeviceBundleReadV2>;
  putDeviceBundle: (
    params: Readonly<{
      keyEpochId: string;
      deviceUuid: string;
      bundle: Record<string, unknown>;
    }>,
  ) => Promise<PutV2DeviceBundleResult>;
  getApproval: (deviceUuid: string) => Promise<V2DeviceApprovalReadV2>;
  getRecoveryEnvelope: (
    params: Readonly<{ keyEpochId: string; deviceUuid: string }>,
  ) => Promise<V2RecoveryEnvelopeReadV2>;
  postConsent?: (
    params: Readonly<{ keyEpochId: string; deviceUuid: string; stepUpToken: string }>,
  ) => Promise<V2AutoApproveConsentResult>;
  /** Auth-owned new-device approval setting; omitted means approval is required. */
  getRequireNewDeviceApproval?: (ownerUserUuid: string) => Promise<boolean>;
  /** In-memory account password stashed by the login/account-recovery flow. */
  getAccountPassword?: (ownerUserUuid: string) => string | null;
  /** Install the host transport before the password-based backup call. */
  setTransport?: (facade: FscpV2Facade) => void;
  peekStepUpToken: (ownerUserUuid: string) => string | null;
  clearStepUpToken: (ownerUserUuid: string) => void;
  newUuid?: () => string;
  nowUnixSeconds?: () => number;
}>;

type FailedResult = Extract<V2ProvisioningCoreResult, { kind: "failed" }>;

const FACADE_ERROR_NAMES: ReadonlyMap<number, string> = new Map(
  Object.entries(FSCP_V2_FACADE_ERROR_CODES).map(([name, code]) => [code, name] as const),
);

function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function failure(
  stage: V2WebProvisioningStage,
  code: string | null,
  status?: number,
): FailedResult {
  return status === undefined
    ? { kind: "failed", stage, code }
    : { kind: "failed", stage, code, status };
}

function facadeFailure(stage: V2WebProvisioningStage, error: unknown): FailedResult {
  if (error instanceof FscpV2FacadeError) {
    const code =
      error.code === null ? null : (FACADE_ERROR_NAMES.get(error.code) ?? `fscp.v2.${error.code}`);
    return failure(stage, code);
  }
  return failure(stage, null);
}

function apiFailure(stage: V2WebProvisioningStage, error: unknown): FailedResult {
  if (isApiRequestError(error)) return failure(stage, error.code ?? null, error.status);
  return failedFromThrown(stage, error);
}

function failedFromThrown(stage: V2WebProvisioningStage, error: unknown): FailedResult {
  if (error instanceof FscpV2FacadeError) return facadeFailure(stage, error);
  if (isApiRequestError(error)) return failure(stage, error.code ?? null, error.status);
  return failure(stage, null);
}

function isMissingMaterial(error: unknown): boolean {
  return (
    error instanceof FscpV2FacadeError &&
    error.code === FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial
  );
}

function nonBlank(value: unknown): string | null {
  return typeof value === "string" && value.trim().length > 0 ? value.trim() : null;
}

/**
 * Run one provisioning pass for `deps.ownerUserUuid`.
 *
 * The returned verdict is closed; the function catches every thrown failure into `failed`. A
 * blank owner/device, a foreign/old local material, a revoked or mismatched pending row and any
 * HTTP/facade refusal stop before the next side effect.
 */
export async function provisionV2DeviceOnce(
  deps: V2ProvisioningCoreDeps,
): Promise<V2ProvisioningCoreResult> {
  try {
    const owner = typeof deps.ownerUserUuid === "string" ? deps.ownerUserUuid.trim() : "";
    if (!owner) return failure("params", null);
    const deviceRaw = deps.deviceUuid();
    const device = typeof deviceRaw === "string" ? deviceRaw.trim() : "";
    if (!device) return failure("params", null);

    let facade: FscpV2Facade;
    try {
      facade = await deps.getFacade(owner);
    } catch (error) {
      return failedFromThrown("material", error);
    }

    let localBundle: Record<string, unknown> | null = null;
    try {
      localBundle = facade.deviceBundle();
    } catch (error) {
      if (!isMissingMaterial(error)) return facadeFailure("material", error);
    }

    let devices: UserDevicesV2;
    try {
      devices = await deps.getDevices(owner);
    } catch (error) {
      return apiFailure("epoch", error);
    }
    const primary = devices.primaryKeyEpochId?.trim() ?? "";
    if (!primary) return { kind: "needs-bootstrap" };

    let hadLocalForTarget = false;
    if (localBundle !== null) {
      const localEpoch = nonBlank(localBundle.keyEpochId);
      const localDevice = nonBlank(localBundle.deviceUuid);
      if (localEpoch === null || localDevice === null) return failure("material", "malformed");
      if (
        normalizeId(localDevice) !== normalizeId(device) ||
        normalizeId(localEpoch) !== normalizeId(primary)
      ) {
        return failure("material", "rekey-required");
      }
      hadLocalForTarget = true;
    }

    let serverBundle: V2DeviceBundleReadV2;
    try {
      serverBundle = await deps.getDeviceBundle({ keyEpochId: primary, deviceUuid: device });
    } catch (error) {
      return apiFailure("bundle", error);
    }
    if (serverBundle.found) {
      if (serverBundle.status === "active") {
        if (!hadLocalForTarget) return failure("material", "active-local-missing");
        // An untrusted active device becomes trusted after approval; retry the key-backup
        // restore on the next provisioning pass once the password is still in memory.
        const password = deps.getAccountPassword?.(owner) ?? null;
        if (password !== null && password.trim().length > 0 && deps.setTransport !== undefined) {
          try {
            deps.setTransport(facade);
            await facade.restoreKeyBackup({ password, primaryKeyEpochId: primary });
            await facade.persist();
          } catch {
            // Still untrusted or backup missing: stay active without history keys.
          }
        }
        return { kind: "active" };
      }
      if (serverBundle.status === "revoked") return failure("material", "revoked");
      if (!hadLocalForTarget) return failure("material", "pending-material-mismatch");
    }

    if (!hadLocalForTarget && !serverBundle.found) {
      const newUuid = deps.newUuid ?? (() => crypto.randomUUID());
      const oneTimePreKeyIds = Array.from({ length: V2_WEB_ENROLL_ONE_TIME_PREKEY_COUNT }, () =>
        newUuid(),
      );
      let material: ReturnType<FscpV2Facade["ensureMaterial"]>;
      try {
        material = facade.ensureMaterial({
          ownerUserUuid: owner,
          deviceUuid: device,
          keyEpochId: primary,
          signedPreKeyId: newUuid(),
          oneTimePreKeyIds,
        });
        if (
          !material.hasMaterial ||
          normalizeId(material.ownerUserUuid) !== normalizeId(owner) ||
          normalizeId(material.deviceUuid) !== normalizeId(device) ||
          normalizeId(material.keyEpochId) !== normalizeId(primary)
        ) {
          return failure("material", "mismatch");
        }
        await facade.persist();
      } catch (error) {
        return facadeFailure("material", error);
      }
    }

    if (!serverBundle.found) {
      let pending: Record<string, unknown>;
      try {
        pending = facade.pendingDeviceBundle();
      } catch (error) {
        return facadeFailure("material", error);
      }
      let uploaded: PutV2DeviceBundleResult;
      try {
        uploaded = await deps.putDeviceBundle({ keyEpochId: primary, deviceUuid: device, bundle: pending });
      } catch (error) {
        return apiFailure("enroll", error);
      }
      if (!uploaded.ok) {
        return failure("enroll", uploaded.code ?? `status_${uploaded.status}`, uploaded.status);
      }
    }

    let requireApproval = true;
    if (deps.getRequireNewDeviceApproval !== undefined) {
      try {
        requireApproval = await deps.getRequireNewDeviceApproval(owner);
      } catch {
        requireApproval = true;
      }
    }
    if (!requireApproval) {
      const password = deps.getAccountPassword?.(owner) ?? null;
      if (password === null || password.trim().length === 0) {
        return { kind: "password-required", purpose: "restore" };
      }
      try {
        deps.setTransport?.(facade);
        await facade.restoreKeyBackup({ password, primaryKeyEpochId: primary });
        await facade.persist();
      } catch (error) {
        return facadeFailure("backup", error);
      }
      return uploadActiveBundle(deps, facade, owner, primary, device);
    }

    let consent: V2ConsentStatus = "needs-step-up";
    if (deps.postConsent !== undefined) {
      const token = deps.peekStepUpToken(owner);
      if (token !== null && token.trim().length > 0) {
        try {
          const registered = await deps.postConsent({
            keyEpochId: primary,
            deviceUuid: device,
            stepUpToken: token,
          });
          if (registered.ok) {
            consent = "registered";
          } else if (registered.status === 403) {
            deps.clearStepUpToken(owner);
            consent = "needs-step-up";
          } else {
            consent = "failed";
          }
        } catch {
          consent = "failed";
        }
      }
    }

    let envelopeRead: V2RecoveryEnvelopeReadV2;
    try {
      envelopeRead = await deps.getRecoveryEnvelope({ keyEpochId: primary, deviceUuid: device });
    } catch (error) {
      return apiFailure("recovery", error);
    }
    if (!envelopeRead.found) {
      return { kind: "pending", keyEpochId: primary, consent };
    }

    let sourceBundle: V2DeviceBundleReadV2;
    try {
      sourceBundle = await deps.getDeviceBundle({
        keyEpochId: primary,
        deviceUuid: envelopeRead.sourceDeviceUuid,
      });
    } catch (error) {
      return apiFailure("source", error);
    }
    if (!sourceBundle.found) return failure("source", "source_not_found");
    if (sourceBundle.status !== "active") return failure("source", "source_not_active");

    const nowUnixSeconds = deps.nowUnixSeconds ?? (() => Math.floor(Date.now() / 1000));
    try {
      await facade.applyD2dEnvelope({
        recoveryRequestId: envelopeRead.recoveryRequestId,
        sourceDeviceUuid: envelopeRead.sourceDeviceUuid,
        expiresAtUnixSeconds: envelopeRead.expiresAtUnixSeconds,
        nowUnixSeconds: nowUnixSeconds(),
        envelope: envelopeRead.envelope,
        sourceBundle: sourceBundle.bundle,
      });
      await facade.persist();
    } catch (error) {
      return facadeFailure("apply", error);
    }

    let approval: V2DeviceApprovalReadV2;
    try {
      approval = await deps.getApproval(device);
    } catch (error) {
      return apiFailure("activate", error);
    }
    if (!approval.found) return failure("activate", "approval_not_found");

    return uploadActiveBundle(deps, facade, owner, primary, device);
  } catch {
    return failure("unexpected", null);
  }
}

async function uploadActiveBundle(
  deps: V2ProvisioningCoreDeps,
  facade: FscpV2Facade,
  owner: string,
  primary: string,
  device: string,
): Promise<V2ProvisioningCoreResult> {
  let activeBundle: Record<string, unknown>;
  try {
    activeBundle = facade.activeDeviceBundle();
  } catch (error) {
    return facadeFailure("activate", error);
  }
  let activated: PutV2DeviceBundleResult;
  try {
    activated = await deps.putDeviceBundle({
      keyEpochId: primary,
      deviceUuid: device,
      bundle: activeBundle,
    });
  } catch (error) {
    return apiFailure("activate", error);
  }
  if (activated.ok) return { kind: "active" };
  if (activated.code === V2_WEB_BUNDLE_CODES.bundleRevisionConflict) {
    let current: UserDevicesV2;
    try {
      current = await deps.getDevices(owner);
    } catch (error) {
      return apiFailure("activate", error);
    }
    if (current.devices.some((entry) => normalizeId(entry.deviceUuid) === normalizeId(device))) {
      return { kind: "active" };
    }
    return failure("activate", activated.code, activated.status);
  }
  return failure("activate", activated.code ?? `status_${activated.status}`, activated.status);
}

/** Bind {@link provisionV2DeviceOnce} to its dependency object. */
export function createV2DeviceProvisioning(deps: V2ProvisioningCoreDeps): {
  provision(ownerUserUuid: string): Promise<V2ProvisioningCoreResult>;
} {
  return {
    provision: (ownerUserUuid) => provisionV2DeviceOnce({ ...deps, ownerUserUuid }),
  };
}
