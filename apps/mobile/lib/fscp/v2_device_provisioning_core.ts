/**
 * Portable v2 device-provisioning choreographer for login.
 *
 * Drives one installation through the v2 device lifecycle over the injected host and HTTP fetch:
 * check the local material and the server lifecycle status, enroll a pending bundle when the
 * server does not know this device, apply the device-to-device recovery envelope when the store
 * is waiting and finally upload the active bundle. An already-active device, an unbootstrapped
 * account and every terminal refusal are reported as stable verdicts; nothing here throws, logs
 * secrets or retries.
 *
 * Only the injected ports touch the outside world: the lazy host (`FscpV2Host`) and the
 * fetch-shaped seam (`deps.fetchImpl`, `authFetch` by default inside the host adapters). The
 * portable modules are imported by source, never through the Expo bindings, so this layer runs
 * in node vitest and inside Hermes.
 */

import type { FscpV2DeviceBundlesDto } from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import type { V2DeviceBootstrapResult } from "./v2_device_bootstrap";
import { createV2DeviceHost } from "./v2_device_host";
import { createV2DeviceLinking } from "./v2_device_linking_core";
import { createV2DeviceRecovery } from "./v2_device_recovery";
import { getV2EnrollmentPrimaryEpoch } from "./v2_enrollment_api";
import { getV2DeviceBundle, getV2RecoveryEnvelope } from "./v2_recovery_api";

/** Terminal verdict of one provisioning attempt; `failed` never carries an exception or a body. */
export type V2DeviceProvisioningResult =
  | { kind: "unavailable" }
  | { kind: "already-active" }
  | { kind: "pending" }
  | { kind: "active" }
  | { kind: "needs-bootstrap" }
  | {
      kind: "failed";
      stage:
        | "params"
        | "material"
        | "enroll"
        | "epoch"
        | "bootstrap"
        | "recovery"
        | "activate"
        | "unexpected";
      code: string | null;
    };

/** Seams of one provisioning attempt: the lazy host, the installation identifier and transport. */
export type V2DeviceProvisioningDeps = Readonly<{
  host: () => FscpV2Host | null;
  deviceUuid: () => string;
  fetchImpl?: (path: string, init?: RequestInit) => Promise<Response>;
  /** Creates the first v2 epoch for an account that has none; absent keeps `needs-bootstrap`. */
  bootstrapEpoch?: (ownerUserUuid: string, deviceUuid: string) => Promise<V2DeviceBootstrapResult>;
}>;

type V2DeviceProvisioningStage = Extract<
  V2DeviceProvisioningResult,
  { kind: "failed" }
>["stage"];

