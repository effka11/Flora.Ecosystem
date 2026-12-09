/**
 * Portable v2 send-recipient preparation (`FCS2-5b`, mobile slice).
 *
 * Turns the recipient's server device list into one verified {@link FscpV2HostRecipientPlan} per
 * active device: every device gets exactly one pre-key lease, and the leased bundle is checked
 * against the recipient, the requested device and the lease descriptor before `v2_host.sendText`
 * establishes sessions and builds the envelope (`fscp_v2.md` §3.3/§4 step 0, D55).
 *
 * A single failed lease or trust check aborts the whole batch with a `bundle` outcome, so a caller
 * never mixes a freshly leased one-time pre-key with a bundle from a different issuance. Nothing
 * here decrypts, sends, caches, stores or retries; the HTTP adapter lives in the host
 * (`apps/mobile/lib`), so this layer stays import-free of HTTP, Expo and React Native and runs in
 * node vitest and in Hermes.
 */

import type { FscpV2DeviceRefDto } from "./bridge";
import type { FscpV2HostRecipientPlan } from "./v2_host";

/** One device of the recipient's primary epoch; ids are compared and returned normalized. */
export type FscpV2RecipientDeviceRef = Readonly<{ deviceUuid: string; deviceKeyId: string }>;

/**
 * Result of reading the recipient's device list; `primaryKeyEpochId: null` means the account is
 * not bootstrapped. A foreign or unknown account answers an empty list with 200, never 404.
 */
