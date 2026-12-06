import assert from "node:assert/strict";
import test from "node:test";
import {
  getOrCreateV2DeviceUuid,
  V2_DEVICE_UUID_STORAGE_KEY,
  type V2DeviceUuidStorage,
} from "./v2_device_identity.js";

const UUID_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

const STORED_UUID = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";

function assertCanonicalUuid(value: string): void {
  assert.match(value, UUID_PATTERN);
}

type FakeStorageOptions = Readonly<{
  initial?: string;
  getThrows?: boolean;
  setThrows?: boolean;
}>;

type FakeStorage = {
  storage: V2DeviceUuidStorage;
  values: Map<string, string>;
  calls: string[];
};

function fakeStorage(options: FakeStorageOptions = {}): FakeStorage {
  const values = new Map<string, string>();
  if (options.initial !== undefined) values.set(V2_DEVICE_UUID_STORAGE_KEY, options.initial);
  const calls: string[] = [];
  const storage: V2DeviceUuidStorage = {
    getItem: (key) => {
      calls.push(`get:${key}`);
      if (options.getThrows === true) throw new Error("storage read denied");
      return values.get(key) ?? null;
    },
    setItem: (key, value) => {
      calls.push(`set:${key}:${value}`);
      if (options.setThrows === true) throw new Error("storage write denied");
      values.set(key, value);
    },
  };
  return { storage, values, calls };
}

test("generates and persists a canonical UUID", () => {
  const fake = fakeStorage();

  const first = getOrCreateV2DeviceUuid(fake.storage);

  assertCanonicalUuid(first);
  assert.equal(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY), first);
  assert.deepEqual(fake.calls, [
    `get:${V2_DEVICE_UUID_STORAGE_KEY}`,
    `set:${V2_DEVICE_UUID_STORAGE_KEY}:${first}`,
  ]);

  const second = getOrCreateV2DeviceUuid(fake.storage);

  assert.equal(second, first);
  assert.equal(fake.calls.filter((call) => call.startsWith("set:")).length, 1);
});

test("reuses a canonical stored value case-insensitively", () => {
  const fake = fakeStorage({ initial: STORED_UUID.toUpperCase() });

  const value = getOrCreateV2DeviceUuid(fake.storage);

  assert.equal(value, STORED_UUID);
  assert.equal(fake.calls.filter((call) => call.startsWith("set:")).length, 0);
  assert.equal(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY), STORED_UUID.toUpperCase());
});

test("replaces malformed and empty stored values", () => {
  for (const initial of ["", "   ", "not-a-uuid", "aaaaaaaa-bbbb-4ccc-8ddd", `${STORED_UUID}0`]) {
    const fake = fakeStorage({ initial });

    const value = getOrCreateV2DeviceUuid(fake.storage);

    assertCanonicalUuid(value);
    assert.notEqual(value, initial);
    assert.equal(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY), value);
  }
});

test("tolerates a throwing read", () => {
  const fake = fakeStorage({ getThrows: true });

  const value = getOrCreateV2DeviceUuid(fake.storage);

  assertCanonicalUuid(value);
  assert.equal(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY), value);
});

test("tolerates a throwing write and still returns the fresh UUID", () => {
  const fake = fakeStorage({ setThrows: true });

  const value = getOrCreateV2DeviceUuid(fake.storage);

  assertCanonicalUuid(value);
  assert.equal(fake.values.size, 0);
});

test("tolerates a storage that denies both read and write", () => {
  const fake = fakeStorage({ getThrows: true, setThrows: true });

  const value = getOrCreateV2DeviceUuid(fake.storage);

  assertCanonicalUuid(value);
});

test("without storage every call returns a fresh canonical UUID", () => {
  const first = getOrCreateV2DeviceUuid(null);
  const second = getOrCreateV2DeviceUuid(null);

  assertCanonicalUuid(first);
  assertCanonicalUuid(second);
  assert.notEqual(first, second);
});

test("defaults to the global localStorage when no storage is passed", () => {
  const fake = fakeStorage();
  const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: fake.storage });
  try {
    const value = getOrCreateV2DeviceUuid();

    assertCanonicalUuid(value);
    assert.equal(fake.values.get(V2_DEVICE_UUID_STORAGE_KEY), value);
  } finally {
    if (previous === undefined) {
      delete (globalThis as { localStorage?: unknown }).localStorage;
    } else {
      Object.defineProperty(globalThis, "localStorage", previous);
    }
  }
});
