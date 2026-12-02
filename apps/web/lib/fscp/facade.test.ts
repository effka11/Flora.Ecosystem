import assert from "node:assert/strict";
import test from "node:test";
import { FscpFacadeError, FSCP_FACADE_ERROR_CODES } from "@flora/client-core/fscp/wasm";
import type {
  BuildFscpDmWireParams,
  BuildFscpGroupWireParams,
  BuildFscpOrganizerWireParams,
  CreateFscpRecoveryBackupParams,
  FscpBootstrapProjection,
  FscpDmEnvelopeWire,
  FscpEnsureKeyBackupParams,
  FscpFacade,
  FscpGroupOpenedMessage,
  FscpOpenedPlaintext,
  FscpOrganizerOpenedState,
  FscpOrganizerState,
  FscpProfilePersistParams,
  FscpProfileRef,
  FscpProfileSummary,
  FscpRecoveryBackupPayload,
  FscpResolveMaterialParams,
  FscpSessionState,
  FscpSyncOnLoginParams,
  FscpTransportHandler,
  FscpUnpinnedDm,
  OpenDmEnvelopeParams,
  OpenFscpDmUnpinnedParams,
  OpenFscpGroupWireParams,
  OpenFscpOrganizerWireParams,
  SafetyNumberParams,
} from "@flora/client-core/fscp/wasm";
import { FSCP_BOOTSTRAP_DEVICE_UUID, FSCP_BOOTSTRAP_KEY_EPOCH_ID } from "./constants";
import {
  FSCP_PROFILE_ID,
  FscpFacadeProfileError,
  buildDmWire,
  buildGroupWire,
  buildOrganizerWire,
  clearFacadeProfile,
  clearFacadeProfiles,
  createRecoveryBackupFromProfile,
  ensureFacadeProfile,
  ensureKeyBackup,
  forgetFacadeProfiles,
  generateRecoveryPhrase,
  getFscpFacade,
  materialFingerprint,
  openGroupWire,
  openOrganizerWire,
  openPreviewEnvelope,
  openThreadEnvelope,
  resolveMaterial,
  safetyNumber,
  setFscpFacadeHarnessForTests,
  syncOnLogin,
} from "./facade.js";
import type { FscpLocalMaterial } from "./keys.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const CONVERSATION = "33333333-3333-4333-8333-333333333333";
const RECORD_JSON = JSON.stringify({
  agreementPrivateB64: "agreement",
  signingPrivateB64: "signing",
  deviceUuidFromServer: null,
});

const SUMMARY: FscpProfileSummary = {
  ownerUserUuid: OWNER,
  deviceKeyId: null,
  keyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
  agreementPublicKeyBase64Url: "agreement-public",
  deviceAgreementPublicKeyBase64Url: "device-agreement-public",
  signingPublicKeyBase64Url: "self-identity-public",
  deviceSigningPublicKeyBase64Url: "device-signing-public",
  hasDeviceHalves: false,
};

const OPENED_TEXT: FscpOpenedPlaintext = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "hello" }],
  clientCreatedAt: "2026-11-29T12:00:00.000Z",
};

const ENVELOPE: FscpDmEnvelopeWire = {
  version: 1,
  messageUuid: "44444444-4444-4444-8444-444444444444",
  conversationUuid: CONVERSATION,
  keyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
  senderUserUuid: PEER,
  senderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
  messageKeyId: "55555555-5555-4555-8555-555555555555",
  createdAt: "2026-11-29T12:00:00.000Z",
  ciphertextBase64Url: "ciphertext",
  aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
  recipients: [],
};

const GROUP_OPENED: FscpGroupOpenedMessage = {
  plaintext: OPENED_TEXT,
  conversationUuid: CONVERSATION,
  messageUuid: "66666666-6666-4666-8666-666666666666",
  senderUserUuid: PEER,
  createdAt: "2026-11-29T12:00:00.000Z",
};

