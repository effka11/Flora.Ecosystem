/**
 * Registry-backed sender facts for an incoming `fscp2:` message (web twin of
 * `apps/mobile/lib/fscp/v2_sender_facts.ts`).
 *
 * The receive kernel's credential gate asks for two facts about the sender device: its registry
 * status and whether its epoch is current. This resolver answers them from the sender's active
 * device list (`GET /api/messaging/e2e/users/{userUuid}/devices`, already the source for v2 send
 * recipients). The owner's own messages are solid by construction: the send path proved the local
 * active bundle, so the registry is not read. A peer device missing from the list is `unknown`
 * with a non-current epoch; the kernel then rejects a fresh wire, while an exact replay still
 * opens.
 *
 * A failed registry read is fail-open: a rejected request (network, non-ok, malformed body) and a
 * synchronous throw resolve to the same solid defaults the previous hardcoded path used. The
 * server that accepted the wire for this viewer has already checked the device status and the
 * epoch, and an unavailable registry must not drop every incoming message. The read, a fail-open
 * one included, is cached per sender user for a TTL, and concurrent resolves share one in-flight
 * read.
 *
 * No UI, storage or logging here; the registry read and the clock are injected, so this layer runs
 * in node tests and in the browser.
 */

import type { FscpV2SenderDeviceStatus } from "@flora/client-core/fscp/v2";
import { getUserDevicesV2, type UserDevicesV2 } from "../messaging_e2e_v2_api";

/** The two facts the v2 receive kernel reads before it opens a wire. */
export type V2SenderFacts = Readonly<{
  senderDeviceStatus: FscpV2SenderDeviceStatus;
  senderEpochCurrent: boolean;
}>;

/** Injected seams: the active-device read and the clock the TTL is measured on. */
export type V2SenderFactsDeps = Readonly<{
  getActiveDevices: (userUuid: string) => Promise<UserDevicesV2>;
  nowMs?: () => number;
  ttlMs?: number;
}>;

/** Sender-fact lookup used by the v2 facade before it builds a receive request. */
export type V2SenderFactsResolver = Readonly<{
  resolve(
    ownerUserUuid: string,
    senderUserUuid: string,
    senderDeviceUuid: string,
  ): Promise<V2SenderFacts>;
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
  devices: Promise<UserDevicesV2 | null>;
  /** Read completion plus the TTL; `null` while the read is in flight. */
  expiresAtMs: number | null;
};

function defaultNowMs(): number {
  return Date.now();
}

/** IDs compare case-insensitively, matching the account-id rule of the FSCP path. */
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
export function createV2SenderFactsResolver(deps: V2SenderFactsDeps): V2SenderFactsResolver {
  const nowMs = deps.nowMs ?? defaultNowMs;
  const configuredTtlMs = deps.ttlMs ?? DEFAULT_TTL_MS;
  const ttlMs = configuredTtlMs > 0 ? configuredTtlMs : DEFAULT_TTL_MS;
  const cache = new Map<string, RegistryCacheEntry>();

  const fetchDevices = async (senderUserUuid: string): Promise<UserDevicesV2 | null> => {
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
  ): Promise<UserDevicesV2 | null> => {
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
    if (registry === null) {
      // Fail-open: the server with `fcs2` already checked status and epoch on wire acceptance.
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

let productionResolver: V2SenderFactsResolver | null = null;
let testResolver: V2SenderFactsResolver | null = null;

function defaultResolver(): V2SenderFactsResolver {
  if (productionResolver === null) {
    productionResolver = createV2SenderFactsResolver({
      getActiveDevices: (userUuid) => getUserDevicesV2(userUuid),
    });
  }
  return productionResolver;
}

/**
 * Install or remove the test registry read and drop the cached reads.
 *
 * Production never calls this: the singleton then reads
 * `GET /api/messaging/e2e/users/{userUuid}/devices` through the session coordinator.
 */
export function setV2SenderFactsForTests(
  next: V2SenderFactsDeps["getActiveDevices"] | null,
): void {
  testResolver = next === null ? null : createV2SenderFactsResolver({ getActiveDevices: next });
}

/** Resolve the sender facts of one receive request through the active registry resolver. */
export async function resolveV2SenderFacts(
  ownerUserUuid: string,
  senderUserUuid: string,
  senderDeviceUuid: string,
): Promise<V2SenderFacts> {
  return (testResolver ?? defaultResolver()).resolve(
    ownerUserUuid,
    senderUserUuid,
    senderDeviceUuid,
  );
}
