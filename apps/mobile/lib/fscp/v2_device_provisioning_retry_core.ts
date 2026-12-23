/**
 * Portable in-flight coordinator for v2 device provisioning.
 *
 * Login and background callers may request provisioning for the same owner at once. This layer
 * shares one attempt per owner while it runs, hands every joined caller the same result and
 * clears the entry on settle. A thrown or rejecting attempt is mapped to the closed `failed` /
 * `unexpected` verdict, so neither `provisionForOwner` nor the background `retryForOwner` can
 * reject the caller. The attempt itself owns every protocol decision; nothing here logs, stores
 * or retries.
 */

import type { V2DeviceProvisioningResult } from "./v2_device_provisioning_core";

/** One attempt for one owner over the provisioning choreographer. */
export type V2DeviceProvisioningAttempt = (
  ownerUserUuid: string,
) => Promise<V2DeviceProvisioningResult>;

/** Shared surface: the login entry and the background retry entry share the in-flight attempt. */
export type V2DeviceProvisioningRunner = Readonly<{
  provisionForOwner(ownerUserUuid: string): Promise<V2DeviceProvisioningResult>;
  retryForOwner(ownerUserUuid: string): Promise<V2DeviceProvisioningResult>;
}>;

const UNEXPECTED_FAILED: V2DeviceProvisioningResult = {
  kind: "failed",
  stage: "unexpected",
  code: null,
};

/**
 * Bind the runner to its attempt.
 *
 * The in-flight key is the trimmed lower-case owner, matching how ids are compared across the v2
 * stack. Concurrent calls for the same owner return the same promise; a blank owner never enters
 * the map. The entry is removed on every settle, so a later trigger starts a fresh attempt.
 */
export function createV2DeviceProvisioningRunner(
  attempt: V2DeviceProvisioningAttempt,
): V2DeviceProvisioningRunner {
  const inFlight = new Map<string, Promise<V2DeviceProvisioningResult>>();

  const invoke = (ownerUserUuid: string): Promise<V2DeviceProvisioningResult> => {
    let pending: Promise<V2DeviceProvisioningResult>;
    try {
      pending = Promise.resolve(attempt(ownerUserUuid));
    } catch {
      return Promise.resolve(UNEXPECTED_FAILED);
    }
    return pending.catch((): V2DeviceProvisioningResult => UNEXPECTED_FAILED);
  };

  const run = (ownerUserUuid: string): Promise<V2DeviceProvisioningResult> => {
    const owner = typeof ownerUserUuid === "string" ? ownerUserUuid : "";
    const key = owner.trim().toLowerCase();
    if (key.length === 0) {
      return invoke(owner);
    }
    const existing = inFlight.get(key);
    if (existing !== undefined) {
      return existing;
    }
    const pending = invoke(owner);
    inFlight.set(key, pending);
    const clear = () => {
      if (inFlight.get(key) === pending) {
        inFlight.delete(key);
      }
    };
    pending.then(clear, clear);
    return pending;
  };

  return {
    provisionForOwner: run,
    retryForOwner: run,
  };
}