const ORGANIZER_STATE: FscpOrganizerState = {
  type: "chat-organizer",
  version: 1,
  entities: [],
  archivedByPeer: {},
  mutedByPeer: {},
  archivedByConversation: {},
  mutedByConversation: {},
  clientUpdatedAt: "2026-11-29T12:00:00.000Z",
};

const ORGANIZER_OPENED: FscpOrganizerOpenedState = {
  state: ORGANIZER_STATE,
  revision: 2,
  updatedAt: "2026-11-29T12:00:00.000Z",
};

const PROJECTION: FscpBootstrapProjection = {
  status: "ready",
  hasLocalMaterial: true,
  deviceKeyId: "device-key-id",
  keyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
  agreementPublicKeyBase64Url: "agreement-public",
  signingPublicKeyBase64Url: "self-identity-public",
  backupRevision: 3,
  read: { e2eState: true, backup: true },
};

const SYNC_RESULT = { bootstrap: PROJECTION, backupUploaded: true } as const;

const RECOVERY_PAYLOAD: FscpRecoveryBackupPayload = {
  version: 1,
  recoveryRevision: 1,
  recoveryKeyId: "77777777-7777-4777-8777-777777777777",
  userUuid: OWNER,
  primaryKeyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
  epochSetRevision: 1,
  epochSetHashBase64Url: "epoch-set-hash",
  wordlist: { id: "en-v1", wordsCount: 12 },
  kdf: {
    name: "argon2id",
    memoryKiB: 65536,
    iterations: 3,
    parallelism: 1,
    saltBase64Url: "salt",
  },
  aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
  ciphertextBase64Url: "ciphertext",
};

type FakeFacade = Readonly<{
  facade: FscpFacade;
  transports: FscpTransportHandler[];
  loads: FscpProfileRef[];
  persists: FscpProfilePersistParams[];
  clearedProfiles: FscpProfileRef[];
  clears: Array<Readonly<{ profileId: string }>>;
  builds: BuildFscpDmWireParams[];
  groupBuilds: BuildFscpGroupWireParams[];
  groupOpens: OpenFscpGroupWireParams[];
  organizerBuilds: BuildFscpOrganizerWireParams[];
  organizerOpens: OpenFscpOrganizerWireParams[];
  imported: string[];
  pinned: OpenDmEnvelopeParams[];
  unpinned: OpenFscpDmUnpinnedParams[];
  numbers: SafetyNumberParams[];
  resolveCalls: FscpResolveMaterialParams[];
  syncCalls: FscpSyncOnLoginParams[];
  ensureCalls: FscpEnsureKeyBackupParams[];
  recoveryCalls: CreateFscpRecoveryBackupParams[];
  /** Ordered lifecycle events, so tests can assert migration/forget ordering. */
  events: string[];
  recoveryGenerations: () => number;
  freed: () => number;
  /** Answers of `profileLoad`, consumed in order; the last one repeats. */
  loadResults: Array<FscpProfileSummary | null>;
}>;

