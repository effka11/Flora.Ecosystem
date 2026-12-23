/**
 * Portable v2 device-activation choreographer (§3.2 active bundle, D30).
 *
 * Takes a device whose approval row was already recorded, confirms the approval over the injected
 * HTTP port, reads the public §3.2 active bundle over the FFI `deviceBundles` command, validates it
 * and hands exactly that active bundle to the injected PUT port. The server stores the bundle and
 * the device becomes active; nothing is cached, stored or retried here.
 *
 * Only the two injected ports touch the outside world: the native FFI `deviceBundles` command and
 * {@link FscpV2ActivationApi} (approval read, one active-bundle PUT and, after a revision conflict,
 * one active-device read). The HTTP and storage adapters live in the host (`apps/mobile/lib`), so
 * this layer stays import-free of HTTP, Expo and React Native and runs in node vitest and in Hermes.
 */

import type { FscpV2DeviceBundlesRequest } from "./bridge";
import type { FscpV2Commands } from "./v2";
import { FscpV2HostError } from "./v2_host";

/** `bundleRevision` of a §3.2 active bundle; the server stores revisions strictly upward. */
export const FSCP_V2_ACTIVATION_BUNDLE_REVISION = 1;

/** Server codes that map to an outcome instead of a generic activation rejection. */
export const FSCP_V2_ACTIVATION_CODES = {
  approvalNotFound: "messaging.e2e.devices.approval_not_found",
  bundleRevisionConflict: "messaging.e2e.devices.bundle_revision_conflict",
  notAllowedInAccountState: "messaging.e2e.devices.not_allowed_in_current_account_state",
} as const;

/** Everything the caller knows before activation: one approved device and its epoch. */
export type FscpV2ActivationParams = Readonly<{
  ownerUserUuid: string;
  deviceUuid: string;
  keyEpochId: string;
}>;

/** One device listed as active in the current v2 primary epoch. */
type FscpV2ActivationDeviceRef = Readonly<{ deviceUuid: string; deviceKeyId: string }>;

/** Result of reading the account's active devices; `null` epoch means the account is not bootstrapped. */
type FscpV2ActivationActiveDevices =
  | Readonly<{
      ok: true;
      primaryKeyEpochId: string | null;
      devices: readonly FscpV2ActivationDeviceRef[];
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** HTTP-facing port; the host owns the transport, retries and response decoding. */
export type FscpV2ActivationApi = {
  getApproval(
    deviceUuid: string,
  ): Promise<Readonly<{ ok: true }> | Readonly<{ ok: false; status: number; code: string | null }>>;
  getActiveDevices(ownerUserUuid: string): Promise<FscpV2ActivationActiveDevices>;
  putActiveBundle(
    params: Readonly<{
      keyEpochId: string;
      deviceUuid: string;
      bundle: Record<string, unknown>;
    }>,
  ): Promise<Readonly<{ ok: true }> | Readonly<{ ok: false; status: number; code: string | null }>>;
};

/** Reason one active bundle was refused before upload. */
type FscpV2ActivationInvalidReason =
  | "shape"
  | "revision"
  | "owner"
  | "device"
  | "epoch"
  | "identity";

/** Terminal verdict of one activation attempt; only `active` means the bundle was stored. */
export type FscpV2ActivationOutcome =
  | { kind: "active" }
  | { kind: "not-approved" }
  | { kind: "invalid-bundle"; reason: FscpV2ActivationInvalidReason }
  | { kind: "conflict"; code: string | null }
  | { kind: "account-state"; code: string | null }
  | { kind: "rejected"; stage: "approval" | "bundle" | "devices"; status: number; code: string | null };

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
    throw malformed(`activation params require a non-empty ${field}`);
  }
}

/**
 * Reject bad ids before the approval read, so a typo fails without an HTTP or FFI side effect.
 */
function validateActivationParams(params: FscpV2ActivationParams): void {
  requireNonBlankString(params.ownerUserUuid, "ownerUserUuid");
  requireNonBlankString(params.deviceUuid, "deviceUuid");
  requireNonBlankString(params.keyEpochId, "keyEpochId");
}

