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

import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2DeviceRef,
} from "@flora/client-core/fscp/v2";
import { getUserDevicesV2, leasePreKeyV2 } from "../messaging_e2e_v2_api";
import { normalizeOwnerNorm as normalizeId } from "./legacy_sources";
import type { FscpV2SendRecipientPlan } from "./v2_send";

/** The recipient-device and lease endpoints, injectable so tests answer without a session. */
export type FscpV2RecipientsApi = Readonly<{
  getUserDevicesV2: typeof getUserDevicesV2;
  leasePreKeyV2: typeof leasePreKeyV2;
}>;

/** Verified recipients of one v2 send, ready for the handshake and the envelope. */
export type PreparedV2SendRecipients = Readonly<{
  plans: FscpV2SendRecipientPlan[];
  receiverDevices: FscpV2DeviceRef[];
  keyEpochId: string;
}>;

function bundleError(message: string): never {
  throw new FscpV2FacadeError(message, FSCP_V2_FACADE_ERROR_CODES.bundle);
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

/**
 * Prepare one verified plan per active device of the recipient's current primary epoch.
 *
 * The device list and the primary epoch come from the server; each device is leased exactly once
 * and the answer is accepted only when the bundle belongs to the requested device and epoch, the
 * lease is the sender device's own and has not expired (D55). API errors propagate unchanged.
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
  }>,
  api: FscpV2RecipientsApi = { getUserDevicesV2, leasePreKeyV2 },
): Promise<PreparedV2SendRecipients> {
  const newIdempotencyKey = params.newIdempotencyKey ?? (() => crypto.randomUUID());
  const recipientUserUuid = normalizeId(params.recipientUserUuid);
  const senderDeviceUuid = normalizeId(params.senderDeviceUuid);
  const senderKeyEpochId = normalizeId(params.senderKeyEpochId);

  const { primaryKeyEpochId, devices } = await api.getUserDevicesV2(recipientUserUuid);
  if (primaryKeyEpochId === null || devices.length === 0) {
    bundleError(
      `FSCP v2 recipient ${recipientUserUuid} has no active devices in a primary epoch`,
    );
  }
  const keyEpochId = normalizeId(primaryKeyEpochId);

  const plans: FscpV2SendRecipientPlan[] = [];
  const receiverDevices: FscpV2DeviceRef[] = [];
  for (const device of devices) {
    const deviceUuid = normalizeId(device.deviceUuid);
    const deviceKeyId = normalizeId(device.deviceKeyId);

    // The lease path names the requesting device/epoch; the body names the target.
    const { deviceKeyBundle, lease } = await api.leasePreKeyV2({
      keyEpochId: senderKeyEpochId,
      deviceUuid: senderDeviceUuid,
      recipientUserUuid,
      recipientDeviceUuid: deviceUuid,
      recipientDeviceKeyId: deviceKeyId,
      idempotencyKey: newIdempotencyKey(),
    });

    if (normalizeId(lease.reservedByDeviceUuid) !== senderDeviceUuid) {
      bundleError(
        `FSCP v2 lease for ${deviceUuid} is reserved by another device, ` +
          `not ${senderDeviceUuid}`,
      );
    }
    if (!(Date.parse(lease.expiresAt) > Date.now())) {
      bundleError(`FSCP v2 lease for ${deviceUuid} has expired at ${lease.expiresAt}`);
    }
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

    plans.push({
      userUuid: recipientUserUuid,
      deviceUuid,
      deviceKeyId,
      bundle: deviceKeyBundle,
      oneTimePreKeyId: lease.preKeyId,
    });
    receiverDevices.push({ userUuid: recipientUserUuid, deviceUuid, deviceKeyId });
  }

  return { plans, receiverDevices, keyEpochId };
}