function createFakeFacade(
  loadResults: Array<FscpProfileSummary | null>,
  firstLoadError?: unknown,
  clearError?: unknown,
): FakeFacade {
  const transports: FscpTransportHandler[] = [];
  const loads: FscpProfileRef[] = [];
  const persists: FscpProfilePersistParams[] = [];
  const clearedProfiles: FscpProfileRef[] = [];
  const clears: Array<Readonly<{ profileId: string }>> = [];
  const builds: BuildFscpDmWireParams[] = [];
  const groupBuilds: BuildFscpGroupWireParams[] = [];
  const groupOpens: OpenFscpGroupWireParams[] = [];
  const organizerBuilds: BuildFscpOrganizerWireParams[] = [];
  const organizerOpens: OpenFscpOrganizerWireParams[] = [];
  const imported: string[] = [];
  const pinned: OpenDmEnvelopeParams[] = [];
  const unpinned: OpenFscpDmUnpinnedParams[] = [];
  const numbers: SafetyNumberParams[] = [];
  const resolveCalls: FscpResolveMaterialParams[] = [];
  const syncCalls: FscpSyncOnLoginParams[] = [];
  const ensureCalls: FscpEnsureKeyBackupParams[] = [];
  const recoveryCalls: CreateFscpRecoveryBackupParams[] = [];
  const events: string[] = [];
  let recoveryGenerations = 0;
  let freed = 0;
  const answers = [...loadResults];

  const state: FscpSessionState = {
    openDmEnvelope: () => {
      throw new Error("the pinned read goes through FscpFacade.openDmEnvelope");
    },
    buildDmEnvelope: () => {
      throw new Error("the build goes through FscpFacade.buildDmWire");
    },
    persistSessionState: async () => 0,
    openDmEnvelopeGated: () => {
      throw new Error("the gated read is not wired in this wave");
    },
    free: () => {
      freed += 1;
      events.push("free");
    },
  };

  const unpinnedResult: FscpUnpinnedDm = { plaintext: OPENED_TEXT, envelope: ENVELOPE };

  const facade = {
    setTransport: (handler: FscpTransportHandler) => {
      transports.push(handler);
    },
    profileLoad: async (ref: FscpProfileRef) => {
      loads.push(ref);
      events.push("load");
      if (firstLoadError !== undefined && loads.length === 1) throw firstLoadError;
      return answers.length > 1 ? (answers.shift() ?? null) : (answers[0] ?? null);
    },
    profilePersist: async (params: FscpProfilePersistParams) => {
      persists.push(params);
      events.push("persist");
      return { revision: 1 };
    },
    profileClear: async (ref: FscpProfileRef) => {
      if (clearError !== undefined) throw clearError;
      clearedProfiles.push(ref);
    },
    profileClearAll: async (params: Readonly<{ profileId: string }>) => {
      clears.push(params);
    },
    importSessionState: (recordJson: string) => {
      imported.push(recordJson);
      events.push("import");
      return state;
    },
    buildDmWire: async (params: BuildFscpDmWireParams) => {
      builds.push(params);
      return "fscp1:built";
    },
    buildGroupWire: async (params: BuildFscpGroupWireParams) => {
      groupBuilds.push(params);
      return "fscpg1:built";
    },
    openGroupWire: async (params: OpenFscpGroupWireParams) => {
      groupOpens.push(params);
      return GROUP_OPENED;
    },
    buildOrganizerWire: async (params: BuildFscpOrganizerWireParams) => {
      organizerBuilds.push(params);
      return "fscporg1:built";
    },
    openOrganizerWire: async (params: OpenFscpOrganizerWireParams) => {
      organizerOpens.push(params);
      return ORGANIZER_OPENED;
    },
    openDmEnvelope: (params: OpenDmEnvelopeParams) => {
      pinned.push(params);
      return OPENED_TEXT;
    },
    openDmEnvelopeUnpinned: async (params: OpenFscpDmUnpinnedParams) => {
      unpinned.push(params);
      return unpinnedResult;
    },
    safetyNumber: (params: SafetyNumberParams) => {
      numbers.push(params);
      return "ab".repeat(32);
    },
    recoveryPhraseGenerate: () => {
      recoveryGenerations += 1;
      return "abandon ability";
    },
    resolveMaterial: async (params: FscpResolveMaterialParams) => {
      resolveCalls.push(params);
      events.push("resolve");
      return PROJECTION;
    },
    syncOnLogin: async (params: FscpSyncOnLoginParams) => {
      syncCalls.push(params);
      events.push("sync");
      return SYNC_RESULT;
    },
    ensureKeyBackup: async (params: FscpEnsureKeyBackupParams) => {
      ensureCalls.push(params);
      events.push("ensure");
      return { uploaded: true };
    },
    createRecoveryBackup: async (params: CreateFscpRecoveryBackupParams) => {
      recoveryCalls.push(params);
      events.push("recovery");
      return RECOVERY_PAYLOAD;
    },
  };

  return {
    facade: facade as unknown as FscpFacade,
    transports,
    loads,
    persists,
    clearedProfiles,
    clears,
    builds,
    groupBuilds,
    groupOpens,
    organizerBuilds,
    organizerOpens,
    imported,
    pinned,
    unpinned,
    numbers,
    resolveCalls,
    syncCalls,
    ensureCalls,
    recoveryCalls,
    events,
    recoveryGenerations: () => recoveryGenerations,
    freed: () => freed,
    loadResults: answers,
  };
}

