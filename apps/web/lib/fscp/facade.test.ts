import assert from "node:assert/strict";
import test from "node:test";
import { FscpFacadeError } from "@flora/client-core/fscp/wasm";
import type {
  BuildFscpDmWireParams,
  BuildFscpGroupWireParams,
  BuildFscpOrganizerWireParams,
  FscpDmEnvelopeWire,
  FscpFacade,
  FscpGroupOpenedMessage,
  FscpOpenedPlaintext,
  FscpOrganizerOpenedState,
  FscpOrganizerState,
  FscpProfilePersistParams,
  FscpProfileRef,
  FscpProfileSummary,
  FscpSessionState,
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
  buildDmWire,
  buildGroupWire,
  buildOrganizerWire,
  clearFacadeProfile,
  clearFacadeProfiles,
  ensureFacadeProfile,
  forgetFacadeProfiles,
  generateRecoveryPhrase,
  getFscpFacade,
  materialFingerprint,
  openGroupWire,
  openOrganizerWire,
  openPreviewEnvelope,
  openThreadEnvelope,
  safetyNumber,
  setFscpFacadeHarnessForTests,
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
    },
  };

  const unpinnedResult: FscpUnpinnedDm = { plaintext: OPENED_TEXT, envelope: ENVELOPE };

  const facade = {
    setTransport: (handler: FscpTransportHandler) => {
      transports.push(handler);
    },
    profileLoad: async (ref: FscpProfileRef) => {
      loads.push(ref);
      if (firstLoadError !== undefined && loads.length === 1) throw firstLoadError;
      return answers.length > 1 ? (answers.shift() ?? null) : (answers[0] ?? null);
    },
    profilePersist: async (params: FscpProfilePersistParams) => {
      persists.push(params);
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

test("re-persists a profile the facade store already holds once per page load", async () => {
  const fake = createFakeFacade([SUMMARY, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const profile = await ensureFacadeProfile(OWNER);
    assert.equal(profile.migrated, false);
    assert.equal(profile.summary, SUMMARY);
    // The vault record is the transition source of truth: the first call syncs it into the sealed
    // store so a restore that happened before this page load cannot leave stale keys behind.
    assert.equal(fake.persists.length, 1);

    const again = await ensureFacadeProfile(OWNER);
    assert.equal(again.recordJson, RECORD_JSON);
    assert.equal(fake.persists.length, 1);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("drops the cached profile and session state when the material changes", async () => {
  const fake = createFakeFacade([null, SUMMARY, SUMMARY, SUMMARY]);
  let record = RECORD_JSON;
  setFscpFacadeHarnessForTests({
    loadFacade: async () => fake.facade,
    readRecordJson: async () => record,
  });
  try {
    await ensureFacadeProfile(OWNER);
    assert.equal(fake.persists.length, 1);

    // A password restore replaces the vault record; the provider calls `forgetFacadeProfiles`.
    record = `${RECORD_JSON.slice(0, -1)},"deviceUuidFromServer":"restored"}`;
    forgetFacadeProfiles();

    const profile = await ensureFacadeProfile(OWNER);
    assert.equal(profile.recordJson, record);
    assert.equal(fake.persists.length, 2);
    assert.equal(fake.persists[1].recordJson, record);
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
  const fake = createFakeFacade([SUMMARY]);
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
  const fake = createFakeFacade([SUMMARY]);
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
  const fake = createFakeFacade([SUMMARY]);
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
  const fake = createFakeFacade([SUMMARY]);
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
  const fake = createFakeFacade([SUMMARY]);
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
