import { beforeEach, describe, expect, it, vi } from "vitest";

import { V2_SAFETY_STATE_KEY_PREFIX } from "./v2_safety_state";

const store = new Map<string, string>();
let getAllKeysFails = false;

vi.mock("@/lib/mmkv", () => ({
  mmkv: {
    getString: (key: string) => store.get(key),
    set: (key: string, value: string) => {
      store.set(key, value);
    },
    delete: (key: string) => {
      store.delete(key);
    },
    getAllKeys: () => {
      if (getAllKeysFails) {
        throw new Error("mmkv unavailable");
      }
      return [...store.keys()];
    },
  },
}));

// eslint-disable-next-line import/first -- vi.mock must be registered before the module under test loads.
import { clearV2SafetyStates, createV2SafetyStateStorage } from "./v2_safety_state_storage";

const KEY = "fscp.v2.safety.v1.a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d.f0e1d2c3-b4a5-4968-8778-695a4b3c2d1e";
const OTHER_KEY = `${KEY}.other`;

/** Whitespace, quotes and braces that any accidental trimming or re-encoding would change. */
const VALUE = '  {"state":{"verified":true},"updatedAt":"2026-12-09T10:15:30.000Z"}\n';

describe("createV2SafetyStateStorage", () => {
  beforeEach(() => {
    store.clear();
  });

  it("reads back the value written under the same key", async () => {
    const storage = createV2SafetyStateStorage();

    await storage.write(KEY, VALUE);

    await expect(storage.read(KEY)).resolves.toBe(VALUE);
  });

  it("reads a missing key as null", async () => {
    const storage = createV2SafetyStateStorage();

    await expect(storage.read(KEY)).resolves.toBeNull();
  });

  it("removes the key", async () => {
    const storage = createV2SafetyStateStorage();
    await storage.write(KEY, VALUE);

    await storage.remove(KEY);

    expect(store.has(KEY)).toBe(false);
    await expect(storage.read(KEY)).resolves.toBeNull();
  });

  it("passes the key and value through unchanged", async () => {
    const storage = createV2SafetyStateStorage();
    store.set(OTHER_KEY, "untouched");

    await storage.write(KEY, VALUE);

    expect(store.get(KEY)).toBe(VALUE);
    expect(store.size).toBe(2);
    expect(store.get(OTHER_KEY)).toBe("untouched");

    await storage.remove(KEY);

    expect(store.has(KEY)).toBe(false);
    expect(store.get(OTHER_KEY)).toBe("untouched");
  });
});

describe("clearV2SafetyStates", () => {
  beforeEach(() => {
    store.clear();
    getAllKeysFails = false;
  });

  it("deletes every safety-state key and keeps foreign keys", () => {
    const secondSafetyKey = `${V2_SAFETY_STATE_KEY_PREFIX}22222222-2222-4222-8222-222222222222.33333333-3333-4333-8333-333333333333`;
    const foreignKeys = [
      "draft.message.1",
      "fscp.v2.receive.inbox",
      V2_SAFETY_STATE_KEY_PREFIX.slice(0, -1),
      `${V2_SAFETY_STATE_KEY_PREFIX.slice(0, -1)}0.owner.conversation`,
    ];
    store.set(KEY, VALUE);
    store.set(OTHER_KEY, VALUE);
    store.set(secondSafetyKey, VALUE);
    for (const key of foreignKeys) {
      store.set(key, "keep");
    }

    clearV2SafetyStates();

    expect([...store.keys()].sort()).toEqual([...foreignKeys].sort());
    for (const key of foreignKeys) {
      expect(store.get(key), key).toBe("keep");
    }
  });

  it("does not throw when listing the keys fails", () => {
    store.set(KEY, VALUE);
    getAllKeysFails = true;

    expect(() => clearV2SafetyStates()).not.toThrow();

    getAllKeysFails = false;
    expect(store.get(KEY)).toBe(VALUE);
  });

  it("is a no-op when no safety-state key exists", () => {
    store.set("draft.message.1", "keep");

    expect(() => clearV2SafetyStates()).not.toThrow();

    expect([...store.keys()]).toEqual(["draft.message.1"]);
  });
});