export type FscpV2RecipientDevices =
  | Readonly<{
      ok: true;
      primaryKeyEpochId: string | null;
      devices: readonly FscpV2RecipientDeviceRef[];
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/**
 * One-time pre-key lease request: the path names the requesting sender device and epoch, the body
 * names the recipient target.
 */
export type FscpV2PreKeyLeaseRequest = Readonly<{
  keyEpochId: string;
  deviceUuid: string;
  recipientUserUuid: string;
  recipientDeviceUuid: string;
  recipientDeviceKeyId: string;
  idempotencyKey: string;
}>;

/** Verified lease answer: the leased §3.2 bundle and the lease descriptor that must own it. */
export type FscpV2PreKeyLease =
  | Readonly<{
      ok: true;
      deviceKeyBundle: Record<string, unknown>;
      lease: Readonly<{
        leaseId: string;
        reservedByDeviceUuid: string;
        expiresAt: string;
        preKeyId: string;
      }>;
    }>
  | Readonly<{ ok: false; status: number; code: string | null }>;

/** HTTP-facing port; the host owns the transport, retries and response decoding. */
export type FscpV2RecipientsApi = {
  getUserDevices(userUuid: string): Promise<FscpV2RecipientDevices>;
  leasePreKey(request: FscpV2PreKeyLeaseRequest): Promise<FscpV2PreKeyLease>;
};

/** Everything the caller knows before preparation: both sides and the idempotency/clock factories. */
export type FscpV2RecipientsParams = Readonly<{
  recipientUserUuid: string;
  senderUserUuid: string;
  senderDeviceUuid: string;
  senderKeyEpochId: string;
  newIdempotencyKey: () => string;
  /** Clock used for the lease-expiry check; defaults to `Date.now`. */
  now?: () => number;
}>;

/** Reason one bundle was refused before the host sees it. */
export type FscpV2RecipientsBundleReason =
  | "params"
  | "no-devices"
  | "device"
  | "lease-owner"
  | "lease-expired"
  | "pre-key"
  | "bundle-owner"
  | "bundle-device"
  | "bundle-device-key"
  | "bundle-epoch";

/** Terminal verdict of one preparation; only `prepared` carries plans for `v2_host.sendText`. */
export type FscpV2RecipientsOutcome =
  | Readonly<{
      kind: "prepared";
      plans: FscpV2HostRecipientPlan[];
      receiverDevices: FscpV2DeviceRefDto[];
      keyEpochId: string;
    }>
  | Readonly<{ kind: "rejected"; stage: "devices" | "lease"; status: number; code: string | null }>
  | Readonly<{ kind: "bundle"; reason: FscpV2RecipientsBundleReason }>;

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
 * A bundle field as a normalized id, or `null` when absent or not a non-empty string.
 *
 * `null` never equals a normalized id, so a missing or non-string trust field is a mismatch.
 */
function bundleNormalizedId(bundle: Record<string, unknown>, field: string): string | null {
  const value = bundle[field];
  return isNonBlankString(value) ? normalizeId(value) : null;
}

/**
 * Bind the preparer to its two ports.
 *
 * Flow: params check -> recipient device read -> primary epoch / device check -> one lease per
 * device in list order -> lease-owner, expiry, pre-key and bundle-identity checks -> plans. A
 * failed lease or trust check aborts the whole batch, so the host never receives plans that mix
 * issuances. API errors are mapped to outcomes; transport errors are not caught.
 */
export function createFscpV2SendRecipients(api: FscpV2RecipientsApi): {
  prepare(params: FscpV2RecipientsParams): Promise<FscpV2RecipientsOutcome>;
} {
  const prepare = async (params: FscpV2RecipientsParams): Promise<FscpV2RecipientsOutcome> => {
    if (
      !isNonBlankString(params.recipientUserUuid) ||
      !isNonBlankString(params.senderUserUuid) ||
      !isNonBlankString(params.senderDeviceUuid) ||
      !isNonBlankString(params.senderKeyEpochId)
    ) {
      return { kind: "bundle", reason: "params" };
    }
    const recipientUserUuid = normalizeId(params.recipientUserUuid);
    const senderDeviceUuid = normalizeId(params.senderDeviceUuid);
    const senderKeyEpochId = normalizeId(params.senderKeyEpochId);
    const now = params.now ?? Date.now;

    const devices = await api.getUserDevices(recipientUserUuid);
    if (!devices.ok) {
      return {
        kind: "rejected",
        stage: "devices",
        status: devices.status,
        code: devices.code,
      };
    }
    const primaryKeyEpochId = devices.primaryKeyEpochId;
    if (
      !isNonBlankString(primaryKeyEpochId) ||
      devices.devices.length === 0
    ) {
      return { kind: "bundle", reason: "no-devices" };
    }
    const keyEpochId = normalizeId(primaryKeyEpochId);

    const plans: FscpV2HostRecipientPlan[] = [];
    const receiverDevices: FscpV2DeviceRefDto[] = [];
    for (const device of devices.devices) {
      if (!isNonBlankString(device.deviceUuid) || !isNonBlankString(device.deviceKeyId)) {
        return { kind: "bundle", reason: "device" };
      }
      const deviceUuid = normalizeId(device.deviceUuid);
      const deviceKeyId = normalizeId(device.deviceKeyId);

      // The lease path names the requesting device/epoch; the body names the target.
      const leased = await api.leasePreKey({
        keyEpochId: senderKeyEpochId,
        deviceUuid: senderDeviceUuid,
        recipientUserUuid,
        recipientDeviceUuid: deviceUuid,
        recipientDeviceKeyId: deviceKeyId,
        idempotencyKey: params.newIdempotencyKey(),
      });
      if (!leased.ok) {
        return {
          kind: "rejected",
          stage: "lease",
          status: leased.status,
          code: leased.code,
        };
      }

      if (normalizeId(leased.lease.reservedByDeviceUuid) !== senderDeviceUuid) {
        return { kind: "bundle", reason: "lease-owner" };
      }
      if (!(Date.parse(leased.lease.expiresAt) > now())) {
        return { kind: "bundle", reason: "lease-expired" };
      }
      if (!isNonBlankString(leased.lease.preKeyId)) {
        return { kind: "bundle", reason: "pre-key" };
      }
      const bundle = leased.deviceKeyBundle;
      if (!isRecord(bundle)) {
        return { kind: "bundle", reason: "bundle-device" };
      }
      if (bundleNormalizedId(bundle, "userUuid") !== recipientUserUuid) {
        return { kind: "bundle", reason: "bundle-owner" };
      }
      if (bundleNormalizedId(bundle, "deviceUuid") !== deviceUuid) {
        return { kind: "bundle", reason: "bundle-device" };
      }
      if (bundleNormalizedId(bundle, "deviceKeyId") !== deviceKeyId) {
        return { kind: "bundle", reason: "bundle-device-key" };
      }
      if (bundleNormalizedId(bundle, "keyEpochId") !== keyEpochId) {
        return { kind: "bundle", reason: "bundle-epoch" };
      }

      plans.push({
        userUuid: recipientUserUuid,
        deviceUuid,
        deviceKeyId,
        bundleJson: JSON.stringify(bundle),
        oneTimePreKeyId: leased.lease.preKeyId,
      });
      receiverDevices.push({ userUuid: recipientUserUuid, deviceUuid, deviceKeyId });
    }

    return { kind: "prepared", plans, receiverDevices, keyEpochId };
  };

  return { prepare };
}
