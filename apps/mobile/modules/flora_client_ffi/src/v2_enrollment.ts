/**
 * Portable v2 pending-enrollment choreographer.
 *
 * Takes a device whose v2 primary epoch already exists, generates or reads its native material
 * for that epoch, reads the public §3.2 pending bundle over the FFI `deviceBundles` command,
 * validates it and hands exactly that pending bundle to the injected HTTP port. The active bundle
 * is never uploaded from here, and nothing is cached, stored or retried.
 *
 * Only the two injected ports touch the outside world: the native FFI commands
 * (`ensureMaterial`, `deviceBundles`) and {@link FscpV2EnrollmentApi} (primary epoch read plus one
 * pending-bundle PUT). The HTTP and storage adapters live in the host (`apps/mobile/lib`), so this
 * layer stays import-free of HTTP, Expo and React Native and runs in node vitest and in Hermes.
 */

import type {
  FscpV2DeviceBundlesRequest,
  FscpV2MaterialEnsureRequest,
} from "./bridge";
import type { FscpV2Commands } from "./v2";
import { FscpV2HostError } from "./v2_host";

/** One-time pre-key ids one pending enrollment generates; the material and bundle share the pool. */
export const FSCP_V2_ENROLLMENT_OPK_COUNT = 16;

/** First `bundleRevision` of a pending §3.2 bundle; the server stores revisions strictly upward. */
export const FSCP_V2_ENROLLMENT_BUNDLE_REVISION = 1;

/** Server codes that map to an outcome instead of a generic upload rejection. */
export const FSCP_V2_ENROLLMENT_CODES = {
  bundleRevisionConflict: "messaging.e2e.devices.bundle_revision_conflict",
  notAllowedInAccountState: "messaging.e2e.devices.not_allowed_in_current_account_state",
} as const;

/** Everything the caller knows before enrollment: one device and its pre-key ids. */
export type FscpV2EnrollmentParams = Readonly<{
  ownerUserUuid: string;
  deviceUuid: string;
  signedPreKeyId: string;
  oneTimePreKeyIds: readonly string[];
}>;

/** Result of reading the account's primary v2 epoch; `null` means the account is not bootstrapped. */
export type FscpV2EnrollmentPrimaryEpoch =
  | Readonly<{ ok: true; primaryKeyEpochId: string | null }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** HTTP-facing port; the host owns the transport, retries and response decoding. */
export type FscpV2EnrollmentApi = {
  getPrimaryEpoch(ownerUserUuid: string): Promise<FscpV2EnrollmentPrimaryEpoch>;
  putPendingBundle(params: Readonly<{
    keyEpochId: string;
    deviceUuid: string;
    bundle: Record<string, unknown>;
  }>): Promise<Readonly<{ ok: true }> | Readonly<{ ok: false; status: number; code: string | null }>>;
};

/** Terminal verdict of one enrollment attempt; only `pending` means the bundle was stored. */
export type FscpV2EnrollmentOutcome =
  | Readonly<{ kind: "pending" }>
  | Readonly<{ kind: "needs-bootstrap" }>
  | Readonly<{ kind: "rekey-required"; serverEpoch: string; localEpoch: string | null }>
  | Readonly<{ kind: "invalid-bundle"; reason: string }>
  | Readonly<{ kind: "account-state"; code: string | null }>
  | Readonly<{ kind: "conflict"; code: string | null }>
  | Readonly<{ kind: "rejected"; stage: "primary-epoch" | "upload"; status: number; code: string | null }>;

