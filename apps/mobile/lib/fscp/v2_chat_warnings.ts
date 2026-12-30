/**
 * Chat-screen helpers for the process-local D54 identity-warning queue (mobile slice 143a).
 *
 * The chat screen keeps a peer-scoped list of the warnings `v2_identity_warnings` records: the
 * predicate matches one warning to the open conversation, the merge appends an incoming record
 * with the queue's dedupe key and cap, and the filter keeps only the warnings of one peer. Every
 * helper is pure: the caller's array is never mutated, and a duplicate or an all-passing filter
 * returns the same array reference, so a React state update can skip a re-render. IDs compare
 * case-insensitively, matching the queue that normalizes them on record.
 *
 * No React Native or Expo import here, so the module runs in node vitest and in Hermes.
 */

import {
  V2_IDENTITY_WARNING_LIMIT,
  type V2IdentityWarning,
} from "./v2_identity_warnings";

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/** A NUL cannot occur in a UUID, so the dedupe key is unambiguous. */
function warningKey(warning: V2IdentityWarning): string {
  return `${normalizeId(warning.peerUserUuid)}\u0000${normalizeId(
    warning.senderDeviceUuid,
  )}\u0000${warning.kind}`;
}

/**
 * True when the warning belongs to `peerUserUuid`.
 *
 * Both sides are trimmed and lowercased; a blank peer never matches, mirroring the queue that
 * ignores a verdict without a peer.
 */
export function isV2IdentityWarningForPeer(
  warning: V2IdentityWarning,
  peerUserUuid: string,
): boolean {
  const peer = normalizeId(peerUserUuid);
  if (peer.length === 0) {
    return false;
  }
  return normalizeId(warning.peerUserUuid) === peer;
}

/**
 * Append one warning to a peer-scoped list.
 *
 * A record with the same `(peerUserUuid, senderDeviceUuid, kind)` key is already shown, so the
 * input array is returned unchanged. Otherwise the record is appended and the oldest records are
 * dropped beyond {@link V2_IDENTITY_WARNING_LIMIT}. `current` is never mutated.
 */
export function mergeV2IdentityWarning(
  current: readonly V2IdentityWarning[],
  incoming: V2IdentityWarning,
): readonly V2IdentityWarning[] {
  const key = warningKey(incoming);
  if (current.some((existing) => warningKey(existing) === key)) {
    return current;
  }

  const merged = [...current, incoming];
  if (merged.length > V2_IDENTITY_WARNING_LIMIT) {
    return merged.slice(merged.length - V2_IDENTITY_WARNING_LIMIT);
  }
  return merged;
}

/**
 * Keep the warnings of one peer, preserving their order.
 *
 * A blank peer answers an empty list without reading the warnings. When every warning belongs to
 * the peer the input array is returned as is, so the caller can skip a re-render.
 */
export function filterV2IdentityWarnings(
  warnings: readonly V2IdentityWarning[],
  peerUserUuid: string,
): readonly V2IdentityWarning[] {
  if (normalizeId(peerUserUuid).length === 0) {
    return [];
  }

  const filtered = warnings.filter((warning) =>
    isV2IdentityWarningForPeer(warning, peerUserUuid),
  );
  return filtered.length === warnings.length ? warnings : filtered;
}
