/**
 * One-call v2 DM composition (`FCS2-5a`, web slice 12c).
 *
 * Turns a plaintext and a recipient user into exactly one `fscp2:` wire: it reads the local active
 * bundle from the facade, checks the local device against the owner's server device list, prepares
 * one verified recipient plan per peer device and per other active own device (self-copy, §6.3),
 * sorts them into the canonical `(userUuid, deviceUuid)` order (§7 step 8), and hands everything to
 * {@link sendV2Message}. The wire comes back; uploading it stays with the caller.
 *
 * A self-DM is one prepare against the owner: every own device, the sending one included, is a
 * receiver (§7 step 8a). Every failure is closed before the kernel builds an envelope: a bundle
 * that does not name a usable `deviceUuid`/`deviceKeyId`/`keyEpochId`, a server epoch that differs
 * from the local one, a local device missing from the owner's active list, or a missing v2 primary
 * epoch all reject with a `bundle` {@link FscpV2FacadeError}. API and facade errors propagate
 * unchanged.
 */

import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2DeviceRef,
  type FscpV2Facade,
} from "@flora/client-core/fscp/v2";
import {
  getPublishedDeviceBundleV2,
  getUserDevicesV2,
  leasePreKeyV2,
  type E2eV2Fetch,
} from "../messaging_e2e_v2_api";
import { normalizeOwnerNorm as normalizeId } from "./legacy_sources";
import { getV2Facade } from "./v2_facade";
import {
  hasEstablishedV2SendSession,
  sendV2Message,
  type FscpV2SendRecipientPlan,
} from "./v2_send";
import {
  prepareV2SendRecipients,
  type FscpV2RecipientsApi,
} from "./v2_send_recipients";

/** Everything the caller knows about the DM before composition. */
export type SendV2DmParams = Readonly<{
  ownerUserUuid: string;
  conversationUuid: string;
  messageUuid: string;
  messageKeyId: string;
  createdAt: string;
  plaintext: Record<string, unknown>;
  recipientUserUuid: string;
  frankTagBase64Url?: string | null;
}>;

/**
 * One §6.2 plaintext block in the strict v2 form.
 *
 * The shared chat builders target the v1 wire, where media blocks also carry display metadata
 * (`contentType`, `durationMs`, `waveform`, `width`, `height`). §6.2 defines a media block as
 * `{kind, assetUuid, encryption}` only and rejects every other field as `malformed_plaintext`, so
 * the display metadata stays in the local payload and never reaches the wire.
 */
function strictV2Block(block: unknown): unknown {
  if (typeof block !== "object" || block === null) return block;
  const record = block as Record<string, unknown>;
  if (record.kind === "text") {
    return { kind: "text", body: record.body };
  }
  if (record.kind === "image" || record.kind === "voice" || record.kind === "video") {
    return { kind: record.kind, assetUuid: record.assetUuid, encryption: record.encryption };
  }
  // An unknown kind is left for the kernel to refuse with its own stable code.
  return block;
}

/**
 * Upgrade a chat plaintext to the §6.2 root the durable v2 wire validates.
 *
 * `version` is fixed at `2` and `frankingKeyBase64Url` is a required root field (`null` while
 * franking stays disabled in G1/G2). `replyTo` is dropped only when it is absent: v2 rejects a
 * `null` value. Blocks are rewritten by {@link strictV2Block}.
 */
function toV2Plaintext(plaintext: Record<string, unknown>): Record<string, unknown> {
  const root: Record<string, unknown> = {
    type: plaintext.type,
    version: 2,
    blocks: Array.isArray(plaintext.blocks) ? plaintext.blocks.map(strictV2Block) : plaintext.blocks,
    clientCreatedAt: plaintext.clientCreatedAt,
    frankingKeyBase64Url:
      typeof plaintext.frankingKeyBase64Url === "string" ? plaintext.frankingKeyBase64Url : null,
  };
  if (plaintext.replyTo !== undefined) root.replyTo = plaintext.replyTo;
  return root;
}

