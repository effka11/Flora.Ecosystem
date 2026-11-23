import assert from "node:assert/strict";
import test from "node:test";
import type { FscpProfileRecord } from "@flora/client-core/fscp";
import {
  generateWrapKey,
  sealProfileRecord,
  type FscpSealedVault,
  type SealedProfileBlob,
} from "./sealed_vault.js";
import {
  FSCP_SHADOW_PROFILE_ID,
  buildFscpShadowImportInput,
  discardFscpShadowImport,
  fscpShadowMarkerKey,
  isFscpShadowImportEnabled,
  readFscpShadowImportMarker,
  runFscpShadowImport,
  type FscpShadowImportInputJson,
  type FscpShadowKeyBackupSource,
  type FscpShadowWasm,
} from "./shadow_import.js";

class MemoryLocalStorage {
  readonly map = new Map<string, string>();

  getItem(key: string): string | null {
    return this.map.has(key) ? (this.map.get(key) as string) : null;
  }

  setItem(key: string, value: string): void {
    this.map.set(key, value);
  }

  removeItem(key: string): void {
    this.map.delete(key);
  }
}

async function createMemoryVault(): Promise<FscpSealedVault> {
  let wrapKey: CryptoKey | null = null;
  const profiles = new Map<string, SealedProfileBlob>();
  return {
    async ensureWrapKey() {
      if (!wrapKey) wrapKey = await generateWrapKey();
      return wrapKey;
    },
    async getSealed(ownerNorm) {
      return profiles.get(ownerNorm) ?? null;
    },
    async putSealed(ownerNorm, blob) {
      profiles.set(ownerNorm, blob);
    },
    async deleteSealed(ownerNorm) {
      profiles.delete(ownerNorm);
    },
    async clearAllSealed() {
      profiles.clear();
    },
  };
}

const ACCOUNT = "alice@example.test";
const PROFILE_RECORD: FscpProfileRecord = {
  agreementPrivateB64: "agreement-b64",
  signingPrivateB64: "signing-b64",
  deviceUuidFromServer: "device-uuid",
};

/**
 * The smallest writer that matches the Rust planner's contract: one profile step, plus
 * `fscp.keyBackup`/`fscp.session` when the input carries a decrypted backup.
 */
function fakeWasm(state: { calls: number; inputs: FscpShadowImportInputJson[] }): FscpShadowWasm {
  const kindsFrom = (input: FscpShadowImportInputJson): string[] => {
    const kinds: string[] = [];
    if (input.profile) kinds.push("fscp.profile");
    if (input.keyBackup) kinds.push("fscp.keyBackup", "fscp.session");
    return kinds;
  };
  return {
    planShadowImport(inputJson) {
      const input = JSON.parse(inputJson) as FscpShadowImportInputJson;
      const steps = kindsFrom(input).map((kind) => ({
        kind,
        revision: 1,
        migrationId: `migration-${kind}`,
      }));
      return JSON.stringify({ accountId: input.accountId, profileId: input.profileId, steps });
    },
    async applyShadowImport(inputJson) {
      state.calls += 1;
      const input = JSON.parse(inputJson) as FscpShadowImportInputJson;
      state.inputs.push(input);
      return JSON.stringify({ written: kindsFrom(input), alreadyImported: [] });
    },
  };
}

const NOW = () => new Date("2026-11-21T10:00:00.000Z");

test("the flag is on only for the exact value 1", () => {
  assert.equal(isFscpShadowImportEnabled("1"), true);
  assert.equal(isFscpShadowImportEnabled("true"), false);
  assert.equal(isFscpShadowImportEnabled("0"), false);
  assert.equal(isFscpShadowImportEnabled(""), false);
  assert.equal(isFscpShadowImportEnabled(undefined), false);
});

