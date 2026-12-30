/**
 * One-call v2 text-send composition (`FCS2-5b`, mobile slice 88a).
 *
 * Turns a caller's text into exactly one `fscp2:` wire: it reads the local active bundle from the
 * host, checks the local device against the owner's server device list, prepares one verified
 * recipient plan per peer device and per other active own device (self-copy, §6.3), and hands
 * everything to `v2_host.sendText`. The wire comes back; uploading it stays with the caller.
 *
 * A self-DM prepares the owner once: every own device, the sending one included, is a receiver.
 * Every failure here is closed before the host builds an envelope: bad params, an unusable own
 * bundle, a missing own primary epoch, an epoch mismatch, a local device absent from the owner's
 * list, or a failed recipient/lease read all map to an outcome. Host and transport errors are not
 * caught and reject the caller unchanged.
 *
 * No UI, retries, caching or storage; no device UUID is generated here. The two host capabilities
 * are the portable `FscpV2Host` surface, so this layer runs in node vitest and in Hermes.
 */

import {
  createFscpV2SendRecipients,
  type FscpV2RecipientDevices,
  type FscpV2RecipientsApi,
} from "../../modules/flora_client_ffi/src/v2_send_recipients";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import { floraNewUuidV4 } from "../flora_uuid";
import { getV2ActiveDevices } from "./v2_approve_api";
import { leaseV2PreKey } from "./v2_prekey_lease_api";

/** Everything the caller knows about a text DM before composition. */
export type V2TextSendParams = Readonly<{
  ownerUserUuid: string;
  conversationUuid: string;
  recipientUserUuid: string;
  senderDeviceUuid: string;
  text: string;
  messageUuid: string;
  messageKeyId: string;
  clientCreatedAt: string;
  replyTo?: Readonly<{ messageUuid: string; authorDisplayName: string; preview: string }>;
}>;

/** Injectable seams: the host adapters' fetch, the per-lease idempotency key and the clock. */
export type V2TextSendDeps = Readonly<{
  fetchImpl?: (path: string, init?: RequestInit) => Promise<Response>;
  newIdempotencyKey?: () => string;
  now?: () => number;
}>;

/** The two host capabilities this composition needs; `FscpV2Host` satisfies both. */
export type V2TextSendHost = Pick<FscpV2Host, "deviceBundles" | "sendText">;

/** Terminal verdict of one send: the sealed wire, a refused bundle, or an HTTP rejection. */
export type V2TextSendOutcome =
  | Readonly<{ kind: "sent"; messageUuid: string; wire: string }>
  | Readonly<{ kind: "bundle"; reason: string }>
  | Readonly<{
      kind: "rejected";
      stage: "own-devices" | "recipient-devices" | "recipient-lease";
      status: number;
      code: string | null;
    }>;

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

/** All required ids and, when present, the three reply-to strings must carry text. */
function hasRequiredParams(params: V2TextSendParams): boolean {
  if (
    !isNonBlankString(params.ownerUserUuid) ||
    !isNonBlankString(params.conversationUuid) ||
    !isNonBlankString(params.recipientUserUuid) ||
    !isNonBlankString(params.senderDeviceUuid) ||
    !isNonBlankString(params.messageUuid) ||
    !isNonBlankString(params.messageKeyId) ||
    !isNonBlankString(params.clientCreatedAt)
  ) {
    return false;
  }
  if (params.replyTo === undefined) {
    return true;
  }
  return (
    isNonBlankString(params.replyTo.messageUuid) &&
    isNonBlankString(params.replyTo.authorDisplayName) &&
    isNonBlankString(params.replyTo.preview)
  );
}

/**
 * Bind the composition to the host and its HTTP adapters.
 *
 * Flow: params check -> own active bundle -> own active device list -> peer prepare -> optional
 * self-copy prepare -> `host.sendText`. The owner's list supplies `senderDevices` and the
 * self-copy snapshot from the same read, so the two cannot disagree. The peer prepare also
 * supplies `receiverDevices`, which for a self-DM is the full own list.
 */
