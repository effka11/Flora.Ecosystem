import { beforeEach, describe, expect, it, vi } from "vitest";

import type { V2HistoryBackupKeyMaterial } from "@flora/client-core/fscp";

const secureValues = new Map<string, string>();
const mmkvValues = new Map<string, string>();

vi.mock("expo-secure-store", () => ({
  getItemAsync: vi.fn(async (key: string) => secureValues.get(key) ?? null),
  setItemAsync: vi.fn(async (key: string, value: string) => {
    secureValues.set(key, value);
  }),
  deleteItemAsync: vi.fn(async (key: string) => {
    secureValues.delete(key);
  }),
}));

vi.mock("@/lib/mmkv", () => ({
  mmkv: {
    getString: (key: string) => mmkvValues.get(key),
    set: (key: string, value: string) => {
      mmkvValues.set(key, value);
    },
    delete: (key: string) => {
      mmkvValues.delete(key);
    },
  },
}));

import {
  clearAllV2HistoryBackupKeys,
  getV2HistoryBackupKeyStore,
} from "./v2_history_backup_key_store";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OTHER = "22222222-2222-4222-8222-222222222222";
const MATERIAL: V2HistoryBackupKeyMaterial = {
  keyBase64Url: "A".repeat(43),
  kdf: {
    name: "argon2id",
    memoryKiB: 65_536,
    iterations: 3,
    parallelism: 1,
    saltBase64Url: "A".repeat(22),
  },
};

beforeEach(() => {
  secureValues.clear();
  mmkvValues.clear();
});

describe("mobile v2 history backup key store", () => {
  it("stores, loads and clears one owner's key material after normalization", async () => {
    const store = getV2HistoryBackupKeyStore();
    await store.save(`  ${OWNER.toUpperCase()}  `, MATERIAL);
    await expect(store.load(OWNER)).resolves.toEqual(MATERIAL);
    await expect(store.load(OTHER)).resolves.toBeNull();
    expect(secureValues.has(`flora.fscp.v2.historyKey.${OWNER}`)).toBe(true);

    await store.clear?.(OWNER);
    await expect(store.load(OWNER)).resolves.toBeNull();
    expect(mmkvValues.has("flora.fscp.v2.historyKey.owners")).toBe(false);
  });

  it("drops corrupt material and clears every indexed owner", async () => {
    const store = getV2HistoryBackupKeyStore();
    await store.save(OWNER, MATERIAL);
    await store.save(OTHER, MATERIAL);
    secureValues.set(`flora.fscp.v2.historyKey.${OWNER}`, '{"keyBase64Url":"bad"}');
    await expect(store.load(OWNER)).resolves.toBeNull();
    expect(secureValues.has(`flora.fscp.v2.historyKey.${OWNER}`)).toBe(false);
    await expect(store.load(OTHER)).resolves.toEqual(MATERIAL);

    await clearAllV2HistoryBackupKeys();
    await expect(store.load(OTHER)).resolves.toBeNull();
    expect(secureValues.size).toBe(0);
  });
});