test("a disabled driver reads nothing and calls no writer", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };

  const outcome = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "0",
    storage,
    vault: null,
  });

  assert.equal(outcome.status, "disabled");
  assert.equal(outcome.reason, "flag-off");
  assert.equal(state.calls, 0);
  assert.equal(storage.getItem(fscpShadowMarkerKey(ACCOUNT)), null);
});

test("the sealed vault wins and nothing legacy is wiped", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem(
    "flora.fscp.profile.v1.alice@example.test",
    JSON.stringify({ ...PROFILE_RECORD, deviceUuidFromServer: "stale-ls-device" }),
  );
  const vault = await createMemoryVault();
  await vault.putSealed(
    "alice@example.test",
    await sealProfileRecord(await vault.ensureWrapKey(), "alice@example.test", PROFILE_RECORD),
  );
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };
  const wasm = fakeWasm(state);

  const outcome = await runFscpShadowImport({
    accountId: "Alice@Example.Test ",
    flag: "1",
    storage,
    vault,
    now: NOW,
    loadWasm: async () => wasm,
  });

  assert.equal(outcome.status, "done");
  assert.deepEqual(outcome.written, ["fscp.profile"]);
  assert.equal(outcome.migrationId, "migration-fscp.profile");
  assert.deepEqual(state.inputs[0]?.profile?.deviceUuidFromServer, "device-uuid");
  assert.equal(state.inputs[0]?.profileId, FSCP_SHADOW_PROFILE_ID);
  assert.equal(state.inputs[0]?.legacyOwner, null);

  assert.equal(
    storage.getItem("flora.fscp.profile.v1.alice@example.test"),
    JSON.stringify({ ...PROFILE_RECORD, deviceUuidFromServer: "stale-ls-device" }),
    "the plaintext LS copy stays as the rollback source"
  );
  const marker = readFscpShadowImportMarker(storage, ACCOUNT);
  assert.deepEqual(marker, {
    status: "done",
    migrationId: "migration-fscp.profile",
    kinds: ["fscp.profile"],
    date: "2026-11-21T10:00:00.000Z",
  });
});

test("the plaintext profile is used when the vault has none", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };

  const outcome = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "1",
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "done");
  assert.deepEqual(state.inputs[0]?.profile, PROFILE_RECORD);
  assert.equal(storage.getItem("flora.fscp.profile.v1.alice@example.test") !== null, true);
});

test("a malformed plaintext profile fails closed without calling the writer", async () => {
  const storage = new MemoryLocalStorage();
  const broken = '{"agreementPrivateB64":""}';
  storage.setItem("flora.fscp.profile.v1.alice@example.test", broken);
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };

  const outcome = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "1",
    storage,
    vault: null,
    now: NOW,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "malformed-profile");
  assert.equal(state.calls, 0);
  assert.equal(storage.getItem("flora.fscp.profile.v1.alice@example.test"), broken);
  assert.equal(readFscpShadowImportMarker(storage, ACCOUNT)?.status, "failed");
});

test("a foreign owner tag skips the import and leaves the source untouched", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.agreementPrivateB64", "ag-other");
  storage.setItem("flora.fscp.signingPrivateB64", "sg-other");
  storage.setItem("flora.fscp.ownerUserUuid", "Bob");
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };

  const outcome = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "1",
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "skipped");
  assert.equal(outcome.reason, "foreign-owner");
  assert.equal(state.calls, 0);
  assert.equal(storage.getItem("flora.fscp.agreementPrivateB64"), "ag-other");
  assert.equal(storage.getItem("flora.fscp.ownerUserUuid"), "Bob");
  assert.equal(storage.getItem(fscpShadowMarkerKey(ACCOUNT)), null);
});

