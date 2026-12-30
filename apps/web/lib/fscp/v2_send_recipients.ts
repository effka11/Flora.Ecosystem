/**
 * v2 send recipient preparation (`FCS2-5a`, web slice 11).
 *
 * Turns the recipient's server device list into one verified
 * {@link FscpV2SendRecipientPlan} per active device: every device gets exactly one pre-key
 * lease, and the leased bundle is checked against the recipient, the requested device and the
 * lease descriptor before any `Encaps` (`fscp_v2.md` §3.3/§4 step 0, D55).
 *
 * A single failed lease or trust check aborts the whole batch with a `bundle`
 * {@link FscpV2FacadeError}, so a caller never mixes a freshly leased one-time pre-key with a
 * bundle from a different issuance. Nothing here decrypts, sends or touches the UI.
 */

import { isApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2DeviceRef,
} from "@flora/client-core/fscp/v2";
import {
  getPublishedDeviceBundleV2,
  getUserDevicesV2,
  leasePreKeyV2,
  normalizeV2Uuid,
  USER_DEVICES_V2_MAX_ACTIVE,
} from "../messaging_e2e_v2_api";
import { normalizeOwnerNorm as normalizeId } from "./legacy_sources";
import type { FscpV2SendRecipientPlan } from "./v2_send";

/** The recipient-device, lease and fallback-bundle endpoints, injectable for tests. */
export type FscpV2RecipientsApi = Readonly<{
  getUserDevicesV2: typeof getUserDevicesV2;
  leasePreKeyV2: typeof leasePreKeyV2;
  /** Published active bundle read used only for the signed-pre-key fallback. */
  getPublishedDeviceBundleV2?: typeof getPublishedDeviceBundleV2;
}>;

/** Stable server refusal of a lease request: invalid target or exhausted OPK pool (§3.3/§16). */
const PREKEY_LEASE_REQUEST_INVALID_CODE = "messaging.e2e.devices.prekey_lease_request_invalid";

function isPreKeyLeaseDenied(error: unknown): boolean {
  if (!isApiRequestError(error)) return false;
  return error.code === PREKEY_LEASE_REQUEST_INVALID_CODE || error.status === 429;
}

/** Verified recipients of one v2 send, ready for the handshake and the envelope. */
export type PreparedV2SendRecipients = Readonly<{
  plans: FscpV2SendRecipientPlan[];
  receiverDevices: FscpV2DeviceRef[];
  keyEpochId: string;
}>;

function bundleError(message: string): never {
  throw new FscpV2FacadeError(message, FSCP_V2_FACADE_ERROR_CODES.bundle);
}

/** Normalize an id and require the lowercase UUID shape of the v2 send/lease contract. */
function requireBundleUuid(raw: unknown, what: string): string {
  if (typeof raw !== "string") bundleError(`FSCP v2 ${what} is not a UUID`);
  const normalized = normalizeV2Uuid(raw);
  if (normalized === null) bundleError(`FSCP v2 ${what} is not a UUID`);
  return normalized;
}

/**
 * A bundle field as a normalized id, or `null` when absent or not a non-empty string.
 *
 * `null` never equals a normalized id, so a missing or non-string trust field is a mismatch.
 */
function bundleNormalizedId(bundle: Record<string, unknown>, field: string): string | null {
  const value = bundle[field];
  return typeof value === "string" && value.trim().length > 0 ? normalizeId(value) : null;
}

function verifyBundleIdentity(
  deviceKeyBundle: Record<string, unknown>,
  recipientUserUuid: string,
  deviceUuid: string,
  deviceKeyId: string,
  keyEpochId: string,
): void {
  if (bundleNormalizedId(deviceKeyBundle, "userUuid") !== recipientUserUuid) {
    bundleError(`FSCP v2 bundle for ${deviceUuid} does not belong to the recipient`);
  }
  if (bundleNormalizedId(deviceKeyBundle, "deviceUuid") !== deviceUuid) {
    bundleError(`FSCP v2 bundle for ${deviceUuid} names a different device`);
  }
  if (bundleNormalizedId(deviceKeyBundle, "deviceKeyId") !== deviceKeyId) {
    bundleError(`FSCP v2 bundle for ${deviceUuid} names a different deviceKeyId`);
  }
  if (bundleNormalizedId(deviceKeyBundle, "keyEpochId") !== keyEpochId) {
    bundleError(`FSCP v2 bundle for ${deviceUuid} is from a different key epoch`);
  }
}

/**
 * Prepare one verified plan per active device of the recipient's current primary epoch.
 *
 * The device list and the primary epoch come from the server; the list is validated before the
 * first lease — every id must be a lowercase UUID after trimming and the list is capped at the
 * protocol's 16 active devices per epoch — so a malformed or oversized answer cannot trigger an
 * unbounded lease loop that the kernel would reject later. A device with an established directed
 * session is not leased: its send carries no handshake, so leasing would only burn the recipient
 * pool. Every other device is leased exactly once and the answer is accepted only when the bundle
 * belongs to the requested device and epoch, the lease is the sender device's own and has not
 * expired (D55). When the lease is denied (exhausted pool or rate limit), the published active
 * bundle is read once and the plan uses the signed-pre-key fallback (`oneTimePreKeyId = null`);
 * any other API error propagates unchanged.
 */
