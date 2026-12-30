/**
 * Registry-backed sender facts for an incoming `fscp2:` message (`FCS2-5b`, mobile slice 102a).
 *
 * The kernel decides whether a wire opens, so it needs the sender device status and whether the
 * sender epoch is current. This resolver answers those two facts from the sender's active device
 * list. The owner's own messages are solid by construction: the send path already proved the local
 * active bundle, so the registry is not read. A peer device missing from the list is `unknown`
 * with a non-current epoch; the kernel then rejects a fresh wire, while an exact replay still
 * opens.
 *
 * A failed registry read is fail-open: a non-ok response and a transport throw both resolve to the
 * same solid defaults the thread path uses. The server that accepted the wire for this viewer has
 * already checked the device status and the epoch, and an unavailable registry must not drop every
 * incoming message. The read, a fail-open one included, is cached per sender user for a TTL, and
 * concurrent resolves share one in-flight read.
 *
 * No Expo/React Native, network, storage or logging here; the registry read and the clock are
 * injected, so this layer runs in node vitest and in Hermes.
 */

import type { FscpV2SenderDeviceStatus } from "../../modules/flora_client_ffi/src/bridge";
import type { V2ActiveDevices } from "./v2_approve_api";

/** The two facts the v2 receive kernel reads before it opens a wire. */
export type V2SenderFacts = Readonly<{
  senderDeviceStatus: FscpV2SenderDeviceStatus;
  senderEpochCurrent: boolean;
}>;

/** Injected seams: the active-device read and the clock the TTL is measured on. */
export type V2SenderFactsDeps = Readonly<{
  getActiveDevices: (userUuid: string) => Promise<V2ActiveDevices>;
  nowMs?: () => number;
  ttlMs?: number;
}>;

const DEFAULT_TTL_MS = 60_000;

const SOLID_FACTS: V2SenderFacts = Object.freeze({
  senderDeviceStatus: "active",
  senderEpochCurrent: true,
});

const UNKNOWN_FACTS: V2SenderFacts = Object.freeze({
  senderDeviceStatus: "unknown",
  senderEpochCurrent: false,
});

type RegistryCacheEntry = {
  /** The shared read; resolves to `null` when the registry is unavailable (fail-open). */
  devices: Promise<V2ActiveDevices | null>;
  /** Read completion plus the TTL; `null` while the read is in flight. */
  expiresAtMs: number | null;
};

function defaultNowMs(): number {
  return Date.now();
}

/** IDs compare case-insensitively, matching the native UUID canonicalization. */
function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

/**
 * Bind the resolver to the registry read and the clock.
 *
 * The owner's own message never touches the registry. A peer message reads the sender's list at
 * most once per TTL, and parallel resolves of the same sender await the same in-flight read.
 * Missing, failed and thrown reads all resolve; this function never rejects.
 */
export function createV2SenderFactsResolver(deps: V2SenderFactsDeps): {
  resolve(
    ownerUserUuid: string,
    senderUserUuid: string,
    senderDeviceUuid: string,
  ): Promise<V2SenderFacts>;
} {
  const nowMs = deps.nowMs ?? defaultNowMs;
  const configuredTtlMs = deps.ttlMs ?? DEFAULT_TTL_MS;
  const ttlMs = configuredTtlMs > 0 ? configuredTtlMs : DEFAULT_TTL_MS;
  const cache = new Map<string, RegistryCacheEntry>();

  const fetchDevices = async (senderUserUuid: string): Promise<V2ActiveDevices | null> => {
    try {
      return await deps.getActiveDevices(senderUserUuid);
    } catch {
      // Fail-open: the wire was already accepted by a server that saw the registry.
      return null;
    }
  };

  const readDevices = async (
    senderKey: string,
    senderUserUuid: string,
  ): Promise<V2ActiveDevices | null> => {
    const cached = cache.get(senderKey);
    if (cached !== undefined) {
      if (cached.expiresAtMs === null || nowMs() < cached.expiresAtMs) {
        return cached.devices;
      }
      cache.delete(senderKey);
    }

    const devices = fetchDevices(senderUserUuid);
    const entry: RegistryCacheEntry = { devices, expiresAtMs: null };
    cache.set(senderKey, entry);

    const result = await devices;
    // A read that finished after its entry was replaced must not extend the new entry's TTL.
    if (cache.get(senderKey) === entry) {
      entry.expiresAtMs = nowMs() + ttlMs;
    }
    return result;
  };

  const resolve = async (
    ownerUserUuid: string,
    senderUserUuid: string,
    senderDeviceUuid: string,
  ): Promise<V2SenderFacts> => {
    const senderKey = normalizeId(senderUserUuid);
    if (normalizeId(ownerUserUuid) === senderKey) {
      return SOLID_FACTS;
    }

    const registry = await readDevices(senderKey, senderUserUuid);
    if (registry === null || !registry.ok) {
      // Fail-open: the server with `fcs2` already checked status and epoch on wire acceptance,
      // and the web path ships the same defaults.
      return SOLID_FACTS;
    }

    const deviceKey = normalizeId(senderDeviceUuid);
    const known = registry.devices.some(
      (device) => normalizeId(device.deviceUuid) === deviceKey,
    );
    // Pending, revoked and gone devices are not told apart: the kernel rejects a fresh wire for
    // all three, while an exact replay is stored before this flag is read.
    return known ? SOLID_FACTS : UNKNOWN_FACTS;
  };

  return { resolve };
}
