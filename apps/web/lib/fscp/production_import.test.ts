import assert from "node:assert/strict";
import test from "node:test";
import {
  FSCP_PRODUCTION_PROFILE_ID,
  dryRunFscpProductionImport,
} from "./production_import.js";
import {
  FSCP_SHADOW_PROFILE_ID,
  buildFscpShadowImportInput,
  type FscpShadowImportInputJson,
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

const ACCOUNT = "alice@example.test";
const PROFILE_RECORD = {
  agreementPrivateB64: "agreement-b64",
  signingPrivateB64: "signing-b64",
  deviceUuidFromServer: "device-uuid",
};

function kindsFrom(input: FscpShadowImportInputJson): string[] {
  const kinds: string[] = [];
  if (input.profile) kinds.push("fscp.profile");
  if (input.keyBackup) kinds.push("fscp.keyBackup", "fscp.session");
  return kinds;
}

type FakeState = { calls: number; inputs: FscpShadowImportInputJson[] };

/** Planner + rehearsal over the driver payload; the writer throws so a write would be visible. */
function fakeWasm(
  state: FakeState,
  overrides: Partial<FscpShadowWasm> = {},
): FscpShadowWasm {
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
    async applyShadowImport() {
      throw new Error("the production rehearsal must not write an envelope");
    },
    async dryRunProductionImport(inputJson) {
      state.calls += 1;
      const input = JSON.parse(inputJson) as FscpShadowImportInputJson;
      state.inputs.push(input);
      return JSON.stringify({
        accountId: input.accountId,
        profileId: input.profileId,
        wouldWrite: kindsFrom(input),
        alreadyPresent: [],
      });
    },
    ...overrides,
  };
}

test("the rehearsal reads the production namespace and reports every pending kind", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: " Alice@Example.Test ",
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "dry-run");
  assert.equal(outcome.error, null);
  assert.deepEqual(outcome.wouldWrite, ["fscp.profile"]);
  assert.deepEqual(outcome.alreadyPresent, []);
  assert.deepEqual(outcome.kinds, ["fscp.profile"]);
  assert.equal(state.calls, 1);
  assert.equal(state.inputs[0]?.profileId, FSCP_PRODUCTION_PROFILE_ID);
  assert.equal(state.inputs[0]?.accountId, ACCOUNT);
  assert.equal(
    storage.getItem("flora.fscp.profile.v1.alice@example.test"),
    JSON.stringify(PROFILE_RECORD),
    "the legacy profile stays as the rollback source",
  );
  assert.equal(
    storage.getItem(`flora.fscp.legacyImport.v1.${ACCOUNT}`),
    null,
    "the rehearsal writes no import marker",
  );
});

test("an already imported production kind is reported, not planned again", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () =>
      fakeWasm(state, {
        async dryRunProductionImport(inputJson) {
          state.calls += 1;
          const input = JSON.parse(inputJson) as FscpShadowImportInputJson;
          return JSON.stringify({
            accountId: input.accountId,
            profileId: input.profileId,
            wouldWrite: [],
            alreadyPresent: kindsFrom(input),
          });
        },
      }),
  });

  assert.equal(outcome.status, "dry-run");
  assert.deepEqual(outcome.wouldWrite, []);
  assert.deepEqual(outcome.alreadyPresent, ["fscp.profile"]);
});

test("a foreign owner tag skips the rehearsal without calling the artifact", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.agreementPrivateB64", "ag-other");
  storage.setItem("flora.fscp.signingPrivateB64", "sg-other");
  storage.setItem("flora.fscp.ownerUserUuid", "Bob");
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "skipped");
  assert.equal(outcome.reason, "foreign-owner");
  assert.equal(state.calls, 0);
  assert.equal(storage.getItem("flora.fscp.agreementPrivateB64"), "ag-other");
});

test("a malformed legacy profile fails closed without calling the artifact", async () => {
  const storage = new MemoryLocalStorage();
  const broken = '{"agreementPrivateB64":""}';
  storage.setItem("flora.fscp.profile.v1.alice@example.test", broken);
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "malformed-profile");
  assert.equal(state.calls, 0);
  assert.equal(storage.getItem("flora.fscp.profile.v1.alice@example.test"), broken);
});