export async function prepareV2SendRecipients(
  params: Readonly<{
    recipientUserUuid: string;
    senderUserUuid: string;
    /** Requesting (sender) device of the lease path (`reservedByDeviceUuid`). */
    senderDeviceUuid: string;
    /** Requesting (sender) active epoch of the lease path. */
    senderKeyEpochId: string;
    /** Idempotency key factory; defaults to `crypto.randomUUID`. */
    newIdempotencyKey?: () => string;
    /** Devices whose directed session is already cached: skip the lease and the handshake. */
    hasEstablishedSession?: (deviceKeyId: string) => boolean;
  }>,
  api: FscpV2RecipientsApi = { getUserDevicesV2, leasePreKeyV2, getPublishedDeviceBundleV2 },
): Promise<PreparedV2SendRecipients> {
  const newIdempotencyKey = params.newIdempotencyKey ?? (() => crypto.randomUUID());
  const recipientUserUuid = requireBundleUuid(params.recipientUserUuid, "recipient user");
  const senderDeviceUuid = requireBundleUuid(params.senderDeviceUuid, "sender device");
  const senderKeyEpochId = requireBundleUuid(params.senderKeyEpochId, "sender key epoch");

  const { primaryKeyEpochId, devices } = await api.getUserDevicesV2(recipientUserUuid);
  if (devices.length > USER_DEVICES_V2_MAX_ACTIVE) {
    bundleError(
      `FSCP v2 recipient ${recipientUserUuid} lists ${devices.length} active devices, ` +
        `over the ${USER_DEVICES_V2_MAX_ACTIVE}-device epoch limit`,
    );
  }
  if (primaryKeyEpochId === null || devices.length === 0) {
    bundleError(
      `FSCP v2 recipient ${recipientUserUuid} has no active devices in a primary epoch`,
    );
  }
  const keyEpochId = requireBundleUuid(primaryKeyEpochId, "recipient primary epoch");
  // Validate the whole device list before the first lease so a malformed entry later in the
  // list cannot burn one-time pre-keys on the entries before it.
  const verifiedDevices = devices.map((device) => ({
    deviceUuid: requireBundleUuid(device.deviceUuid, "recipient device"),
    deviceKeyId: requireBundleUuid(device.deviceKeyId, "recipient device key"),
  }));

  const plans: FscpV2SendRecipientPlan[] = [];
  const receiverDevices: FscpV2DeviceRef[] = [];
  for (const { deviceUuid, deviceKeyId } of verifiedDevices) {
    receiverDevices.push({ userUuid: recipientUserUuid, deviceUuid, deviceKeyId });

    if (params.hasEstablishedSession?.(deviceKeyId) === true) {
      plans.push({
        userUuid: recipientUserUuid,
        deviceUuid,
        deviceKeyId,
        oneTimePreKeyId: null,
      });
      continue;
    }

    const idempotencyKey = requireBundleUuid(newIdempotencyKey(), "lease idempotency key");

    // The lease path names the requesting device/epoch; the body names the target.
    let leaseResponse: Awaited<ReturnType<typeof api.leasePreKeyV2>>;
    try {
      leaseResponse = await api.leasePreKeyV2({
        keyEpochId: senderKeyEpochId,
        deviceUuid: senderDeviceUuid,
        recipientUserUuid,
        recipientDeviceUuid: deviceUuid,
        recipientDeviceKeyId: deviceKeyId,
        idempotencyKey,
      });
    } catch (error) {
      if (!isPreKeyLeaseDenied(error) || api.getPublishedDeviceBundleV2 === undefined) {
        throw error;
      }
      let fallbackBundle: Record<string, unknown>;
      try {
        fallbackBundle = await api.getPublishedDeviceBundleV2({
          userUuid: recipientUserUuid,
          deviceUuid,
        });
      } catch {
        throw error;
      }
      verifyBundleIdentity(
        fallbackBundle,
        recipientUserUuid,
        deviceUuid,
        deviceKeyId,
        keyEpochId,
      );
      plans.push({
        userUuid: recipientUserUuid,
        deviceUuid,
        deviceKeyId,
        bundle: fallbackBundle,
        oneTimePreKeyId: null,
      });
      continue;
    }

    const { deviceKeyBundle, lease } = leaseResponse;
    if (normalizeId(lease.reservedByDeviceUuid) !== senderDeviceUuid) {
      bundleError(
        `FSCP v2 lease for ${deviceUuid} is reserved by another device, ` +
          `not ${senderDeviceUuid}`,
      );
    }
    if (!(Date.parse(lease.expiresAt) > Date.now())) {
      bundleError(`FSCP v2 lease for ${deviceUuid} has expired at ${lease.expiresAt}`);
    }
    verifyBundleIdentity(deviceKeyBundle, recipientUserUuid, deviceUuid, deviceKeyId, keyEpochId);

    plans.push({
      userUuid: recipientUserUuid,
      deviceUuid,
      deviceKeyId,
      bundle: deviceKeyBundle,
      oneTimePreKeyId: lease.preKeyId,
    });
  }

  return { plans, receiverDevices, keyEpochId };
}