export function createV2TextSend(
  host: V2TextSendHost,
  deps: V2TextSendDeps = {},
): { send(params: V2TextSendParams): Promise<V2TextSendOutcome> } {
  const newIdempotencyKey = deps.newIdempotencyKey ?? floraNewUuidV4;
  const now = deps.now ?? Date.now;

  const send = async (params: V2TextSendParams): Promise<V2TextSendOutcome> => {
    if (!hasRequiredParams(params)) {
      return { kind: "bundle", reason: "params" };
    }

    const owner = normalizeId(params.ownerUserUuid);
    const senderDeviceUuid = normalizeId(params.senderDeviceUuid);
    const recipientUserUuid = normalizeId(params.recipientUserUuid);

    const bundles = await host.deviceBundles(owner);
    const activeBundle = bundles.activeBundle;
    if (!isRecord(activeBundle)) {
      return { kind: "bundle", reason: "own-bundle" };
    }
    const bundleOwner = bundleNormalizedId(activeBundle, "userUuid");
    const bundleDevice = bundleNormalizedId(activeBundle, "deviceUuid");
    const bundleEpoch = bundleNormalizedId(activeBundle, "keyEpochId");
    const bundleDeviceKeyId = bundleNormalizedId(activeBundle, "deviceKeyId");
    if (
      bundleOwner !== owner ||
      bundleDevice !== senderDeviceUuid ||
      bundleEpoch === null ||
      bundleDeviceKeyId === null
    ) {
      return { kind: "bundle", reason: "own-bundle" };
    }
    const ownEpoch = bundleEpoch;
    const localDeviceKeyId = bundleDeviceKeyId;

    const own = await getV2ActiveDevices(owner, deps.fetchImpl);
    if (!own.ok) {
      return {
        kind: "rejected",
        stage: "own-devices",
        status: own.status,
        code: own.code,
      };
    }
    if (!isNonBlankString(own.primaryKeyEpochId) || own.devices.length === 0) {
      return { kind: "bundle", reason: "own-devices" };
    }
    if (normalizeId(own.primaryKeyEpochId) !== ownEpoch) {
      return { kind: "bundle", reason: "own-epoch" };
    }

    const ownDevices = own.devices.map((device) => ({
      deviceKeyId: normalizeId(device.deviceKeyId),
      deviceUuid: normalizeId(device.deviceUuid),
    }));
    const localDevice = ownDevices.find(
      (device) =>
        device.deviceUuid === senderDeviceUuid && device.deviceKeyId === localDeviceKeyId,
    );
    if (localDevice === undefined) {
      return { kind: "bundle", reason: "own-device" };
    }
    const senderDevices = ownDevices.map((device) => ({
      userUuid: owner,
      deviceUuid: device.deviceUuid,
      deviceKeyId: device.deviceKeyId,
    }));
    const otherOwnDevices = ownDevices.filter(
      (device) =>
        device.deviceUuid !== senderDeviceUuid || device.deviceKeyId !== localDeviceKeyId,
    );

    const readRecipientDevices = async (userUuid: string): Promise<FscpV2RecipientDevices> => {
      // The owner list was just read and validated above; a self-DM prepare reuses that snapshot
      // instead of issuing a second GET for the same account.
      if (normalizeId(userUuid) === owner) {
        return {
          ok: true,
          primaryKeyEpochId: own.primaryKeyEpochId,
          devices: own.devices,
        };
      }
      const devices = await getV2ActiveDevices(userUuid, deps.fetchImpl);
      if (!devices.ok) {
        return { ok: false, status: devices.status, code: devices.code };
      }
      return {
        ok: true,
        primaryKeyEpochId: devices.primaryKeyEpochId,
        devices: devices.devices,
      };
    };

    const recipientApi: FscpV2RecipientsApi = {
      getUserDevices: readRecipientDevices,
      leasePreKey: (request) => leaseV2PreKey(request, deps.fetchImpl),
    };
    const preparer = createFscpV2SendRecipients(recipientApi);

    const peer = await preparer.prepare({
      recipientUserUuid,
      senderUserUuid: owner,
      senderDeviceUuid,
      senderKeyEpochId: ownEpoch,
      newIdempotencyKey,
      now,
    });
    if (peer.kind === "rejected") {
      return {
        kind: "rejected",
        stage: peer.stage === "devices" ? "recipient-devices" : "recipient-lease",
        status: peer.status,
        code: peer.code,
      };
    }
    if (peer.kind === "bundle") {
      return { kind: "bundle", reason: peer.reason };
    }

    let plans = peer.plans;
    const selfDm = recipientUserUuid === owner;
    if (!selfDm && otherOwnDevices.length > 0) {
      // The sending device keeps the body key locally and is not a recipient of its own send;
      // the self-copy snapshot comes from the same owner read that validated it (§6.3).
      const selfCopyApi: FscpV2RecipientsApi = {
        getUserDevices: async (userUuid) =>
          normalizeId(userUuid) === owner
            ? { ok: true, primaryKeyEpochId: ownEpoch, devices: otherOwnDevices }
            : readRecipientDevices(userUuid),
        leasePreKey: (request) => leaseV2PreKey(request, deps.fetchImpl),
      };
      const selfCopy = await createFscpV2SendRecipients(selfCopyApi).prepare({
        recipientUserUuid: owner,
        senderUserUuid: owner,
        senderDeviceUuid,
        senderKeyEpochId: ownEpoch,
        newIdempotencyKey,
        now,
      });
      if (selfCopy.kind === "rejected") {
        return {
          kind: "rejected",
          stage: selfCopy.stage === "devices" ? "recipient-devices" : "recipient-lease",
          status: selfCopy.status,
          code: selfCopy.code,
        };
      }
      if (selfCopy.kind === "bundle") {
        return { kind: "bundle", reason: selfCopy.reason };
      }
      plans = [...peer.plans, ...selfCopy.plans];
    }

    const sent = await host.sendText({
      ownerUserUuid: owner,
      conversationUuid: params.conversationUuid,
      keyEpochId: ownEpoch,
      senderDeviceUuid,
      senderDevices,
      receiverDevices: peer.receiverDevices,
      recipients: plans,
      text: params.text,
      clientCreatedAt: params.clientCreatedAt,
      messageUuid: params.messageUuid,
      messageKeyId: params.messageKeyId,
      ...(params.replyTo !== undefined ? { replyTo: params.replyTo } : {}),
    });
    return { kind: "sent", messageUuid: sent.messageUuid, wire: sent.wire };
  };

  return { send };
}
