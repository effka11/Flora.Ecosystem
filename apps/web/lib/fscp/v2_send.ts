/**
 * v2 DM send orchestration (`FCS2-5a`, web slice 9b).
 *
 * One call turns a recipient plan into exactly one `fscp2:` wire: every recipient either reuses
 * the known directed `sessionId` or establishes a session first and announces its handshake, then
 * the whole set is handed to the kernel through one `sendDm` followed by `persist`.
 *
 * The session cache is module-local and keyed by the normalized owner plus the recipient
 * `deviceKeyId`. It deliberately keeps a session after a later establish or send failure: the
 * facade store already holds the established state and retrying must not reset the ratchet.
 * The cache is bounded ({@link FSCP_V2_SEND_SESSION_CACHE_MAX} entries, least recently used
 * evicted first); an evicted entry costs only a fresh handshake on the next send.
 * `forgetV2SendSessions` clears it on logout and between tests.
 */

import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2DeviceRef,
  type FscpV2Facade,
  type FscpV2SendRecipient,
  type FscpV2SendRequest,
} from "@flora/client-core/fscp/v2";
import { normalizeOwnerNorm } from "./legacy_sources";
import { getV2Facade } from "./v2_facade";

/** One recipient device to advance: its verified bundle and, unless cached, its pre-key lease. */
export type FscpV2SendRecipientPlan = Readonly<{
  userUuid: string;
  deviceUuid: string;
  deviceKeyId: string;
  /** Verified active bundle of the recipient device; required when its session is not cached. */
  bundle?: Record<string, unknown>;
  /** Lease id, or null for the signed-pre-key fallback. */
  oneTimePreKeyId?: string | null;
}>;

/** Everything the host hands over to send one v2 DM. */
export type FscpV2SendParams = Readonly<{
  ownerUserUuid: string;
  conversationUuid: string;
  keyEpochId: string;
  messageUuid: string;
  messageKeyId: string;
  createdAt: string;
  plaintext: Record<string, unknown>;
  recipients: readonly FscpV2SendRecipientPlan[];
  /** Sender device the request and its sessions belong to; resolved when absent. */
  senderDeviceUuid?: string;
  senderDeviceKeyBundle?: Record<string, unknown> | null;
  /**
   * Lazy source of the §3.3 envelope bundle copy.
   *
   * Consulted only when this send announces a handshake and no explicit bundle is given, so a
   * cached-session send never pays for the device material read.
   */
  getSenderDeviceKeyBundle?: () => Promise<Record<string, unknown> | null>;
  frankTagBase64Url?: string | null;
  senderDevices: readonly FscpV2DeviceRef[];
  receiverDevices: readonly FscpV2DeviceRef[];
  senderOtherEpochDevices: readonly FscpV2DeviceRef[];
}>;

/** NUL cannot occur in a UUID, so the composed key is unambiguous. */
const SESSION_CACHE_SEPARATOR = "\u0000";

/** Maximum in-memory directed send sessions; the least recently used entry is evicted first. */
export const FSCP_V2_SEND_SESSION_CACHE_MAX = 512;

const establishedSessions = new Map<string, string>();

/** Bumped by every {@link forgetV2SendSessions}; an establish in flight across one is not cached. */
let sessionCacheGeneration = 0;

function sessionCacheKey(owner: string, deviceKeyId: string): string {
  return `${owner}${SESSION_CACHE_SEPARATOR}${deviceKeyId}`;
}

/** Remember one established session as the newest entry unless the cache was forgotten since. */
function rememberEstablishedSession(key: string, sessionId: string, generation: number): void {
  if (generation !== sessionCacheGeneration) return;
  establishedSessions.delete(key);
  while (establishedSessions.size >= FSCP_V2_SEND_SESSION_CACHE_MAX) {
    const oldest = establishedSessions.keys().next();
    if (oldest.done === true) break;
    establishedSessions.delete(oldest.value);
  }
  establishedSessions.set(key, sessionId);
}

/** Whether a directed session of `deviceKeyId` is already cached for `ownerUserUuid`. */
export function hasEstablishedV2SendSession(
  ownerUserUuid: string,
  deviceKeyId: string,
): boolean {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return false;
  return establishedSessions.has(sessionCacheKey(owner, deviceKeyId));
}

/** Return the cached session and mark it as the most recently used entry. */
function takeEstablishedSession(key: string): string | undefined {
  const sessionId = establishedSessions.get(key);
  if (sessionId === undefined) return undefined;
  establishedSessions.delete(key);
  establishedSessions.set(key, sessionId);
  return sessionId;
}

/**
 * Drop the cached directed sessions of one owner, or of every owner when none is given.
 *
 * Logout and account switch pass the owner; the tests call it without an argument. An owner whose
 * normalization is empty holds no cached sessions, so the call is a no-op for it. An establish
 * that was in flight across the call is not added back to the cache.
 */
export function forgetV2SendSessions(ownerUserUuid?: string): void {
  sessionCacheGeneration += 1;
  if (ownerUserUuid === undefined) {
    establishedSessions.clear();
    return;
  }
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return;
  const prefix = `${owner}${SESSION_CACHE_SEPARATOR}`;
  for (const key of establishedSessions.keys()) {
    if (key.startsWith(prefix)) establishedSessions.delete(key);
  }
}

/**
 * Read the sender device id from the verified sender bundle, or `null` when it is absent.
 *
 * The bundle always covers its own `deviceUuid`, so it names the sender device whenever the caller
 * has a handshake to announce. A bundle without a usable field is treated as absent and the
 * fallback decides.
 */
