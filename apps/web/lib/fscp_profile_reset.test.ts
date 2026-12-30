import assert from "node:assert/strict";
import test from "node:test";
import type { FscpFacade } from "@flora/client-core/fscp/wasm";
import type { FscpWasmGlue } from "@flora/client-core/fscp/wasm";
import { FSCP_PROFILE_ID, setFscpFacadeHarnessForTests } from "./fscp/facade";
import {
  FSCP_LS_AGREEMENT,
  FSCP_LS_DEVICE,
  FSCP_LS_OWNER,
  FSCP_LS_SIGNING,
} from "./fscp/legacy_sources";
import { peekV2AccountPassword, setV2AccountPassword } from "./fscp/v2_account_password_store";
import {
  FSCP_V2_PROFILE_ID,
  getV2Facade,
  setFscpV2FacadeHarnessForTests,
} from "./fscp/v2_facade";
import {
  getV2HistoryBackupSession,
  setV2HistoryBackupSessionForTests,
} from "./fscp/v2_history_backup";
import {
  forgetV2SendSessions,
  sendV2Message,
  type FscpV2SendParams,
} from "./fscp/v2_send";
import { resetFscpLocalProfile } from "./fscp_profile_reset";

const OWNER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const SELF_DEVICE = "33333333-3333-4333-8333-333333333333";
const PEER_DEVICE = "44444444-4444-4444-8444-444444444444";

const SEND_PARAMS: FscpV2SendParams = {
  ownerUserUuid: OWNER,
  conversationUuid: "55555555-5555-4555-8555-555555555555",
  keyEpochId: "epoch-1",
  messageUuid: "66666666-6666-4666-8666-666666666666",
  messageKeyId: "key-1",
  createdAt: "2026-01-01T00:00:00.000Z",
  plaintext: { body: "hello" },
  recipients: [
    {
      userUuid: PEER,
      deviceUuid: PEER_DEVICE,
      deviceKeyId: "peer-key-a",
      bundle: { userUuid: PEER, deviceUuid: PEER_DEVICE, deviceKeyId: "peer-key-a" },
      oneTimePreKeyId: null,
    },
  ],
  senderDeviceKeyBundle: { userUuid: OWNER, deviceUuid: SELF_DEVICE, deviceKeyId: "self-key" },
  senderDevices: [{ userUuid: OWNER, deviceUuid: SELF_DEVICE, deviceKeyId: "self-key" }],
  receiverDevices: [{ userUuid: PEER, deviceUuid: PEER_DEVICE, deviceKeyId: "peer-key-a" }],
  senderOtherEpochDevices: [],
};

type V1ProfileClear = Readonly<{ ownerUserUuid: string; profileId: string }>;

type V2HarnessLog = {
  opened: Array<readonly [string, string]>;
  cleared: string[];
  clearAttempts: string[];
  establishes: number;
  sends: number;
  freed: number;
};

function freshV2Log(): V2HarnessLog {
  return { opened: [], cleared: [], clearAttempts: [], establishes: 0, sends: 0, freed: 0 };
}

/** Install a v1 facade whose `profileClear` records the call; every other method is unused. */
function installV1(
  clears: V1ProfileClear[],
  options: { clearError?: unknown } = {},
): void {
  const facade = {
    setTransport: () => undefined,
    profileClear: async (params: V1ProfileClear) => {
      clears.push(params);
      if (options.clearError !== undefined) throw options.clearError;
    },
  } as unknown as FscpFacade;
  setFscpFacadeHarnessForTests({
    loadFacade: async () => facade,
    readRecordJson: async () => null,
  });
}