function malformed(detail: string): FscpV2HostError {
  return new FscpV2HostError(`flora-client-ffi: ${detail}`);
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

function requireNonBlankString(value: unknown, field: string): void {
  if (!isNonBlankString(value)) {
    throw malformed(`enrollment params require a non-empty ${field}`);
  }
}

/**
 * Reject bad ids before the primary-epoch read, so a typo fails without an HTTP or FFI side effect.
 *
 * The OPK list must match the generated pool exactly: {@link FSCP_V2_ENROLLMENT_OPK_COUNT}
 * entries, every id non-blank and none repeated. Uniqueness is case-insensitive for the same
 * reason the material comparison is normalized.
 */
function validateEnrollmentParams(params: FscpV2EnrollmentParams): void {
  requireNonBlankString(params.ownerUserUuid, "ownerUserUuid");
  requireNonBlankString(params.deviceUuid, "deviceUuid");
  requireNonBlankString(params.signedPreKeyId, "signedPreKeyId");

  if (!Array.isArray(params.oneTimePreKeyIds)) {
    throw malformed("enrollment params require a oneTimePreKeyIds array");
  }
  if (params.oneTimePreKeyIds.length !== FSCP_V2_ENROLLMENT_OPK_COUNT) {
    throw malformed(
      `enrollment params require exactly ${FSCP_V2_ENROLLMENT_OPK_COUNT} one-time pre-key ids`,
    );
  }

  const seen = new Set<string>();
  params.oneTimePreKeyIds.forEach((id, index) => {
    if (!isNonBlankString(id)) {
      throw malformed(`enrollment params oneTimePreKeyIds[${index}] is blank`);
    }
    const normalized = normalizeId(id);
    if (seen.has(normalized)) {
      throw malformed(`enrollment params repeat the one-time pre-key id ${id}`);
    }
    seen.add(normalized);
  });
}

type PendingBundleValidation =
  | Readonly<{ ok: true; bundle: Record<string, unknown> }>
  | Readonly<{ ok: false; reason: string }>;

/**
 * Validate the public pending bundle against this enrollment.
 *
 * A pending bundle carries `deviceSignature` only: `accountIdentity` must be absent, not `null`
 * (§3.2/D30). A bundle that fails any identity, revision or shape check is never uploaded, so the
 * server cannot bind this device to another owner, device or epoch through a stale bundle.
 */
function validatePendingBundle(
  pending: unknown,
  expected: Readonly<{ ownerUserUuid: string; deviceUuid: string; keyEpochId: string }>,
): PendingBundleValidation {
  if (!isRecord(pending)) {
    return { ok: false, reason: "shape" };
  }
  const {
    userUuid: bundleUserUuid,
    deviceUuid: bundleDeviceUuid,
    keyEpochId: bundleKeyEpochId,
    deviceKeyId: bundleDeviceKeyId,
  } = pending;
  if (
    !isNonBlankString(bundleUserUuid) ||
    !isNonBlankString(bundleDeviceUuid) ||
    !isNonBlankString(bundleKeyEpochId) ||
    !isNonBlankString(bundleDeviceKeyId)
  ) {
    return { ok: false, reason: "shape" };
  }
  if (normalizeId(bundleUserUuid) !== normalizeId(expected.ownerUserUuid)) {
    return { ok: false, reason: "owner" };
  }
  if (normalizeId(bundleDeviceUuid) !== normalizeId(expected.deviceUuid)) {
    return { ok: false, reason: "device" };
  }
  if (normalizeId(bundleKeyEpochId) !== normalizeId(expected.keyEpochId)) {
    return { ok: false, reason: "epoch" };
  }
  if (pending.bundleRevision !== FSCP_V2_ENROLLMENT_BUNDLE_REVISION) {
    return { ok: false, reason: "revision" };
  }
  if (Object.prototype.hasOwnProperty.call(pending, "accountIdentity")) {
    return { ok: false, reason: "accountIdentity" };
  }
  return { ok: true, bundle: pending };
}

/**
 * Bind the choreographer to its two ports.
 *
 * Flow: primary epoch read -> `ensureMaterial` for the server epoch -> material device/epoch check
 * -> `deviceBundles` -> pending validation -> one `putPendingBundle`. A server epoch mismatch stops
 * before the bundle read and never wipes local material: rekey is the caller's decision. FFI and
 * transport errors are not caught, so a broken native command rejects the attempt unchanged.
 */
export function createFscpV2Enrollment(
  commands: Pick<FscpV2Commands, "ensureMaterial" | "deviceBundles">,
  api: FscpV2EnrollmentApi,
): { enroll(params: FscpV2EnrollmentParams): Promise<FscpV2EnrollmentOutcome> } {
  const enroll = async (params: FscpV2EnrollmentParams): Promise<FscpV2EnrollmentOutcome> => {
    validateEnrollmentParams(params);

    const primary = await api.getPrimaryEpoch(params.ownerUserUuid);
    if (!primary.ok) {
      return {
        kind: "rejected",
        stage: "primary-epoch",
        status: primary.status,
        code: primary.code,
      };
    }
    const serverEpoch = primary.primaryKeyEpochId;
    if (serverEpoch === null) {
      return { kind: "needs-bootstrap" };
    }

    const materialRequest: FscpV2MaterialEnsureRequest = {
      ownerUserUuid: params.ownerUserUuid,
      deviceUuid: params.deviceUuid,
      keyEpochId: serverEpoch,
      signedPreKeyId: params.signedPreKeyId,
      oneTimePreKeyIds: [...params.oneTimePreKeyIds],
    };
    const material = await commands.ensureMaterial(materialRequest);

    // Live material belongs to another account epoch or device: never overwrite or wipe it here.
    const localEpoch = material.keyEpochId ?? null;
    if (
      !material.hasMaterial ||
      localEpoch === null ||
      normalizeId(material.deviceUuid) !== normalizeId(params.deviceUuid) ||
      normalizeId(localEpoch) !== normalizeId(serverEpoch)
    ) {
      return { kind: "rekey-required", serverEpoch, localEpoch };
    }

    const bundlesRequest: FscpV2DeviceBundlesRequest = { ownerUserUuid: params.ownerUserUuid };
    const bundles = await commands.deviceBundles(bundlesRequest);

    const validation = validatePendingBundle(bundles.pendingBundle, {
      ownerUserUuid: params.ownerUserUuid,
      deviceUuid: params.deviceUuid,
      keyEpochId: serverEpoch,
    });
    if (!validation.ok) {
      return { kind: "invalid-bundle", reason: validation.reason };
    }

    const uploaded = await api.putPendingBundle({
      keyEpochId: serverEpoch,
      deviceUuid: params.deviceUuid,
      bundle: validation.bundle,
    });
    if (uploaded.ok) {
      return { kind: "pending" };
    }
    if (uploaded.code === FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict) {
      return { kind: "conflict", code: uploaded.code };
    }
    if (uploaded.code === FSCP_V2_ENROLLMENT_CODES.notAllowedInAccountState) {
      return { kind: "account-state", code: uploaded.code };
    }
    return { kind: "rejected", stage: "upload", status: uploaded.status, code: uploaded.code };
  };

  return { enroll };
}