function installHarness(fake: FakeFacade, recordJson: string | null): void {
  setFscpFacadeHarnessForTests({
    loadFacade: async () => fake.facade,
    readRecordJson: async () => recordJson,
  });
}

test("getFscpFacade installs the transport once", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const first = await getFscpFacade();
    const second = await getFscpFacade();
    assert.equal(first, fake.facade);
    assert.equal(second, fake.facade);
    assert.equal(fake.transports.length, 1);
    assert.equal(typeof fake.transports[0], "function");
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("migrates the TS record only when the facade store is empty", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const profile = await ensureFacadeProfile(` ${OWNER.toUpperCase()} `);
    assert.equal(profile.migrated, true);
    assert.equal(profile.ownerUserUuid, OWNER);
    assert.equal(profile.recordJson, RECORD_JSON);
    assert.equal(fake.persists.length, 1);
    assert.deepEqual(fake.persists[0], {
      ownerUserUuid: OWNER,
      profileId: FSCP_PROFILE_ID,
      recordJson: RECORD_JSON,
    });

    // A second call is answered by the profile cache: no extra persist, no extra load.
    const loadsBefore = fake.loads.length;
    const again = await ensureFacadeProfile(OWNER);
    assert.equal(again.recordJson, RECORD_JSON);
    assert.equal(fake.persists.length, 1);
    assert.equal(fake.loads.length, loadsBefore);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("keeps a profile the facade store already holds instead of re-persisting the vault record", async () => {
  const fake = createFakeFacade([SUMMARY, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const profile = await ensureFacadeProfile(OWNER);
    assert.equal(profile.migrated, false);
    assert.equal(profile.summary, SUMMARY);
    // The sealed store wins: a record the wasm resolve/sync restored there must not be replaced
    // by the legacy vault record, and the vault record is never handed to `importSessionState`.
    assert.equal(profile.recordJson, null);
    assert.equal(fake.persists.length, 0);

    const again = await ensureFacadeProfile(OWNER);
    assert.equal(again.recordJson, null);
    assert.equal(fake.persists.length, 0);
    assert.equal(fake.imported.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a store-only profile opens a thread through the unpinned entry with a sender pin", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, null);
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:restored",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    assert.equal(plaintext.type, "blocks");
    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "hello" }]);
    assert.equal(fake.imported.length, 0);
    assert.equal(fake.pinned.length, 0);
    assert.equal(fake.unpinned.length, 1);
    assert.equal(fake.unpinned[0]?.ownerUserUuid, OWNER);
    assert.equal(fake.unpinned[0]?.profileId, FSCP_PROFILE_ID);
    assert.equal(fake.unpinned[0]?.wire, "fscp1:restored");
    assert.equal(fake.unpinned[0]?.viewerUserUuid, OWNER);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a store-only thread read rejects a mismatching sender before surfacing plaintext", async () => {
  const expectedUser = OWNER;
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, null);
  try {
    await assert.rejects(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp1:restored",
          expectedSenderUserUuid: expectedUser,
          expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
        }),
      (error: unknown) =>
        error instanceof FscpFacadeError &&
        error.code === FSCP_FACADE_ERROR_CODES.senderMismatch,
    );
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a store-only thread read rejects a mismatching sender device", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, null);
  try {
    await assert.rejects(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp1:restored",
          expectedSenderUserUuid: PEER,
          expectedSenderDeviceUuid: "99999999-9999-4999-8999-999999999999",
        }),
      (error: unknown) =>
        error instanceof FscpFacadeError &&
        error.code === FSCP_FACADE_ERROR_CODES.senderMismatch,
    );
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a changed vault record is ignored once the sealed profile exists", async () => {
  const fake = createFakeFacade([null, SUMMARY, SUMMARY, SUMMARY]);
  let record = RECORD_JSON;
  setFscpFacadeHarnessForTests({
    loadFacade: async () => fake.facade,
    readRecordJson: async () => record,
  });
  try {
    await ensureFacadeProfile(OWNER);
    assert.equal(fake.persists.length, 1);

    forgetFacadeProfiles();
    record = `${RECORD_JSON.slice(0, -1)},"deviceUuidFromServer":"restored"}`;

    const profile = await ensureFacadeProfile(OWNER);
    // The legacy vault record is not handed out once the sealed store holds a profile: a store
    // read never imports it, so a stale post-restore record cannot shadow the stored keys.
    assert.equal(profile.recordJson, null);
    assert.equal(fake.persists.length, 1);
    assert.equal(fake.imported.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("clears the namespace of another account before migrating", async () => {
  const foreign = new FscpFacadeError("foreign sealed profile", 17);
  const fake = createFakeFacade([SUMMARY], foreign);
  installHarness(fake, RECORD_JSON);
  try {
    const profile = await ensureFacadeProfile(OWNER);
    assert.equal(profile.recordJson, RECORD_JSON);
    // The previous account's document cannot authenticate for this owner: it is dropped once and
    // the vault record is migrated into the same origin namespace.
    assert.deepEqual(fake.clears, [{ profileId: FSCP_PROFILE_ID }]);
    assert.equal(fake.persists.length, 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("forgetting the profiles frees the imported session state", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:thread",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });
    assert.equal(fake.imported.length, 1);
    forgetFacadeProfiles();
    assert.equal(fake.freed(), 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("clearing one profile drops its sealed document and cached state", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:thread",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });
    await clearFacadeProfile(`  ${OWNER.toUpperCase()}  `);
    assert.deepEqual(fake.clearedProfiles, [
      { ownerUserUuid: OWNER, profileId: FSCP_PROFILE_ID },
    ]);
    assert.equal(fake.freed(), 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("clearing one profile leaves a foreign sealed document alone", async () => {
  const foreign = new FscpFacadeError("foreign sealed profile", 17);
  const fake = createFakeFacade([SUMMARY], undefined, foreign);
  installHarness(fake, RECORD_JSON);
  try {
    await assert.doesNotReject(() => clearFacadeProfile(OWNER));
    assert.equal(fake.clearedProfiles.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("clearing every profile drops the origin namespace", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    await clearFacadeProfiles();
    assert.deepEqual(fake.clears, [{ profileId: FSCP_PROFILE_ID }]);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

function material(byte: number, deviceUuid: string | null): FscpLocalMaterial {
  return {
    agreementPrivateKey: new Uint8Array(32).fill(byte),
    signingPrivateKey: new Uint8Array(32).fill(byte + 1),
    deviceUuidFromServer: deviceUuid,
  };
}

test("the material fingerprint changes only with the key material", () => {
  const first = materialFingerprint(material(1, null));
  assert.equal(first, materialFingerprint(material(1, null)));
  assert.notEqual(first, materialFingerprint(material(2, null)));
  assert.notEqual(first, materialFingerprint(material(1, "device")));
  assert.equal(materialFingerprint(null), null);
});

test("rejects explicitly when both stores are empty", async () => {
  const fake = createFakeFacade([null]);
  installHarness(fake, null);
  try {
    await assert.rejects(
      () => ensureFacadeProfile(OWNER),
      /Профиль FSCP не найден/,
    );
    assert.equal(fake.persists.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a failed profile load is not cached and the next call retries", async () => {
  const fake = createFakeFacade([null, null, SUMMARY]);
  let reads = 0;
  setFscpFacadeHarnessForTests({
    loadFacade: async () => fake.facade,
    readRecordJson: async () => {
      reads += 1;
      return reads === 1 ? null : RECORD_JSON;
    },
  });
  try {
    await assert.rejects(
      () => ensureFacadeProfile(OWNER),
      /Профиль FSCP не найден/,
    );
    const profile = await ensureFacadeProfile(OWNER);
    assert.equal(profile.recordJson, RECORD_JSON);
    assert.equal(fake.persists.length, 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("buildDmWire forwards text and media payloads with the frozen profile ref", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const ids = {
      ownerUserUuid: OWNER,
      receiverUserUuid: PEER,
      receiverAgreementPublicKeyBase64Url: "peer-public",
      messageUuid: "44444444-4444-4444-8444-444444444444",
      messageKeyId: "55555555-5555-4555-8555-555555555555",
      createdAt: "2026-11-29T12:00:00.000Z",
    };

    assert.equal(await buildDmWire({ ...ids, messageBody: "hello" }), "fscp1:built");
    assert.equal(fake.builds[0]?.messageBody, "hello");
    assert.equal(fake.builds[0]?.messagePayload, undefined);

    const mediaPayload = {
      type: "blocks",
      version: 1,
      blocks: [{ kind: "voice", assetUuid: "asset" }],
      clientCreatedAt: ids.createdAt,
    };
    await buildDmWire({ ...ids, messagePayload: mediaPayload });
    assert.deepEqual(fake.builds[1]?.messagePayload, mediaPayload);
    assert.equal(fake.builds[1]?.messageBody, undefined);

    for (const build of fake.builds) {
      assert.equal(build.ownerUserUuid, OWNER);
      assert.equal(build.profileId, FSCP_PROFILE_ID);
      assert.equal(build.senderUserUuid, OWNER);
      assert.equal(build.receiverUserUuid, PEER);
      assert.equal(build.receiverAgreementPublicKeyBase64Url, "peer-public");
    }
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope uses the pinned handle with the stored record", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:inbound",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    assert.equal(plaintext.type, "blocks");
    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "hello" }]);
    assert.deepEqual(fake.imported, [RECORD_JSON]);
    assert.equal(fake.pinned.length, 1);
    assert.equal(fake.pinned[0]?.wire, "fscp1:inbound");
    assert.equal(fake.pinned[0]?.viewerUserUuid, OWNER);
    assert.equal(fake.pinned[0]?.expectedSenderUserUuid, PEER);
    assert.equal(fake.pinned[0]?.expectedSenderDeviceUuid, FSCP_BOOTSTRAP_DEVICE_UUID);
    assert.equal(fake.unpinned.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("a batch of thread reads imports the session state once", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    await Promise.all([
      openThreadEnvelope({
        ownerUserUuid: OWNER,
        wire: "fscp1:first",
        expectedSenderUserUuid: PEER,
        expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
      }),
      openThreadEnvelope({
        ownerUserUuid: OWNER,
        wire: "fscp1:second",
        expectedSenderUserUuid: PEER,
        expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
      }),
    ]);

    // One import per batch, not one per message: concurrent callers share the in-flight promise.
    assert.deepEqual(fake.imported, [RECORD_JSON]);
    assert.equal(fake.pinned.length, 2);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope uses the unpinned entry and never the pinned handle", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const plaintext = await openPreviewEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:preview",
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "hello" }]);
    assert.equal(fake.unpinned.length, 1);
    assert.equal(fake.unpinned[0]?.wire, "fscp1:preview");
    assert.equal(fake.unpinned[0]?.viewerUserUuid, OWNER);
    assert.equal(fake.unpinned[0]?.profileId, FSCP_PROFILE_ID);
    assert.equal(fake.pinned.length, 0);
    assert.equal(fake.imported.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("safetyNumber uses the facade profile identity key and the v1 epoch", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const hex = await safetyNumber({
      ownerUserUuid: OWNER,
      conversationUuid: CONVERSATION,
      peerIdentityPublicKeyBase64Url: "peer-identity",
    });

    assert.equal(hex, "ab".repeat(32));
    assert.equal(fake.numbers.length, 1);
    assert.equal(fake.numbers[0]?.keyEpochId, FSCP_BOOTSTRAP_KEY_EPOCH_ID);
    assert.equal(fake.numbers[0]?.conversationUuid, CONVERSATION);
    assert.equal(fake.numbers[0]?.identityPublicKeyA, SUMMARY.signingPublicKeyBase64Url);
    assert.equal(fake.numbers[0]?.identityPublicKeyB, "peer-identity");
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("buildGroupWire binds the sender to the owner and forwards recipients", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const recipients = [{ userUuid: PEER, agreementPublicKeyBase64Url: "peer-agreement-_" }];
    const ids = {
      ownerUserUuid: ` ${OWNER.toUpperCase()} `,
      conversationUuid: CONVERSATION,
      recipients,
      messageUuid: "44444444-4444-4444-8444-444444444444",
      messageKeyId: "55555555-5555-4555-8555-555555555555",
      createdAt: "2026-11-29T12:00:00.000Z",
    };

    assert.equal(await buildGroupWire({ ...ids, messageBody: "group hello" }), "fscpg1:built");
    const textBuild = fake.groupBuilds[0];
    assert.equal(textBuild?.ownerUserUuid, OWNER);
    assert.equal(textBuild?.profileId, FSCP_PROFILE_ID);
    assert.equal(textBuild?.senderUserUuid, OWNER);
    assert.equal(textBuild?.conversationUuid, CONVERSATION);
    assert.deepEqual(textBuild?.recipients, recipients);
    assert.equal(textBuild?.messageBody, "group hello");
    assert.equal(textBuild?.messagePayload, undefined);

    const mediaPayload = {
      type: "blocks",
      version: 1,
      blocks: [{ kind: "voice", assetUuid: "asset" }],
      clientCreatedAt: ids.createdAt,
    };
    await buildGroupWire({ ...ids, messagePayload: mediaPayload });
    assert.deepEqual(fake.groupBuilds[1]?.messagePayload, mediaPayload);
    assert.equal(fake.groupBuilds[1]?.messageBody, undefined);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("openGroupWire opens the row for the viewer and normalizes the plaintext", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const plaintext = await openGroupWire({
      ownerUserUuid: OWNER,
      wire: "fscpg1:row",
      viewerUserUuid: PEER,
    });

    assert.deepEqual(plaintext, OPENED_TEXT);
    assert.equal(fake.groupOpens.length, 1);
    assert.equal(fake.groupOpens[0]?.ownerUserUuid, OWNER);
    assert.equal(fake.groupOpens[0]?.profileId, FSCP_PROFILE_ID);
    assert.equal(fake.groupOpens[0]?.wire, "fscpg1:row");
    assert.equal(fake.groupOpens[0]?.viewerUserUuid, PEER);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("buildOrganizerWire forwards the caller revision and the injected clock", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const wire = await buildOrganizerWire({
      ownerUserUuid: OWNER,
      revision: 3,
      state: ORGANIZER_STATE,
      updatedAt: "2026-11-30T00:00:00.000Z",
      nowMs: 1_700_000_000_000,
    });

    assert.equal(wire, "fscporg1:built");
    assert.deepEqual(fake.organizerBuilds, [
      {
        ownerUserUuid: OWNER,
        profileId: FSCP_PROFILE_ID,
        revision: 3,
        state: ORGANIZER_STATE,
        updatedAt: "2026-11-30T00:00:00.000Z",
        nowMs: 1_700_000_000_000,
      },
    ]);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("openOrganizerWire returns the opened state and its revision", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const opened = await openOrganizerWire({
      ownerUserUuid: OWNER,
      wire: "fscporg1:blob",
      createdAtMs: 1_700_000_000_000,
      clientUpdatedAt: "2026-11-30T00:00:00.000Z",
    });

    assert.equal(opened.revision, 2);
    assert.deepEqual(opened.state, ORGANIZER_STATE);
    assert.equal(fake.organizerOpens.length, 1);
    assert.equal(fake.organizerOpens[0]?.ownerUserUuid, OWNER);
    assert.equal(fake.organizerOpens[0]?.profileId, FSCP_PROFILE_ID);
    assert.equal(fake.organizerOpens[0]?.wire, "fscporg1:blob");
    assert.equal(fake.organizerOpens[0]?.createdAtMs, 1_700_000_000_000);
    assert.equal(fake.organizerOpens[0]?.clientUpdatedAt, "2026-11-30T00:00:00.000Z");
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("generateRecoveryPhrase uses the wasm facade", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    assert.equal(await generateRecoveryPhrase(), "abandon ability");
    assert.equal(fake.recoveryGenerations(), 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("resolveMaterial migrates before the wasm entry and drops handles after it", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    // The first read imports the session state, so the post-resolve forget has a handle to free.
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:wire",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    const projection = await resolveMaterial({ ownerUserUuid: OWNER });
    assert.equal(projection.status, "ready");
    assert.deepEqual(fake.resolveCalls, [
      { ownerUserUuid: OWNER, profileId: FSCP_PROFILE_ID },
    ]);
    assert.ok(fake.events.indexOf("persist") < fake.events.indexOf("resolve"));
    assert.ok(fake.events.indexOf("resolve") < fake.events.indexOf("free"));
    assert.ok(fake.freed() >= 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("resolveMaterial tolerates a device without any profile", async () => {
  const fake = createFakeFacade([null]);
  installHarness(fake, null);
  try {
    const projection = await resolveMaterial({
      ownerUserUuid: OWNER,
      accountPassword: "pw",
    });
    assert.equal(projection.status, "ready");
    assert.deepEqual(fake.resolveCalls, [
      { ownerUserUuid: OWNER, profileId: FSCP_PROFILE_ID, accountPassword: "pw" },
    ]);
    assert.equal(fake.persists.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("syncOnLogin forwards the proven password and forgets the restored profile", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:wire",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    const result = await syncOnLogin(OWNER, "pw", { authoritativeOverwrite: true });
    assert.equal(result.backupUploaded, true);
    assert.deepEqual(fake.syncCalls, [
      {
        ownerUserUuid: OWNER,
        profileId: FSCP_PROFILE_ID,
        accountPassword: "pw",
        authoritativeOverwrite: true,
      },
    ]);
    assert.ok(fake.events.indexOf("sync") < fake.events.indexOf("free"));
    assert.ok(fake.freed() >= 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("syncOnLogin omits an absent password", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    await syncOnLogin(OWNER);
    assert.equal(fake.syncCalls.length, 1);
    assert.equal("accountPassword" in (fake.syncCalls[0] ?? {}), false);
    assert.equal("authoritativeOverwrite" in (fake.syncCalls[0] ?? {}), false);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("ensureKeyBackup forwards the explicit overwrite and keeps the profile cache warm", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const result = await ensureKeyBackup(OWNER, "pw", { authoritativeOverwrite: true });
    assert.equal(result.uploaded, true);
    assert.deepEqual(fake.ensureCalls, [
      {
        ownerUserUuid: OWNER,
        profileId: FSCP_PROFILE_ID,
        accountPassword: "pw",
        authoritativeOverwrite: true,
      },
    ]);
    assert.equal(fake.freed(), 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("createRecoveryBackupFromProfile seals the stored profile inside Rust", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const payload = await createRecoveryBackupFromProfile({
      ownerUserUuid: OWNER,
      recoveryPhrase: "one two three",
      recoveryRevision: 2,
      epochSetRevision: 1,
      recoveryKeyId: "77777777-7777-4777-8777-777777777777",
    });
    assert.deepEqual(payload, RECOVERY_PAYLOAD);
    assert.deepEqual(fake.recoveryCalls, [
      {
        ownerUserUuid: OWNER,
        profileId: FSCP_PROFILE_ID,
        recoveryPhrase: "one two three",
        recoveryRevision: 2,
        epochSetRevision: 1,
        recoveryKeyId: "77777777-7777-4777-8777-777777777777",
      },
    ]);
    // No wordlist override travels from JS: Rust applies the frozen defaults.
    assert.equal("wordlistId" in (fake.recoveryCalls[0] ?? {}), false);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});