test("an empty source set is a skip, not a write", async () => {
  const storage = new MemoryLocalStorage();
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "skipped");
  assert.equal(outcome.reason, "no-sources");
  assert.equal(state.calls, 0);
});

test("an empty account id never reaches the artifact", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: "   ",
    storage,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "skipped");
  assert.equal(outcome.reason, "invalid-account");
  assert.equal(state.calls, 0);
});

test("a stale artifact without the dry-run export is reported, not skipped", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () => {
      const wasm = fakeWasm({ calls: 0, inputs: [] });
      return {
        planShadowImport: wasm.planShadowImport,
        applyShadowImport: wasm.applyShadowImport,
      };
    },
  });

  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "wasm-unavailable");
});

test("a planner rejection fails the rehearsal before the read", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () =>
      fakeWasm(state, {
        planShadowImport() {
          throw new Error("planner rejected the account");
        },
      }),
  });

  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "planner-failed");
  assert.equal(state.calls, 0);
});

test("a rehearsal that answers for another namespace is rejected", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () =>
      fakeWasm(state, {
        async dryRunProductionImport() {
          return JSON.stringify({
            accountId: ACCOUNT,
            profileId: FSCP_SHADOW_PROFILE_ID,
            wouldWrite: ["fscp.profile"],
            alreadyPresent: [],
          });
        },
      }),
  });

  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "dry-run-failed");
});

test("a rehearsal whose kinds drift from the plan is rejected", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    loadWasm: async () =>
      fakeWasm(state, {
        async dryRunProductionImport(inputJson) {
          const input = JSON.parse(inputJson) as FscpShadowImportInputJson;
          return JSON.stringify({
            accountId: input.accountId,
            profileId: input.profileId,
            wouldWrite: ["fscp.session"],
            alreadyPresent: [],
          });
        },
      }),
  });

  assert.equal(outcome.status, "failed");
  assert.equal(outcome.error, "dry-run-failed");
  assert.deepEqual(outcome.kinds, ["fscp.profile"]);
});

test("a key-backup failure still rehearses the profile without a backup", async () => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    storage,
    vault: null,
    password: "correct horse battery staple",
    loadKeyBackup: async () => {
      throw new Error("argon2 mismatch");
    },
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "dry-run");
  assert.deepEqual(outcome.wouldWrite, ["fscp.profile"]);
  assert.equal(state.inputs[0]?.keyBackup, null);
});

test("the browser localStorage is the default source when none is passed", async (t) => {
  const storage = new MemoryLocalStorage();
  storage.setItem("flora.fscp.profile.v1.alice@example.test", JSON.stringify(PROFILE_RECORD));
  const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  Object.defineProperty(globalThis, "localStorage", { value: storage, configurable: true });
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, "localStorage", previous);
    else delete (globalThis as { localStorage?: unknown }).localStorage;
  });
  const state: FakeState = { calls: 0, inputs: [] };

  const outcome = await dryRunFscpProductionImport({
    accountId: ACCOUNT,
    vault: null,
    loadWasm: async () => fakeWasm(state),
  });

  assert.equal(outcome.status, "dry-run");
  assert.deepEqual(outcome.wouldWrite, ["fscp.profile"]);
  assert.equal(state.inputs[0]?.profileId, FSCP_PRODUCTION_PROFILE_ID);
});

test("the import input keeps the shadow namespace unless a profile is passed", () => {
  const sources = {
    accountId: ACCOUNT,
    legacyOwner: null,
    profile: PROFILE_RECORD,
    profileSource: "flat" as const,
    keyBackup: null,
    keyBackupSkipped: false,
  };

  assert.equal(buildFscpShadowImportInput(sources).profileId, FSCP_SHADOW_PROFILE_ID);
  assert.equal(
    buildFscpShadowImportInput(sources, FSCP_PRODUCTION_PROFILE_ID).profileId,
    FSCP_PRODUCTION_PROFILE_ID,
  );
});
