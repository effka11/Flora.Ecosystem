/**
 * Chat-local trigger of the v2 bootstrap gate.
 *
 * The chat tree must not import `@/lib/fscp` (the chat FSCP absence gate), so the send-failure
 * path signals through this dependency-free module instead of reaching into the gate. Listeners
 * are isolated: a listener that throws neither stops the others nor escapes to the caller.
 */

type V2BootstrapGateListener = () => void;

const listeners = new Set<V2BootstrapGateListener>();

/** Notify every listener current at request time once; an empty set is a no-op. */
export function requestV2BootstrapGate(): void {
  for (const listener of [...listeners]) {
    try {
      listener();
    } catch {
      // One failing subscriber must not suppress the rest.
    }
  }
}

/** Register `listener`; the returned unsubscribe is idempotent. */
export function subscribeV2BootstrapGate(listener: () => void): () => void {
  listeners.add(listener);
  let subscribed = true;
  return () => {
    if (!subscribed) return;
    subscribed = false;
    listeners.delete(listener);
  };
}
