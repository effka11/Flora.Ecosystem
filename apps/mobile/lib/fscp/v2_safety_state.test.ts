import { describe, expect, it } from "vitest";

import type { V2SafetyIdentity } from "./v2_safety_number";
import {
  createV2SafetyStateStore,
  V2_SAFETY_STATE_KEY_PREFIX,
  type V2SafetyStateStorage,
  type V2SafetyStoredState,
} from "./v2_safety_state";

const OWNER = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d";
const CONVERSATION = "f0e1d2c3-b4a5-4968-8778-695a4b3c2d1e";
const KEY = `fscp.v2.safety.v1.${OWNER}.${CONVERSATION}`;

/** `SHA-512` rendered as 128 lowercase hex characters. */
const SAFETY_NUMBER = "0123456789abcdef".repeat(8);
const UPDATED_AT = "2026-12-09T10:15:30.000Z";

const FIRST: V2SafetyIdentity = {
  userUuid: "11111111-1111-4111-8111-111111111111",
  keyEpochId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  ed25519PublicKeyBase64Url: "ed25519-first-public-key",
  mlDsa65PublicKeyBase64Url: "ml-dsa-65-first-public-key",
};

const SECOND: V2SafetyIdentity = {
  userUuid: "22222222-2222-4222-8222-222222222222",
  keyEpochId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
  ed25519PublicKeyBase64Url: "ed25519-second-public-key",
  mlDsa65PublicKeyBase64Url: "ml-dsa-65-second-public-key",
};

const STORED: V2SafetyStoredState = {
  state: {
    safetyNumber: SAFETY_NUMBER,
    first: FIRST,
    second: SECOND,
    verified: true,
  },
  updatedAt: UPDATED_AT,
};

type StorageCall =
  | Readonly<{ op: "read"; key: string }>
  | Readonly<{ op: "write"; key: string; value: string }>
  | Readonly<{ op: "remove"; key: string }>;

type FakeStorage = Readonly<{
  storage: V2SafetyStateStorage;
  entries: Map<string, string>;
  calls: StorageCall[];
}>;

/** In-memory storage that records every call in order. */
function fakeStorage(initial: readonly (readonly [string, string])[] = []): FakeStorage {
  const entries = new Map<string, string>(initial);
  const calls: StorageCall[] = [];
  const storage: V2SafetyStateStorage = {
    read: async (key) => {
      calls.push({ op: "read", key });
      return entries.get(key) ?? null;
    },
    write: async (key, value) => {
      calls.push({ op: "write", key, value });
      entries.set(key, value);
    },
    remove: async (key) => {
      calls.push({ op: "remove", key });
      entries.delete(key);
    },
  };
  return { storage, entries, calls };
}

/** A storage whose chosen operation rejects; the store must pass the failure through. */
function throwingStorage(
  failing: "read" | "write" | "remove",
  failure: Error,
): V2SafetyStateStorage {
  return {
    read: () => (failing === "read" ? Promise.reject(failure) : Promise.resolve(null)),
    write: () => (failing === "write" ? Promise.reject(failure) : Promise.resolve()),
    remove: () => (failing === "remove" ? Promise.reject(failure) : Promise.resolve()),
  };
}

/** The canonical state as a mutable plain object, for targeted corruption. */
function validState(): Record<string, unknown> {
  return {
    safetyNumber: SAFETY_NUMBER,
    first: { ...FIRST },
    second: { ...SECOND },
    verified: true,
  };
}

/** One stored record; an absent `updatedAt` is dropped from the JSON. */
function rawRecord(state: Record<string, unknown>, updatedAt?: unknown): string {
  return JSON.stringify({ state, updatedAt });
}

/** Seed one raw record under the canonical key and load it. */
async function loadRaw(raw: string): Promise<V2SafetyStoredState | null> {
  const { storage } = fakeStorage([[KEY, raw]]);
  return createV2SafetyStateStore({ storage }).load(OWNER, CONVERSATION);
}

const IDENTITY_SLOTS = ["first", "second"] as const;

const IDENTITY_FIELDS = [
  "userUuid",
  "keyEpochId",
  "ed25519PublicKeyBase64Url",
  "mlDsa65PublicKeyBase64Url",
] as const;