function failed(
  stage: V2DeviceProvisioningStage,
  code: string | null,
): V2DeviceProvisioningResult {
  return { kind: "failed", stage, code };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isNonBlankString(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0;
}

/** IDs compare case-insensitively, matching the native UUID canonicalization and the host facade. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/**
 * Check that the pending bundle beside the local material belongs to this device and to the
 * server's current primary epoch.
 *
 * A foreign epoch or device needs a rekey instead of a silent overwrite, and an unreadable shape
 * is malformed. Returns `null` when the pending bundle is consistent.
 */
function checkPendingBundle(
  pending: Record<string, unknown>,
  expected: Readonly<{ keyEpochId: string; deviceUuid: string }>,
): V2DeviceProvisioningResult | null {
  const pendingEpoch = pending.keyEpochId;
  const pendingDevice = pending.deviceUuid;
  if (typeof pendingEpoch !== "string" || typeof pendingDevice !== "string") {
    return failed("material", "malformed");
  }
  if (
    normalizeId(pendingEpoch) !== normalizeId(expected.keyEpochId) ||
    normalizeId(pendingDevice) !== normalizeId(expected.deviceUuid)
  ) {
    return failed("material", "rekey-required");
  }
  return null;
}

/**
 * Bind the provisioning choreographer to its host and transport seams.
 *
 * Flow: probe local material (a throwing probe means "no material") -> check the server primary
 * epoch and published bundle when material exists -> skip enrollment for an active device or a
 * pending server bundle, enroll otherwise -> read the recovery envelope, source bundle and apply
 * command -> upload the active bundle through the activation host. Every unexpected exception is
 * caught and reported as `failed` with stage `unexpected`; ids are trimmed before use, and the
 * device UUID is taken once from `deps.deviceUuid()` for every stage of one attempt.
 */
export function createV2DeviceProvisioning(deps: V2DeviceProvisioningDeps): {
  provision(ownerUserUuid: string): Promise<V2DeviceProvisioningResult>;
} {
  const provision = async (ownerUserUuid: string): Promise<V2DeviceProvisioningResult> => {
    try {
      const owner = typeof ownerUserUuid === "string" ? ownerUserUuid.trim() : "";
      if (owner.length === 0) {
        return failed("params", null);
      }

      const host = deps.host();
      if (host === null) {
        return { kind: "unavailable" };
      }

      const deviceUuid = deps.deviceUuid();
      if (!isNonBlankString(deviceUuid)) {
        return failed("params", null);
      }
      const device = deviceUuid;

      // The host API takes the owner id, while the enrollment choreographer receives request objects.
      const deviceHost = createV2DeviceHost(
        {
          ensureMaterial: (request) => host.ensureMaterial(request),
          deviceBundles: (request) => host.deviceBundles(request.ownerUserUuid),
          signDeviceApproval: (request) => host.signDeviceApproval(request),
        },
        { ...(deps.fetchImpl ? { fetchImpl: deps.fetchImpl } : {}) },
      );
      const linking = createV2DeviceLinking(deviceHost, { deviceUuid: () => device });
      const recovery = createV2DeviceRecovery(host, {
        getRecoveryEnvelope: (params) => getV2RecoveryEnvelope(params, deps.fetchImpl),
        getDeviceBundle: (params) => getV2DeviceBundle(params, deps.fetchImpl),
      });

      const bootstrap = async (): Promise<V2DeviceProvisioningResult> => {
        if (deps.bootstrapEpoch === undefined) {
          return { kind: "needs-bootstrap" };
        }
        try {
          const outcome = await deps.bootstrapEpoch(owner, device);
          if (outcome.kind === "bootstrapped") {
            return { kind: "active" };
          }
          if (outcome.kind === "rejected" || outcome.kind === "failed") {
            return failed("bootstrap", outcome.code);
          }
          return failed("bootstrap", null);
        } catch {
          return failed("bootstrap", null);
        }
      };

      let keyEpochId: string | null = null;

      let bundles: FscpV2DeviceBundlesDto | null = null;
      try {
        bundles = await host.deviceBundles(owner);
      } catch {
        bundles = null;
      }

      if (bundles !== null) {
        const primary = await getV2EnrollmentPrimaryEpoch(owner, deps.fetchImpl);
        if (!primary.ok) {
          return failed("epoch", primary.code ?? null);
        }
        const primaryKeyEpochId = primary.primaryKeyEpochId;
        if (primaryKeyEpochId === null) {
          return bootstrap();
        }

        const pending = bundles.pendingBundle;
        if (!isRecord(pending)) {
          return failed("material", "malformed");
        }
        const mismatch = checkPendingBundle(pending, {
          keyEpochId: primaryKeyEpochId,
          deviceUuid: device,
        });
        if (mismatch !== null) {
          return mismatch;
        }

        const read = await getV2DeviceBundle(
          { keyEpochId: primaryKeyEpochId, deviceUuid: device },
          deps.fetchImpl,
        );
        if (!read.ok) {
          return failed("enroll", read.code ?? null);
        }
        if (read.found) {
          if (read.status === "active") {
            return { kind: "already-active" };
          }
          if (read.status === "revoked") {
            return failed("material", "revoked");
          }
          keyEpochId = primaryKeyEpochId;
        }
      }

      if (keyEpochId === null) {
        const outcome = await linking.enrollThisDevice(owner);
        if (outcome.kind === "needs-bootstrap") {
          return bootstrap();
        }
        if (outcome.kind !== "pending") {
          if (
            outcome.kind === "conflict" ||
            outcome.kind === "account-state" ||
            outcome.kind === "rejected"
          ) {
            return failed("enroll", outcome.code ?? outcome.kind);
          }
          return failed("enroll", outcome.kind);
        }

        const enrolled = await host.deviceBundles(owner);
        const pending = enrolled.pendingBundle;
        if (!isRecord(pending)) {
          return failed("material", "malformed");
        }
        const pendingEpoch = pending.keyEpochId;
        const pendingDevice = pending.deviceUuid;
        if (
          !isNonBlankString(pendingEpoch) ||
          !isNonBlankString(pendingDevice) ||
          normalizeId(pendingDevice) !== normalizeId(device)
        ) {
          return failed("material", "malformed");
        }
        keyEpochId = pendingEpoch;
      }

      const epoch = keyEpochId;
      const recovered = await recovery.recover({
        ownerUserUuid: owner,
        keyEpochId: epoch,
        deviceUuid: device,
      });
      if (recovered.kind === "waiting") {
        return { kind: "pending" };
      }
      if (recovered.kind === "rejected") {
        return failed("recovery", recovered.code ?? recovered.stage);
      }

      const activated = await deviceHost.activateDevice({
        ownerUserUuid: owner,
        deviceUuid: device,
        keyEpochId: epoch,
      });
      if (activated.kind === "active") {
        return { kind: "active" };
      }
      if (
        activated.kind === "rejected" ||
        activated.kind === "conflict" ||
        activated.kind === "account-state"
      ) {
        return failed("activate", activated.code ?? activated.kind);
      }
      return failed("activate", activated.kind);
    } catch {
      return failed("unexpected", null);
    }
  };

  return { provision };
}