/** Install a v2 glue whose handle opens, frees and whose namespace clear is recorded/failable. */
function installV2(log: V2HarnessLog, options: { clearError?: unknown } = {}): void {
  class FakeHandle {
    static async open(profileId: string, ownerUserUuid: string): Promise<FakeHandle> {
      log.opened.push([profileId, ownerUserUuid] as const);
      return new FakeHandle();
    }

    async establish_outbound(bundleJson: string): Promise<string> {
      log.establishes += 1;
      const bundle = JSON.parse(bundleJson) as { deviceKeyId?: unknown };
      const deviceKeyId = typeof bundle.deviceKeyId === "string" ? bundle.deviceKeyId : "";
      return JSON.stringify({
        sessionId: `session:${deviceKeyId}`,
        handshake: {
          recipientDeviceKeyId: deviceKeyId,
          recipientSignedPreKeyId: "signed-pre-key",
          recipientOneTimePreKeyId: null,
          ephemeralPublicKeyBase64Url: "ephemeral",
          mlKemCiphertextBase64Url: "kem",
        },
      });
    }

    async send_dm(): Promise<string> {
      log.sends += 1;
      return "fscp2:test-wire";
    }

    async persist(): Promise<void> {}

    free(): void {
      log.freed += 1;
    }
  }
  const glue = {
    FscpV2Handle: FakeHandle,
    fscp_v2_store_clear: async (profileId: string) => {
      log.clearAttempts.push(profileId);
      if (options.clearError !== undefined) throw options.clearError;
      log.cleared.push(profileId);
    },
  } as unknown as FscpWasmGlue;
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });
}

/** Map-backed `localStorage` so the legacy flat-key wipe is observable in node. */
function installLocalStorage(keys: readonly string[]): Map<string, string> {
  const store = new Map<string, string>();
  for (const key of keys) store.set(key, "stale");
  (globalThis as { localStorage?: unknown }).localStorage = {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => {
      store.set(key, value);
    },
    removeItem: (key: string) => {
      store.delete(key);
    },
    clear: () => store.clear(),
    key: (index: number) => [...store.keys()][index] ?? null,
    get length() {
      return store.size;
    },
  };
  return store;
}

function resetHarnesses(): void {
  setFscpV2FacadeHarnessForTests(null);
  setFscpFacadeHarnessForTests(null);
  delete (globalThis as { localStorage?: unknown }).localStorage;
}

test("resetFscpLocalProfile wipes the durable v2 store and drops cached v2 state", async () => {
  const v1Clears: V1ProfileClear[] = [];
  const v2Log = freshV2Log();
  installV1(v1Clears);
  installV2(v2Log);
  const storage = installLocalStorage([
    FSCP_LS_AGREEMENT,
    FSCP_LS_SIGNING,
    FSCP_LS_DEVICE,
    FSCP_LS_OWNER,
  ]);
  try {
    const first = await getV2Facade(OWNER);
    assert.equal(await getV2Facade(OWNER), first, "the handle is cached before the reset");
    assert.deepEqual(v2Log.opened, [[FSCP_V2_PROFILE_ID, OWNER]]);
    setV2AccountPassword(OWNER, "account password");
    const fakeSession = { tag: "before-reset" } as unknown as Parameters<
      typeof setV2HistoryBackupSessionForTests
    >[0];
    setV2HistoryBackupSessionForTests(fakeSession);

    await resetFscpLocalProfile(` ${OWNER.toUpperCase()} `);
    await new Promise((resolve) => setImmediate(resolve));

    assert.deepEqual(v1Clears, [{ ownerUserUuid: OWNER, profileId: FSCP_PROFILE_ID }]);
    assert.deepEqual(v2Log.cleared, [FSCP_V2_PROFILE_ID]);
    assert.ok(v2Log.freed >= 1, "the cached v2 handle is freed");
    assert.equal(peekV2AccountPassword(OWNER), null, "the password handoff is dropped");
    assert.notEqual(
      getV2HistoryBackupSession(),
      fakeSession,
      "the history backup session cache is dropped",
    );
    for (const key of [FSCP_LS_AGREEMENT, FSCP_LS_SIGNING, FSCP_LS_DEVICE, FSCP_LS_OWNER]) {
      assert.equal(storage.has(key), false, `legacy flat key ${key} is removed`);
    }

    // The cache is dropped: a later open creates a fresh handle instead of reusing the old one.
    await getV2Facade(OWNER);
    assert.equal(v2Log.opened.length, 2);
  } finally {
    setV2HistoryBackupSessionForTests(null);
    resetHarnesses();
  }
});