const MALFORMED_JSON: readonly Readonly<{ label: string; raw: string }>[] = [
  { label: "truncated object", raw: '{"state":' },
  { label: "array", raw: "[]" },
  { label: "string", raw: '"safety"' },
  { label: "null", raw: "null" },
  { label: "number", raw: "42" },
  { label: "missing state", raw: JSON.stringify({ updatedAt: UPDATED_AT }) },
  {
    label: "non-object state",
    raw: JSON.stringify({ state: "safety", updatedAt: UPDATED_AT }),
  },
];

const MALFORMED_SAFETY_NUMBERS: readonly Readonly<{ label: string; value: unknown }>[] = [
  { label: "127 characters", value: SAFETY_NUMBER.slice(1) },
  { label: "129 characters", value: `${SAFETY_NUMBER}0` },
  { label: "uppercase hex", value: SAFETY_NUMBER.toUpperCase() },
  { label: "empty", value: "" },
  { label: "non-string", value: 128 },
];

const MALFORMED_VERIFIED: readonly Readonly<{ label: string; value: unknown }>[] = [
  { label: "string", value: "true" },
  { label: "number", value: 1 },
  { label: "missing", value: undefined },
];

const MALFORMED_UPDATED_AT: readonly Readonly<{ label: string; value: unknown }>[] = [
  { label: "empty", value: "" },
  { label: "blank", value: "   " },
  { label: "missing", value: undefined },
  { label: "number", value: 1 },
];

