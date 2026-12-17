/**
 * Pure v2 device-identifier core of the mobile app.
 *
 * The value names the local device of a v2 bootstrap and is not a secret: it must never be used
 * as key material. Storage is injected, so the core stays free of React Native and MMKV and runs
 * in node vitest. A canonical stored value is reused; an absent or malformed one is replaced by
 * `newUuid()` and written back best-effort, so a throwing or disabled storage still yields a
 * usable identifier for the call.
 *
 * The FCS-2 kernel pins UUIDv4 for every protocol UUID that is not explicitly v5/v7
 * (`fscp_v2.md` §18): a v7 device id is accepted by the server but rejected when the ratchet
 * state backup serializes `initiatorDeviceUuid`.
 */

import { floraNewUuidV4 } from "../flora_uuid";

export const V2_DEVICE_UUID_STORAGE_KEY = "flora.fscp.v2.deviceUuid";

/** The sync key-value surface the identifier needs; MMKV and test doubles both fit. */
export type V2DeviceUuidStorage = {
  getItem(key: string): string | null | undefined;
  setItem(key: string, value: string): void;
};

/** Canonical lowercase 8-4-4-4-12 UUID with the version-4 and RFC 4122 variant digits. */
const UUID_V4_PATTERN =
  /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

/**
 * The stored v2 device identifier of this installation, or a fresh one written back.
 *
 * A canonical UUIDv4 stored value is returned lowercased; a malformed, non-v4 or empty one is
 * replaced. Passing `null` (or omitting storage) disables persistence. A failed read or write
 * never throws: the fresh identifier is still returned.
 */
export function getOrCreateV2DeviceUuid(
  storage?: V2DeviceUuidStorage | null,
  newUuid: () => string = floraNewUuidV4,
): string {
  const store = storage ?? null;

  if (store !== null) {
    try {
      const stored = store.getItem(V2_DEVICE_UUID_STORAGE_KEY);
      if (typeof stored === "string" && UUID_V4_PATTERN.test(stored)) {
        return stored.toLowerCase();
      }
    } catch {
      // A blocked read falls through to a fresh identifier.
    }
  }

  const fresh = newUuid();
  if (store !== null) {
    try {
      store.setItem(V2_DEVICE_UUID_STORAGE_KEY, fresh);
    } catch {
      // Persistence is best-effort; the in-memory identifier is still valid.
    }
  }
  return fresh;
}