test("a key-backup failure leaves profile-only import partial and writes no backup", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };

  const outcome = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "1",
    storage,
    vault: null,
    password: "correct horse battery staple",
    loadKeyBackup: async () => {
      throw new Error("argon2 mismatch");
    },
    now: NOW,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "partial");
  assert.equal(outcome.keyBackupSkipped, true);
  assert.deepEqual(outcome.written, ["fscp.profile"]);
  assert.equal(state.inputs[0]?.keyBackup, null);
  assert.equal(readFscpShadowImportMarker(storage, ACCOUNT)?.status, "partial");
});

test("a completed import is a no-op on the next run", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };
  const wasm = fakeWasm(state);

  const first = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "1",
    storage,
    vault: null,
    loadWasm: async () => wasm,
  });
  assert.equal(first.status, "done");
  assert.equal(state.calls, 1);

  const second = await runFscpShadowImport({
    accountId: ACCOUNT,
    flag: "1",
    storage,
    vault: null,
    loadWasm: async () => wasm,
  });
  assert.equal(second.status, "already-done");
  assert.deepEqual(second.alreadyImported, ["fscp.profile"]);
  assert.equal(state.calls, 1, "the writer is not called again");
});

test("two runs are serialized by the lock and the second one is a no-op", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state = { calls: 0, inputs: [] as FscpShadowImportInputJson[] };
  const wasm = fakeWasm(state);

  let tail: Promise<unknown> = Promise.resolve();
  const withLock = <T>(run: () => Promise<T>): Promise<T> => {
    const next = tail.then(run);
    tail = next.catch(() => undefined);
    return next;
  };

  const [a, b] = await Promise.all([
    runFscpShadowImport({
      accountId: ACCOUNT,
      flag: "1",
      storage,
      vault: null,
      withLock,
      loadWasm: async () => wasm,
    }),
    runFscpShadowImport({
      accountId: ACCOUNT,
      flag: "1",
      storage,
      vault: null,
      withLock,
      loadWasm: async () => wasm,
    }),
  ]);

  assert.equal(a.status, "done");
  assert.equal(b.status, "already-done");
  assert.equal(state.calls, 1);
});

test("the wasm input is the closed planner shape", () => {
  const keyBackup: FscpShadowKeyBackupSource = {
    payload: {
      version: 1,
      backupRevision: 1,
      backupKeyId: "backup-key",
      userUuid: ACCOUNT,
      primaryKeyEpochId: "epoch-1",
      epochSetRevision: 1,
      epochSetHashBase64Url: "hash",
      kdf: {
        name: "argon2id",
        memoryKiB: 65536,
        iterations: 3,
        parallelism: 1,
        saltBase64Url: "salt",
      },
      aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
      ciphertextBase64Url: "ciphertext",
    },
    plaintext: { primaryKeyEpochId: "epoch-1", keyEpochs: [] },
  };

  const input = buildFscpShadowImportInput({
    accountId: " Alice@Example.Test ",
    legacyOwner: "alice@example.test",
    profile: PROFILE_RECORD,
    profileSource: "flat",
    keyBackup,
    keyBackupSkipped: false,
  });

  assert.deepEqual(Object.keys(input).sort(), [
    "accountId",
    "keyBackup",
    "legacyOwner",
    "profile",
    "profileId",
  ]);
  assert.equal(input.accountId, "alice@example.test");
  assert.equal(input.profileId, FSCP_SHADOW_PROFILE_ID);
  assert.equal(JSON.stringify(input).includes("undefined"), false);
});

test("discarding the shadow import only removes the marker without IndexedDB", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem(fscpShadowMarkerKey(ACCOUNT), JSON.stringify({
    status: "done",
    migrationId: "migration-fscp.profile",
    kinds: ["fscp.profile"],
    date: "2026-11-21T10:00:00.000Z",
  }));
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));

  const result = await discardFscpShadowImport(ACCOUNT, storage);

  assert.deepEqual(result, { removed: 0 });
  assert.equal(storage.getItem(fscpShadowMarkerKey(ACCOUNT)), null);
  assert.notEqual(storage.getItem("flora.fscp.profile.v1.alice@example.test"), null);
});