describe("createV2SafetyStateStore", () => {
  it("round-trips the exact stored state through save and load", async () => {
    const { storage } = fakeStorage();
    const store = createV2SafetyStateStore({ storage });

    await store.save(OWNER, CONVERSATION, STORED);
    const loaded = await store.load(OWNER, CONVERSATION);

    expect(loaded).toEqual(STORED);
    expect(loaded).not.toBe(STORED);
  });

  it("normalizes owner and conversation into one lower-case key", async () => {
    const { storage, entries } = fakeStorage();
    const store = createV2SafetyStateStore({ storage });

    await store.save(`  ${OWNER.toUpperCase()}\t`, `\n${CONVERSATION.toUpperCase()}  `, STORED);

    expect([...entries.keys()]).toEqual([KEY]);
    expect(await store.load(` ${OWNER} `, `${CONVERSATION}\t`)).toEqual(STORED);
  });

  it("exports the key prefix and builds the key from it", async () => {
    expect(V2_SAFETY_STATE_KEY_PREFIX).toBe("fscp.v2.safety.v1.");
    const { storage, entries } = fakeStorage();

    await createV2SafetyStateStore({ storage }).save(OWNER, CONVERSATION, STORED);

    expect([...entries.keys()]).toEqual([
      `${V2_SAFETY_STATE_KEY_PREFIX}${OWNER}.${CONVERSATION}`,
    ]);
    expect([...entries.keys()]).toEqual([KEY]);
  });

  it("treats a blank owner or conversation as no record and no storage call", async () => {
    const blanks: readonly (readonly [string, string])[] = [
      ["", CONVERSATION],
      ["   ", CONVERSATION],
      [OWNER, ""],
      [OWNER, " \t\n "],
    ];

    for (const [owner, conversation] of blanks) {
      const { storage, calls } = fakeStorage();
      const store = createV2SafetyStateStore({ storage });

      expect(await store.load(owner, conversation)).toBeNull();
      await store.save(owner, conversation, STORED);
      await store.clear(owner, conversation);

      expect(calls).toHaveLength(0);
    }
  });

  it("loads a missing record as null and reads with the canonical key", async () => {
    const { storage, calls } = fakeStorage();

    const loaded = await createV2SafetyStateStore({ storage }).load(OWNER, CONVERSATION);

    expect(loaded).toBeNull();
    expect(calls).toEqual([{ op: "read", key: KEY }]);
  });

  it("returns null for unreadable or non-object JSON", async () => {
    for (const testCase of MALFORMED_JSON) {
      expect(await loadRaw(testCase.raw), testCase.label).toBeNull();
    }
  });

  it("returns null for a safety number outside 128 lowercase hex characters", async () => {
    for (const testCase of MALFORMED_SAFETY_NUMBERS) {
      const state = { ...validState(), safetyNumber: testCase.value };

      expect(await loadRaw(rawRecord(state)), testCase.label).toBeNull();
    }
  });

  it("returns null for a missing or blank identity field", async () => {
    const malformedValues: readonly (readonly [string, unknown])[] = [
      ["missing", undefined],
      ["empty", ""],
      ["blank", "   "],
    ];

    for (const slot of IDENTITY_SLOTS) {
      for (const field of IDENTITY_FIELDS) {
        for (const [label, value] of malformedValues) {
          const state = validState();
          state[slot] = { ...(slot === "first" ? FIRST : SECOND), [field]: value };

          expect(await loadRaw(rawRecord(state)), `${slot}.${field} ${label}`).toBeNull();
        }
      }
    }
  });

  it("returns null for a non-boolean or missing verified flag", async () => {
    for (const testCase of MALFORMED_VERIFIED) {
      const state = { ...validState(), verified: testCase.value };

      expect(await loadRaw(rawRecord(state)), testCase.label).toBeNull();
    }
  });

  it("returns null for a missing, blank or non-string updatedAt", async () => {
    for (const testCase of MALFORMED_UPDATED_AT) {
      expect(await loadRaw(rawRecord(validState(), testCase.value)), testCase.label).toBeNull();
    }
  });

  it("drops unknown fields when loading a valid record", async () => {
    const state = {
      ...validState(),
      extraStateField: "ignored",
      first: { ...FIRST, extraIdentityField: "ignored" },
    };
    const raw = JSON.stringify({ state, updatedAt: UPDATED_AT, extraTopLevel: "ignored" });

    const loaded = await loadRaw(raw);

    expect(loaded).toEqual(STORED);
    expect(Object.keys(loaded?.state.first ?? {}).sort()).toEqual([
      "ed25519PublicKeyBase64Url",
      "keyEpochId",
      "mlDsa65PublicKeyBase64Url",
      "userUuid",
    ]);
  });

  it("returns null when the storage read throws", async () => {
    const failure = new Error("secure store unavailable");
    const store = createV2SafetyStateStore({ storage: throwingStorage("read", failure) });

    await expect(store.load(OWNER, CONVERSATION)).resolves.toBeNull();
  });

  it("writes only the canonical fields", async () => {
    const withExtras = {
      state: {
        safetyNumber: SAFETY_NUMBER,
        first: { ...FIRST, extraIdentityField: "dropped" },
        second: { ...SECOND, extraIdentityField: "dropped" },
        verified: true,
        extraStateField: "dropped",
      },
      updatedAt: UPDATED_AT,
      extraTopLevel: "dropped",
    } as unknown as V2SafetyStoredState;
    const { storage, calls } = fakeStorage();

    await createV2SafetyStateStore({ storage }).save(OWNER, CONVERSATION, withExtras);

    expect(calls).toHaveLength(1);
    const call = calls[0];
    expect(call.op).toBe("write");
    if (call.op !== "write") {
      throw new Error("the store must perform exactly one write");
    }
    expect(call.key).toBe(KEY);
    const persisted: unknown = JSON.parse(call.value);
    expect(persisted).toEqual(STORED);
    expect(Object.keys(persisted as Record<string, unknown>).sort()).toEqual([
      "state",
      "updatedAt",
    ]);
  });

  it("removes the exact normalized key on clear", async () => {
    const { storage, entries, calls } = fakeStorage([[KEY, JSON.stringify(STORED)]]);

    await createV2SafetyStateStore({ storage }).clear(
      `  ${OWNER.toUpperCase()}`,
      `${CONVERSATION.toUpperCase()}  `,
    );

    expect(calls).toEqual([{ op: "remove", key: KEY }]);
    expect(entries.has(KEY)).toBe(false);
  });

  it("propagates write and remove failures", async () => {
    const writeFailure = new Error("secure store write rejected");
    const writeStore = createV2SafetyStateStore({
      storage: throwingStorage("write", writeFailure),
    });
    await expect(writeStore.save(OWNER, CONVERSATION, STORED)).rejects.toBe(writeFailure);

    const removeFailure = new Error("secure store remove rejected");
    const removeStore = createV2SafetyStateStore({
      storage: throwingStorage("remove", removeFailure),
    });
    await expect(removeStore.clear(OWNER, CONVERSATION)).rejects.toBe(removeFailure);
  });
});