test("a failing durable v2 clear still wipes the legacy profile and rethrows", async () => {
  const v1Clears: V1ProfileClear[] = [];
  const v2Log = freshV2Log();
  installV1(v1Clears);
  installV2(v2Log, { clearError: new Error("indexeddb unavailable") });
  const storage = installLocalStorage([FSCP_LS_AGREEMENT, FSCP_LS_OWNER]);
  try {
    await assert.rejects(resetFscpLocalProfile(OWNER), (error: unknown) => {
      assert.ok(error instanceof Error);
      assert.equal(error.message, "indexeddb unavailable");
      return true;
    });

    assert.deepEqual(v1Clears, [{ ownerUserUuid: OWNER, profileId: FSCP_PROFILE_ID }]);
    assert.equal(storage.has(FSCP_LS_AGREEMENT), false, "legacy flat key still removed");
    assert.equal(storage.has(FSCP_LS_OWNER), false, "legacy flat key still removed");
    assert.deepEqual(v2Log.cleared, [], "the failed clear recorded nothing");
  } finally {
    resetHarnesses();
  }
});

test("resetFscpLocalProfile ignores a blank owner without touching any store", async () => {
  const v1Clears: V1ProfileClear[] = [];
  const v2Log = freshV2Log();
  installV1(v1Clears);
  installV2(v2Log);
  try {
    await resetFscpLocalProfile("   ");
    assert.deepEqual(v1Clears, []);
    assert.deepEqual(v2Log.opened, []);
    assert.deepEqual(v2Log.cleared, []);
  } finally {
    resetHarnesses();
  }
});

test("a failing v1 profile clear still wipes the durable v2 store and rethrows", async () => {
  const v1Clears: V1ProfileClear[] = [];
  const v2Log = freshV2Log();
  installV1(v1Clears, { clearError: new Error("v1 profile clear failed") });
  installV2(v2Log);
  const storage = installLocalStorage([FSCP_LS_AGREEMENT, FSCP_LS_OWNER]);
  try {
    await assert.rejects(resetFscpLocalProfile(OWNER), (error: unknown) => {
      assert.ok(error instanceof Error);
      assert.equal(error.message, "v1 profile clear failed");
      return true;
    });

    assert.deepEqual(v1Clears, [{ ownerUserUuid: OWNER, profileId: FSCP_PROFILE_ID }]);
    assert.deepEqual(v2Log.clearAttempts, [FSCP_V2_PROFILE_ID]);
    assert.deepEqual(v2Log.cleared, [FSCP_V2_PROFILE_ID]);
    assert.equal(storage.has(FSCP_LS_AGREEMENT), false, "legacy flat key still removed");
    assert.equal(storage.has(FSCP_LS_OWNER), false, "legacy flat key still removed");
  } finally {
    resetHarnesses();
  }
});

test("when both facade clears fail the first v1 error is rethrown", async () => {
  const v1Clears: V1ProfileClear[] = [];
  const v2Log = freshV2Log();
  installV1(v1Clears, { clearError: new Error("v1 clear failed first") });
  installV2(v2Log, { clearError: new Error("v2 clear failed second") });
  try {
    await assert.rejects(resetFscpLocalProfile(OWNER), (error: unknown) => {
      assert.ok(error instanceof Error);
      assert.equal(error.message, "v1 clear failed first");
      return true;
    });

    assert.deepEqual(v2Log.clearAttempts, [FSCP_V2_PROFILE_ID]);
    assert.deepEqual(v2Log.cleared, []);
  } finally {
    resetHarnesses();
  }
});

test("resetFscpLocalProfile drops cached v2 send sessions", async () => {
  const v1Clears: V1ProfileClear[] = [];
  const v2Log = freshV2Log();
  installV1(v1Clears);
  installV2(v2Log);
  try {
    await sendV2Message(SEND_PARAMS);
    assert.equal(v2Log.establishes, 1);
    await sendV2Message(SEND_PARAMS);
    assert.equal(v2Log.establishes, 1, "the second send reuses the cached directed session");
    assert.equal(v2Log.sends, 2);

    await resetFscpLocalProfile(OWNER);
    await sendV2Message(SEND_PARAMS);

    assert.equal(v2Log.establishes, 2, "the reset dropped the cached send session");
    assert.deepEqual(v2Log.cleared, [FSCP_V2_PROFILE_ID]);
    assert.equal(v2Log.opened.length, 2, "the next send reopened the cleared facade");
  } finally {
    forgetV2SendSessions();
    resetHarnesses();
  }
});
