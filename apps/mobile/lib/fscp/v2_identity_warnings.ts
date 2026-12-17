/**
 * Process-local queue of D54 sender-identity warnings (mobile slice 142c).
 *
 * The v2 receive path reports `firstContact` and `rebind` verdicts through the identity sink. Only
 * `rebind` is a user-facing warning: `bound` is the steady state and `firstContact` is not warned
 * about, so both are ignored. Records are scoped by the normalized owner, deduplicated by
 * `(peerUserUuid, senderDeviceUuid, kind)` and capped at {@link V2_IDENTITY_WARNING_LIMIT} per
 * owner, dropping the oldest first.
 *
 * The queue is memory only: no AsyncStorage, no MMKV, no disk and no logs of the peer ids. The
 * store never crosses owners; a subscription is scoped to one normalized owner, listener errors
 * are isolated, and an unsubscribe is idempotent. No React Native or Expo import here, so the
 * module runs in node vitest and in Hermes.
 */

import type { V2ReceiveIdentityInfo } from "./v2_wire_receive";

/** Warnings kept per owner; beyond it the oldest recorded warning is dropped. */
export const V2_IDENTITY_WARNING_LIMIT = 20;

/** Name substituted when the peer display name is blank. */
const FALLBACK_PEER_NAME = "собеседника";

/** One identity warning as the banner renders it; ids are normalized. */
export type V2IdentityWarning = Readonly<{
  peerUserUuid: string;
  senderDeviceUuid: string;
  kind: "firstContact" | "rebind";
}>;

/** A subscriber receives a warning only when it was actually added to the queue. */
export type V2IdentityWarningsListener = (warning: V2IdentityWarning) => void;

/** Normalized owner -> ordered warnings; process-local memory only. */
const warningsByOwner = new Map<string, V2IdentityWarning[]>();

/** Normalized owner -> listeners; subscriptions never cross owners. */
const listenersByOwner = new Map<string, Set<V2IdentityWarningsListener>>();

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/** A NUL cannot occur in a UUID, so the dedupe key is unambiguous. */
function warningKey(warning: V2IdentityWarning): string {
  return `${warning.peerUserUuid}\u0000${warning.senderDeviceUuid}\u0000${warning.kind}`;
}

/** Deliver the new record to the owner's listeners; a broken listener is skipped. */
function notifyOwner(owner: string, warning: V2IdentityWarning): void {
  const listeners = listenersByOwner.get(owner);
  if (listeners === undefined) {
    return;
  }
  for (const listener of Array.from(listeners)) {
    try {
      listener(warning);
    } catch {
      // A broken subscriber must not break the receive path that recorded the warning.
    }
  }
}

/**
 * Record one identity verdict for an owner.
 *
 * `bound` is the expected steady state and `firstContact` is not warned about, so both are
 * ignored. A blank owner, peer user or sender device could never be rendered or scoped, so such
 * a verdict is ignored as well. A repeated `(peerUserUuid, senderDeviceUuid, kind)` keeps its
 * original position and is not re-notified.
 */
export function recordV2IdentityWarning(
  ownerUserUuid: string,
  info: V2ReceiveIdentityInfo,
): void {
  if (info.verdict !== "rebind") {
    return;
  }

  const owner = normalizeId(ownerUserUuid);
  const peerUserUuid = normalizeId(info.userUuid);
  const senderDeviceUuid = normalizeId(info.deviceUuid);
  if (!owner || !peerUserUuid || !senderDeviceUuid) {
    return;
  }

  let warnings = warningsByOwner.get(owner);
  if (warnings === undefined) {
    warnings = [];
    warningsByOwner.set(owner, warnings);
  }

  const record: V2IdentityWarning = Object.freeze({
    peerUserUuid,
    senderDeviceUuid,
    kind: info.verdict,
  });
  const key = warningKey(record);
  if (warnings.some((existing) => warningKey(existing) === key)) {
    return;
  }

  warnings.push(record);
  if (warnings.length > V2_IDENTITY_WARNING_LIMIT) {
    warnings.splice(0, warnings.length - V2_IDENTITY_WARNING_LIMIT);
  }
  notifyOwner(owner, record);
}

/** Take and clear one owner's warnings; a copy is returned in recording order. */
export function drainV2IdentityWarnings(ownerUserUuid: string): V2IdentityWarning[] {
  const owner = normalizeId(ownerUserUuid);
  const warnings = warningsByOwner.get(owner);
  if (warnings === undefined) {
    return [];
  }
  warningsByOwner.delete(owner);
  return [...warnings];
}

/** Forget every owner's warnings; subscriptions stay attached. */
export function clearV2IdentityWarnings(): void {
  warningsByOwner.clear();
}

/**
 * Subscribe to new warnings of one owner.
 *
 * A blank owner yields a no-op unsubscribe. The returned function is idempotent: a repeated call
 * removes the listener once and never touches a later subscription.
 */
export function subscribeV2IdentityWarnings(
  ownerUserUuid: string,
  listener: V2IdentityWarningsListener,
): () => void {
  const owner = normalizeId(ownerUserUuid);
  if (!owner) {
    return () => {};
  }

  let listeners = listenersByOwner.get(owner);
  if (listeners === undefined) {
    listeners = new Set();
    listenersByOwner.set(owner, listeners);
  }
  const ownerListeners = listeners;
  ownerListeners.add(listener);

  let subscribed = true;
  return () => {
    if (!subscribed) {
      return;
    }
    subscribed = false;
    ownerListeners.delete(listener);
    if (ownerListeners.size === 0 && listenersByOwner.get(owner) === ownerListeners) {
      listenersByOwner.delete(owner);
    }
  };
}

/** The exact Russian warning text for one kind; a blank peer name falls back to `собеседника`. */
export function identityWarningText(
  kind: V2IdentityWarning["kind"],
  peerDisplayName: string,
): string {
  const name = peerDisplayName.trim() || FALLBACK_PEER_NAME;
  if (kind === "firstContact") {
    return `Ключ шифрования E2E ${name} получен впервые. Сверьте код проверки шифрования по другому каналу.`;
  }
  return `Ключ шифрования E2E ${name} изменился. Проверьте код, прежде чем доверять этому чату.`;
}
