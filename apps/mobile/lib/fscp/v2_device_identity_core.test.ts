import { describe, expect, it, vi } from "vitest";

import {
  V2_DEVICE_UUID_STORAGE_KEY,
  getOrCreateV2DeviceUuid,
  type V2DeviceUuidStorage,
} from "./v2_device_identity_core";

const CANONICAL_UUID = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
const CANONICAL_UUID_UPPER = CANONICAL_UUID.toUpperCase();
const FRESH_UUID = "123e4567-e89b-42d3-a456-426614174000";
const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

type MemoryStorage = {
  storage: V2DeviceUuidStorage;
  values: Map<string, string>;
  calls: string[];
};

function memoryStorage(initial?: string): MemoryStorage {
  const values = new Map<string, string>();
  if (initial !== undefined) values.set(V2_DEVICE_UUID_STORAGE_KEY, initial);
  const calls: string[] = [];
  const storage: V2DeviceUuidStorage = {
    getItem(key) {
      calls.push(`get:${key}`);
      return values.get(key) ?? null;
    },
    setItem(key, value) {
      calls.push(`set:${key}:${value}`);
      values.set(key, value);
    },
  };
  return { storage, values, calls };
}

describe("V2_DEVICE_UUID_STORAGE_KEY", () => {
  it("uses the shared v2 device key", () => {
    expect(V2_DEVICE_UUID_STORAGE_KEY).toBe("flora.fscp.v2.deviceUuid");
  });
});

describe("getOrCreateV2DeviceUuid", () => {
  it("reuses a canonical stored value lowercased without writing", () => {
    const fake = memoryStorage(CANONICAL_UUID_UPPER);
    const newUuid = vi.fn(() => FRESH_UUID);

    const value = getOrCreateV2DeviceUuid(fake.storage, newUuid);

    expect(value).toBe(CANONICAL_UUID);
    expect(newUuid).not.toHaveBeenCalled();
    expect(fake.calls).toEqual([`get:${V2_DEVICE_UUID_STORAGE_KEY}`]);
    expect(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY)).toBe(CANONICAL_UUID_UPPER);
  });

  it("creates and stores a fresh UUID when the slot is absent", () => {
    const fake = memoryStorage();
    const newUuid = vi.fn(() => FRESH_UUID);

    const value = getOrCreateV2DeviceUuid(fake.storage, newUuid);

    expect(value).toBe(FRESH_UUID);
    expect(newUuid).toHaveBeenCalledTimes(1);
    expect(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY)).toBe(FRESH_UUID);
    expect(fake.calls).toEqual([
      `get:${V2_DEVICE_UUID_STORAGE_KEY}`,
      `set:${V2_DEVICE_UUID_STORAGE_KEY}:${FRESH_UUID}`,
    ]);
  });

  it("replaces an undefined stored value", () => {
    const storage: V2DeviceUuidStorage = {
      getItem: () => undefined,
      setItem: () => undefined,
    };

    expect(getOrCreateV2DeviceUuid(storage, () => FRESH_UUID)).toBe(FRESH_UUID);
  });

  it.each(["", "   ", "not-a-uuid", "aaaaaaaa-bbbb-4ccc-8ddd", `${CANONICAL_UUID}0`])(
    "replaces the malformed value %j",
    (initial) => {
      const fake = memoryStorage(initial);

      const value = getOrCreateV2DeviceUuid(fake.storage, () => FRESH_UUID);

      expect(value).toBe(FRESH_UUID);
      expect(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY)).toBe(FRESH_UUID);
    },
  );

  it("replaces a stored UUIDv7 with a fresh UUIDv4", () => {
    const fake = memoryStorage("01a2839b-51c5-7518-98a8-fc41bf7d2227");

    const value = getOrCreateV2DeviceUuid(fake.storage, () => FRESH_UUID);

    expect(value).toBe(FRESH_UUID);
    expect(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY)).toBe(FRESH_UUID);
  });

  it("returns the fresh identifier when the read throws", () => {
    const writes: string[] = [];
    const storage: V2DeviceUuidStorage = {
      getItem() {
        throw new Error("storage read denied");
      },
      setItem(key, value) {
        writes.push(`set:${key}:${value}`);
      },
    };

    expect(getOrCreateV2DeviceUuid(storage, () => FRESH_UUID)).toBe(FRESH_UUID);
    expect(writes).toEqual([`set:${V2_DEVICE_UUID_STORAGE_KEY}:${FRESH_UUID}`]);
  });

  it("returns the fresh identifier when the write throws", () => {
    const storage: V2DeviceUuidStorage = {
      getItem: () => null,
      setItem() {
        throw new Error("storage write denied");
      },
    };

    expect(getOrCreateV2DeviceUuid(storage, () => FRESH_UUID)).toBe(FRESH_UUID);
  });

  it("returns the fresh identifier without touching a null storage", () => {
    const newUuid = vi.fn(() => FRESH_UUID);

    const value = getOrCreateV2DeviceUuid(null, newUuid);

    expect(value).toBe(FRESH_UUID);
    expect(newUuid).toHaveBeenCalledTimes(1);
  });

  it("uses a UUIDv4 generator by default", () => {
    const value = getOrCreateV2DeviceUuid(null);

    expect(value).toMatch(UUID_PATTERN);
  });

  it("uses the injected generator deterministically", () => {
    const first = getOrCreateV2DeviceUuid(null, () => FRESH_UUID);
    const second = getOrCreateV2DeviceUuid(null, () => CANONICAL_UUID);

    expect(first).toBe(FRESH_UUID);
    expect(second).toBe(CANONICAL_UUID);
  });
});