function senderDeviceFromBundle(
  bundle: Record<string, unknown> | null | undefined,
): string | null {
  const deviceUuid = bundle?.deviceUuid;
  if (typeof deviceUuid !== "string" || deviceUuid.trim().length === 0) return null;
  return normalizeOwnerNorm(deviceUuid);
}

/** The one sender device of `owner` in `senderDevices`, or `malformed` when that is ambiguous. */
function uniqueSenderDeviceUuid(params: FscpV2SendParams, owner: string): string {
  const owned = params.senderDevices.filter(
    (device) => normalizeOwnerNorm(device.userUuid) === owner,
  );
  const [only] = owned;
  if (owned.length === 1 && only !== undefined) return normalizeOwnerNorm(only.deviceUuid);

  throw new FscpV2FacadeError(
    "FSCP v2 send params do not identify one sender device; " +
      "supply senderDeviceUuid, senderDeviceKeyBundle or one senderDevices entry of the owner",
    FSCP_V2_FACADE_ERROR_CODES.malformed,
  );
}

/**
 * Resolve the sender device from what the params already carry, before any handshake is built.
 *
 * `senderDeviceUuid` wins, then the explicit bundle, then the single owned entry; a lazy bundle
 * source defers the decision to {@link sendV2Message}, so a send whose params cannot identify a
 * device still fails closed before it establishes a session it could not attribute.
 */
function senderDeviceUuidFromParams(params: FscpV2SendParams, owner: string): string | null {
  const explicit = params.senderDeviceUuid;
  if (typeof explicit === "string" && explicit.trim().length > 0) {
    return normalizeOwnerNorm(explicit);
  }

  const fromBundle = senderDeviceFromBundle(params.senderDeviceKeyBundle);
  if (fromBundle !== null) return fromBundle;

  if (params.getSenderDeviceKeyBundle !== undefined) return null;
  return uniqueSenderDeviceUuid(params, owner);
}

/**
 * Turn every recipient plan into a send recipient, establishing what the cache does not hold.
 *
 * A cached session is announced with `handshake: null`; a fresh one records its `sessionId` before
 * the next recipient is processed, so a later establish failure leaves the earlier sessions in the
 * cache and in the facade store.
 */
async function resolveRecipients(
  facade: FscpV2Facade,
  owner: string,
  plans: readonly FscpV2SendRecipientPlan[],
  generation: number,
): Promise<FscpV2SendRecipient[]> {
  const recipients: FscpV2SendRecipient[] = [];
  for (const plan of plans) {
    const key = sessionCacheKey(owner, plan.deviceKeyId);
    const known = takeEstablishedSession(key);
    if (known !== undefined) {
      recipients.push({
        userUuid: plan.userUuid,
        deviceUuid: plan.deviceUuid,
        recipientDeviceKeyId: plan.deviceKeyId,
        sessionId: known,
        handshake: null,
      });
      continue;
    }

    if (plan.bundle === undefined) {
      throw new FscpV2FacadeError(
        `FSCP v2 send recipient ${plan.deviceUuid} has no bundle for a new handshake`,
        FSCP_V2_FACADE_ERROR_CODES.bundle,
      );
    }
    const established = await facade.establishOutbound(
      plan.bundle,
      plan.oneTimePreKeyId ?? null,
    );
    rememberEstablishedSession(key, established.sessionId, generation);
    recipients.push({
      userUuid: plan.userUuid,
      deviceUuid: plan.deviceUuid,
      recipientDeviceKeyId: plan.deviceKeyId,
      sessionId: established.sessionId,
      handshake: established.handshake,
    });
  }
  return recipients;
}

/**
 * Send one v2 DM and persist the advanced sessions; returns the exact `fscp2:` wire.
 *
 * The envelope bundle copy is resolved after the recipients: an explicit `senderDeviceKeyBundle`
 * wins over the lazy `getSenderDeviceKeyBundle`, and a send whose recipients all reuse a cached
 * session carries `null` (§6.1: the bundle is required exactly when a handshake is announced).
 *
 * A failed establish propagates as {@link FscpV2FacadeError} before `sendDm`, and a failed send
 * propagates before `persist`, so the store keeps its previous revision. An empty recipient set is
 * valid: it sends an envelope with no directed sessions.
 */
export async function sendV2Message(params: FscpV2SendParams): Promise<string> {
  const facade = await getV2Facade(params.ownerUserUuid);
  const owner = normalizeOwnerNorm(params.ownerUserUuid);
  const senderDeviceUuidFromParam = senderDeviceUuidFromParams(params, owner);
  const generation = sessionCacheGeneration;
  const recipients = await resolveRecipients(facade, owner, params.recipients, generation);

  const anyHandshake = recipients.some((recipient) => recipient.handshake != null);
  const bundle = anyHandshake
    ? ((params.senderDeviceKeyBundle ?? (await params.getSenderDeviceKeyBundle?.())) ?? null)
    : null;
  const senderDeviceUuid =
    senderDeviceUuidFromParam ??
    senderDeviceFromBundle(bundle) ??
    uniqueSenderDeviceUuid(params, owner);

  const request: FscpV2SendRequest = {
    conversationUuid: params.conversationUuid,
    keyEpochId: params.keyEpochId,
    messageUuid: params.messageUuid,
    messageKeyId: params.messageKeyId,
    senderUserUuid: owner,
    senderDeviceUuid,
    createdAt: params.createdAt,
    plaintext: params.plaintext,
    recipients,
    senderDeviceKeyBundle: bundle,
    frankTagBase64Url: params.frankTagBase64Url ?? null,
    senderDevices: [...params.senderDevices],
    receiverDevices: [...params.receiverDevices],
    senderOtherEpochDevices: [...params.senderOtherEpochDevices],
  };

  const wire = await facade.sendDm(request);
  await facade.persist();
  return wire;
}