/** The active bundle carries the account identity and its signatures; both parts are required. */
function hasAccountIdentity(value: unknown): boolean {
  if (
    !isRecord(value) ||
    !isNonBlankString(value.ed25519PublicKeyBase64Url) ||
    !isNonBlankString(value.mlDsa65PublicKeyBase64Url)
  ) {
    return false;
  }
  const signature = value.signature;
  return (
    isRecord(signature) &&
    isNonBlankString(signature.ed25519Base64Url) &&
    isNonBlankString(signature.mlDsa65Base64Url)
  );
}

type ActiveBundleValidation =
  | Readonly<{ ok: true; bundle: Record<string, unknown> }>
  | Readonly<{ ok: false; reason: FscpV2ActivationInvalidReason }>;

/**
 * Validate the public active bundle against this activation.
 *
 * A bundle that fails any shape, revision, owner, device, epoch or account-identity check is never
 * uploaded, so the server cannot bind this device to another owner, device or epoch through a
 * stale native bundle. The returned bundle is the exact object received; it is never rebuilt.
 */
function validateActiveBundle(
  active: unknown,
  expected: FscpV2ActivationParams,
): ActiveBundleValidation {
  if (!isRecord(active)) {
    return { ok: false, reason: "shape" };
  }
  if (active.bundleRevision !== FSCP_V2_ACTIVATION_BUNDLE_REVISION) {
    return { ok: false, reason: "revision" };
  }
  const {
    userUuid: bundleUserUuid,
    deviceUuid: bundleDeviceUuid,
    keyEpochId: bundleKeyEpochId,
    deviceKeyId: bundleDeviceKeyId,
  } = active;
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
  if (!hasAccountIdentity(active.accountIdentity)) {
    return { ok: false, reason: "identity" };
  }
  return { ok: true, bundle: active };
}

/**
 * Bind the choreographer to its two ports.
 *
 * Flow: approval read -> `deviceBundles` -> active-bundle validation -> one `putActiveBundle`.
 * A revision conflict triggers one active-device read: the device already in the list means an
 * earlier PUT succeeded and the outcome is `active`; otherwise the conflict is reported. FFI and
 * transport errors are not caught, so a broken native command or request rejects the attempt
 * unchanged.
 */
export function createFscpV2Activation(
  commands: Pick<FscpV2Commands, "deviceBundles">,
  api: FscpV2ActivationApi,
): { activate(params: FscpV2ActivationParams): Promise<FscpV2ActivationOutcome> } {
  const activate = async (params: FscpV2ActivationParams): Promise<FscpV2ActivationOutcome> => {
    validateActivationParams(params);

    const approval = await api.getApproval(params.deviceUuid);
    if (!approval.ok) {
      if (
        approval.status === 404 &&
        approval.code === FSCP_V2_ACTIVATION_CODES.approvalNotFound
      ) {
        return { kind: "not-approved" };
      }
      return {
        kind: "rejected",
        stage: "approval",
        status: approval.status,
        code: approval.code,
      };
    }

    const bundlesRequest: FscpV2DeviceBundlesRequest = { ownerUserUuid: params.ownerUserUuid };
    const bundles = await commands.deviceBundles(bundlesRequest);

    const validation = validateActiveBundle(bundles.activeBundle, params);
    if (!validation.ok) {
      return { kind: "invalid-bundle", reason: validation.reason };
    }

    const uploaded = await api.putActiveBundle({
      keyEpochId: params.keyEpochId,
      deviceUuid: params.deviceUuid,
      bundle: validation.bundle,
    });
    if (uploaded.ok) {
      return { kind: "active" };
    }
    if (uploaded.code === FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict) {
      const active = await api.getActiveDevices(params.ownerUserUuid);
      if (!active.ok) {
        return {
          kind: "rejected",
          stage: "devices",
          status: active.status,
          code: active.code,
        };
      }
      const deviceNorm = normalizeId(params.deviceUuid);
      if (active.devices.some((device) => normalizeId(device.deviceUuid) === deviceNorm)) {
        return { kind: "active" };
      }
      return { kind: "conflict", code: uploaded.code };
    }
    if (uploaded.code === FSCP_V2_ACTIVATION_CODES.notAllowedInAccountState) {
      return { kind: "account-state", code: uploaded.code };
    }
    return { kind: "rejected", stage: "bundle", status: uploaded.status, code: uploaded.code };
  };

  return { activate };
}
