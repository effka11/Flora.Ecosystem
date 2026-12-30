/**
 * Process-local notifications of v2 device provisioning outcomes.
 *
 * The provisioning runtime emits when a device becomes active or starts waiting as pending;
 * `CurrentUserContext` and the bootstrap gate subscribe to refresh their material readiness without
 * polling React state through module globals. Listeners are isolated so one failing subscriber
 * never blocks the others; nothing secret crosses this event.
 */

export type V2ProvisioningEvent = "active" | "pending";

type Listener = (event: V2ProvisioningEvent) => void;

const listenersByOwner = new Map<string, Set<Listener>>();

function normalizeOwner(ownerUserUuid: string): string {
  return ownerUserUuid.trim().toLowerCase();
}

/** Subscribe `listener` to provisioning events of `ownerUserUuid`; returns an idempotent unsubscribe. */
export function subscribeV2ProvisioningEvents(
  ownerUserUuid: string,
  listener: Listener,
): () => void {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return () => undefined;
  let listeners = listenersByOwner.get(owner);
  if (listeners === undefined) {
    listeners = new Set();
    listenersByOwner.set(owner, listeners);
  }
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (listeners.size === 0 && listenersByOwner.get(owner) === listeners) {
      listenersByOwner.delete(owner);
    }
  };
}

/** Deliver one provisioning event to the listeners of `ownerUserUuid`. */
export function emitV2ProvisioningEvent(
  ownerUserUuid: string,
  event: V2ProvisioningEvent,
): void {
  const owner = normalizeOwner(ownerUserUuid);
  if (!owner) return;
  const listeners = listenersByOwner.get(owner);
  if (listeners === undefined) return;
  for (const listener of [...listeners]) {
    try {
      listener(event);
    } catch {
      // A broken subscriber must not block the others or a provisioning pass.
    }
  }
}
