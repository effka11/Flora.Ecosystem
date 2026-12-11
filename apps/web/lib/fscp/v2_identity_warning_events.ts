/**
 * Process-local fan-out of the v2 sender-identity warnings (D54).
 *
 * `v2_facade` keeps the drain queue for warnings recorded before the UI subscribes; this module
 * delivers the same notices live. The facade imports this module at runtime, so the only edge back
 * is a type import, which keeps the graph one-way.
 */

import type { FscpV2IdentityWarning } from "./v2_facade";
import { normalizeOwnerNorm } from "./legacy_sources";

type V2IdentityWarningListener = (warning: FscpV2IdentityWarning) => void;

/** Listeners of one normalized owner. */
const listenersByOwner = new Map<string, Set<V2IdentityWarningListener>>();

/**
 * Subscribe `listener` to the identity warnings of `ownerUserUuid`.
 *
 * Returns an idempotent unsubscribe. A blank owner has no listeners and yields a no-op unsubscribe.
 */
export function subscribeV2IdentityWarnings(
  ownerUserUuid: string,
  listener: V2IdentityWarningListener,
): () => void {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return () => undefined;

  let listeners = listenersByOwner.get(owner);
  if (listeners === undefined) {
    listeners = new Set();
    listenersByOwner.set(owner, listeners);
  }
  const ownerListeners = listeners;
  ownerListeners.add(listener);

  return () => {
    ownerListeners.delete(listener);
    if (ownerListeners.size === 0 && listenersByOwner.get(owner) === ownerListeners) {
      listenersByOwner.delete(owner);
    }
  };
}

/**
 * Deliver one warning to the listeners of `ownerUserUuid`.
 *
 * A blank owner has no listeners. A throwing listener is isolated so the remaining listeners still
 * receive the warning.
 */
export function emitV2IdentityWarning(
  ownerUserUuid: string,
  warning: FscpV2IdentityWarning,
): void {
  const owner = normalizeOwnerNorm(ownerUserUuid);
  if (!owner) return;
  const listeners = listenersByOwner.get(owner);
  if (listeners === undefined) return;
  for (const listener of [...listeners]) {
    try {
      listener(warning);
    } catch {
      // A broken listener must not block the others.
    }
  }
}
