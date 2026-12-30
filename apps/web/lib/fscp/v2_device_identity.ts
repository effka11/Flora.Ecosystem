/**
 * Per-browser FCS-2 v2 device identifier (`flora.fscp.v2.deviceUuid`).
 *
 * The value names the genesis device of a v2 bootstrap and is not a secret: it must never be used
 * as key material. v1 material is not read here. A canonical stored value is reused; an absent or
 * malformed one is replaced by `crypto.randomUUID()` and written back best-effort, so an
 * unavailable `localStorage` (SSR, denied storage) still yields a usable identifier for the call.
 */

export const V2_DEVICE_UUID_STORAGE_KEY = "flora.fscp.v2.deviceUuid";

/** The storage surface the identifier needs; a real `Storage` and test doubles both fit. */
export type V2DeviceUuidStorage = Pick<Storage, "getItem" | "setItem">;

/** Canonical 8-4-4-4-12 hex UUID, case-insensitive. */
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** The page-local storage, or `null` when the global is missing or blocked. */
function defaultV2DeviceUuidStorage(): V2DeviceUuidStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    // Reading the global itself can throw in a sandboxed document.
    return null;
  }
}

/**
 * The stored v2 device identifier of this browser, or a fresh one written back.
 *
 * A canonical stored value is returned lowercased; a malformed or empty one is replaced. Passing
 * `null` disables persistence (SSR, tests, denied storage). A failed read or write never throws:
 * the fresh identifier is still returned.
 */
export function getOrCreateV2DeviceUuid(storage?: V2DeviceUuidStorage | null): string {
  const store = storage === undefined ? defaultV2DeviceUuidStorage() : storage;

  if (store !== null) {
    try {
      const stored = store.getItem(V2_DEVICE_UUID_STORAGE_KEY);
      if (typeof stored === "string" && UUID_PATTERN.test(stored)) {
        return stored.toLowerCase();
      }
    } catch {
      // A blocked read falls through to a fresh identifier.
    }
  }

  const fresh = crypto.randomUUID();
  if (store !== null) {
    try {
      store.setItem(V2_DEVICE_UUID_STORAGE_KEY, fresh);
    } catch {
      // Persistence is best-effort; the in-memory identifier is still valid.
    }
  }
  return fresh;
}