/** Injectable seams: the HTTP fetch and the per-owner facade. */
export type SendV2DmDeps = Readonly<{
  fetchImpl?: E2eV2Fetch;
  facadeOf?: (ownerUserUuid: string) => Promise<FscpV2Facade>;
}>;

function bundleError(message: string): never {
  throw new FscpV2FacadeError(message, FSCP_V2_FACADE_ERROR_CODES.bundle);
}

/**
 * A bundle field as a normalized id; an absent or non-string value is a closed `bundle` failure.
 *
 * The envelope bundle is the local truth for the device and epoch a send belongs to, so a missing
 * field cannot be repaired by a fallback without guessing.
 */
function requireBundleId(bundle: Record<string, unknown>, field: string): string {
  const value = bundle[field];
  if (typeof value !== "string" || value.trim().length === 0) {
    bundleError(`FSCP v2 sender device bundle has no ${field}`);
  }
  return normalizeId(value);
}

/** A recipient plan's normalized identity; the kernel orders and deduplicates by this pair. */
function recipientIdentity(plan: FscpV2SendRecipientPlan): readonly [string, string] {
  return [normalizeId(plan.userUuid), normalizeId(plan.deviceUuid)];
}

/**
 * Put plans into the canonical `(userUuid, deviceUuid)` order and drop exact duplicates.
 *
 * Normalized canonical UUID strings compare bytewise in the same order as the kernel's `Uuid`; a
 * repeated pair is deduplicated here because the kernel rejects both an unsorted list and a
 * repeated pair as `malformed` (§7 step 8).
 */
function canonicalRecipients(
  plans: readonly FscpV2SendRecipientPlan[],
): FscpV2SendRecipientPlan[] {
  const byIdentity = new Map<string, FscpV2SendRecipientPlan>();
  for (const plan of plans) {
    const [userUuid, deviceUuid] = recipientIdentity(plan);
    const key = `${userUuid}\u0000${deviceUuid}`;
    if (!byIdentity.has(key)) byIdentity.set(key, plan);
  }
  return [...byIdentity.values()].sort((a, b) => {
    const [aUser, aDevice] = recipientIdentity(a);
    const [bUser, bDevice] = recipientIdentity(b);
    if (aUser !== bUser) return aUser < bUser ? -1 : 1;
    if (aDevice !== bDevice) return aDevice < bDevice ? -1 : 1;
    return 0;
  });
}

/**
 * Compose one v2 DM from a plaintext and the recipient user; returns the exact `fscp2:` wire.
 *
 * `deviceBundle()` and the HTTP wrappers are read through the injected seams, so a test answers
 * without a session. The owner's device list must contain the local `(deviceUuid, deviceKeyId)` in
 * its primary epoch, and that epoch must equal the bundle's: a local bundle from another epoch
 * would sign an envelope the server rejects at §7 step 7a.
 *
 * The recipient set is the full peer device list plus, unless the peer is the owner, every other
 * active own device (§6.3 self-copy). A self-DM prepares the owner once and keeps the sending
 * device in the receiver set (§7 step 8a). Ownership of the self-copy snapshot comes from the same
 * owner read that validated the local device, so it cannot disagree with `senderDevices`.
 */
