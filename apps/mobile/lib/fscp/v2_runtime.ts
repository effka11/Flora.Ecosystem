/**
 * Process-wide lazy host runtime for the FCS-2 stack.
 *
 * The native bridge is a singleton, so the handshake and the host composition are process-wide
 * resources: every caller shares one host and the handshake happens at most once. The runtime
 * starts on first use, stays stopped when the build has no native module, and lets a later call
 * retry after a failed start.
 *
 * The active-bundle reader is pure: it only exposes the public §3.2 `deviceUuid` of the published
 * bundle. No business logic, no Expo/React Native import, so the layer runs in node vitest and
 * inside Hermes.
 */

import type { FscpV2DeviceBundlesDto } from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";

/** Process-wide seams the runtime needs; the Expo binding supplies the real ones. */
export type V2RuntimeDeps = Readonly<{
  isAvailable: () => boolean;
  handshake: () => void;
  createHost: () => FscpV2Host;
}>;

/** Lazy runtime surface shared by every consumer in the process. */
export type V2Runtime = Readonly<{
  available: () => boolean;
  ensureStarted: () => boolean;
  host: () => FscpV2Host | null;
  forgetSessions: (ownerUserUuid?: string) => void;
}>;

/**
 * Bind the runtime to its process-wide dependencies.
 *
 * `ensureStarted` is idempotent: after a successful start it returns true without touching the
 * deps again. While `isAvailable` reports false nothing is started. A throwing handshake or
 * `createHost` leaves no host behind and returns false, so the next call starts from scratch.
 * `forgetSessions` never starts the runtime: before a successful start there is nothing to forget.
 * `available` only probes `isAvailable`: it never runs the handshake, creates a host or touches
 * the started state, and turns a throwing probe into false.
 */
export function createV2Runtime(deps: V2RuntimeDeps): V2Runtime {
  let started = false;
  let host: FscpV2Host | null = null;

  const available = (): boolean => {
    try {
      return deps.isAvailable();
    } catch {
      return false;
    }
  };

  const ensureStarted = (): boolean => {
    if (started) {
      return true;
    }
    try {
      if (!deps.isAvailable()) {
        return false;
      }
      deps.handshake();
      host = deps.createHost();
    } catch {
      host = null;
      return false;
    }
    started = true;
    return true;
  };

  const currentHost = (): FscpV2Host | null => (ensureStarted() ? host : null);

  const forgetSessions = (ownerUserUuid?: string): void => {
    if (host !== null) {
      host.forgetSessions(ownerUserUuid);
    }
  };

  return { available, ensureStarted, host: currentHost, forgetSessions };
}

/**
 * Read the device uuid of the published active §3.2 bundle, or null when the bundle carries no
 * usable id. The device uuid is a UUID, so surrounding whitespace is trimmed before use.
 */
export function activeDeviceUuidFromBundles(bundles: FscpV2DeviceBundlesDto): string | null {
  const activeBundle = bundles.activeBundle ?? null;
  const value = activeBundle === null ? null : activeBundle.deviceUuid;
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length === 0 ? null : trimmed;
}