export async function sendV2Dm(params: SendV2DmParams, deps?: SendV2DmDeps): Promise<string> {
  const owner = normalizeId(params.ownerUserUuid);
  const facade = await (deps?.facadeOf ?? getV2Facade)(owner);

  const bundle = facade.deviceBundle();
  const deviceUuid = requireBundleId(bundle, "deviceUuid");
  const deviceKeyId = requireBundleId(bundle, "deviceKeyId");
  const keyEpochId = requireBundleId(bundle, "keyEpochId");

  const own = await getUserDevicesV2(owner, deps?.fetchImpl);
  if (own.primaryKeyEpochId === null) {
    bundleError(`FSCP v2 owner ${owner} has no primary epoch`);
  }
  const ownEpoch = normalizeId(own.primaryKeyEpochId);
  const ownDevices: FscpV2DeviceRef[] = own.devices.map((device) => ({
    userUuid: owner,
    deviceUuid: normalizeId(device.deviceUuid),
    deviceKeyId: normalizeId(device.deviceKeyId),
  }));

  if (ownDevices.length === 0) {
    bundleError(`FSCP v2 owner ${owner} has no active devices in the primary epoch`);
  }
  const localDevice = ownDevices.find(
    (device) => device.deviceUuid === deviceUuid && device.deviceKeyId === deviceKeyId,
  );
  if (localDevice === undefined) {
    bundleError(
      `FSCP v2 local device ${deviceUuid} (${deviceKeyId}) is not in the owner's active devices`,
    );
  }
  if (ownEpoch !== keyEpochId) {
    bundleError(
      `FSCP v2 local bundle epoch ${keyEpochId} differs from the owner's primary epoch ${ownEpoch}`,
    );
  }

  const recipientUserUuid = normalizeId(params.recipientUserUuid);
  const selfDm = recipientUserUuid === owner;
  const api: FscpV2RecipientsApi = {
    getUserDevicesV2: (userUuid) => getUserDevicesV2(userUuid, deps?.fetchImpl),
    leasePreKeyV2: (request) => leasePreKeyV2(request, deps?.fetchImpl),
    getPublishedDeviceBundleV2: (request) =>
      getPublishedDeviceBundleV2(request, deps?.fetchImpl),
  };
  const prepare = (
    recipient: string,
    recipientsApi: FscpV2RecipientsApi = api,
  ): ReturnType<typeof prepareV2SendRecipients> =>
    prepareV2SendRecipients(
      {
        recipientUserUuid: recipient,
        senderUserUuid: owner,
        senderDeviceUuid: deviceUuid,
        senderKeyEpochId: keyEpochId,
        hasEstablishedSession: (recipientDeviceKeyId) =>
          hasEstablishedV2SendSession(owner, recipientDeviceKeyId),
      },
      recipientsApi,
    );

  const prepared = await prepare(recipientUserUuid);
  let plans: readonly FscpV2SendRecipientPlan[] = prepared.plans;

  if (!selfDm) {
    // The sending device is already covered by the peer set's self-copy budget: it keeps the
    // bodyKey locally and must not be a recipient of its own send (§6.3). Filtering the prefetched
    // snapshot before the prepare keeps its bundle from being leased.
    const otherOwnDevices = ownDevices
      .filter(
        (device) => device.deviceUuid !== deviceUuid || device.deviceKeyId !== deviceKeyId,
      )
      .map((device) => ({ deviceUuid: device.deviceUuid, deviceKeyId: device.deviceKeyId }));
    if (otherOwnDevices.length > 0) {
      const selfCopy = await prepare(owner, {
        ...api,
        getUserDevicesV2: async (userUuid) =>
          normalizeId(userUuid) === owner
            ? { primaryKeyEpochId: own.primaryKeyEpochId, devices: otherOwnDevices }
            : api.getUserDevicesV2(userUuid),
      });
      plans = [...prepared.plans, ...selfCopy.plans];
    }
  }

  return sendV2Message({
    ownerUserUuid: owner,
    conversationUuid: params.conversationUuid,
    keyEpochId: ownEpoch,
    messageUuid: params.messageUuid,
    messageKeyId: params.messageKeyId,
    createdAt: params.createdAt,
    plaintext: toV2Plaintext(params.plaintext),
    recipients: canonicalRecipients(plans),
    senderDeviceUuid: deviceUuid,
    senderDeviceKeyBundle: bundle,
    getSenderDeviceKeyBundle: async () => bundle,
    frankTagBase64Url: params.frankTagBase64Url ?? null,
    senderDevices: ownDevices,
    receiverDevices: prepared.receiverDevices,
    senderOtherEpochDevices: [],
  });
}
