import assert from "node:assert/strict";
import test from "node:test";
import { FscpFacadeError, FSCP_FACADE_ERROR_CODES } from "@flora/client-core/fscp/wasm";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2ReceiveRequest,
} from "@flora/client-core/fscp/v2";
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
  SafetyNumberV2Identity,
  SafetyNumberV2Params,
} from "@flora/client-core/fscp/wasm";
import type { FscpWasmGlue, FscpWasmV2Handle } from "@flora/client-core/fscp/wasm";
import type { V2HistoryBackupSession } from "@flora/client-core/fscp";
import { FSCP_BOOTSTRAP_DEVICE_UUID, FSCP_BOOTSTRAP_KEY_EPOCH_ID } from "./constants";
import {
  FSCP_PROFILE_ID,
  FscpFacadeProfileError,
  buildDmWire,
  buildGroupWire,
  buildOrganizerWire,
  clearFacadeProfile,
  clearFacadeProfiles,
  ensureFacadeProfile,
  ensureKeyBackup,
  forgetFacadeProfiles,
  getFscpFacade,
  openGroupWire,
  openOrganizerWire,
  openPreviewEnvelope,
  openThreadEnvelope,
  resolveMaterial,
  safetyNumber,
  safetyNumberV2,
  setFscpFacadeHarnessForTests,
  syncOnLogin,
} from "./facade.js";
import { FSCP_V2_PROFILE_ID, setFscpV2FacadeHarnessForTests } from "./v2_facade.js";
import { setV2SenderFactsForTests } from "./v2_sender_facts.js";
import { setV2HistoryBackupSessionForTests } from "./v2_history_backup.js";
import {
  v2OwnIdentityFromDeviceBundle,
  v2PeerIdentityFromWire,
} from "./v2_safety_number_identity.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const PEER_DEVICE = "66666666-6666-4666-8666-666666666666";

/** Registry answer the v2 tests default to: the peer device is active in its current epoch. */
const ACTIVE_REGISTRY = {
  primaryKeyEpochId: "00000000-0000-4000-8000-0000000000e1",
  devices: [{ deviceUuid: PEER_DEVICE, deviceKeyId: "peer-device-key" }],
};

function installDefaultSenderFactsRegistry(): void {
  setV2SenderFactsForTests(async () => ACTIVE_REGISTRY);
}

installDefaultSenderFactsRegistry();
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

/** Compact v2 plaintext JSON as the durable store returns it (`plaintextJson`). */
const V2_OPENED_JSON = JSON.stringify({
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "v2 hello" }],
  clientCreatedAt: "2026-12-05T10:00:00.000Z",
});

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
  numbersV2: SafetyNumberV2Params[];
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
  const numbersV2: SafetyNumberV2Params[] = [];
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
    safetyNumberV2: (params: SafetyNumberV2Params) => {
      numbersV2.push(params);
      return "cd".repeat(64);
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
    numbersV2,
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

function installHistoryCapture(
  captured: Array<{ owner: string; wire: string; plaintext: unknown }>,
): void {
  const session: V2HistoryBackupSession = {
    rememberContext: () => undefined,
    rememberKey: async () => undefined,
    sync: async () => undefined,
    capture: (owner, wire, plaintext) => {
      captured.push({ owner, wire, plaintext });
    },
    lookup: () => null,
    lookupOrSync: async () => null,
    flush: async () => undefined,
  };
  setV2HistoryBackupSessionForTests(session);
}

/** Calls the fake v2 store records, asserted per test. */
type FakeV2 = Readonly<{
  /** Raw receive request JSON, in order (plain, checked and preview entries share the log). */
  receives: string[];
  /** `(profileId, ownerUserUuid)` of every durable open. */
  opened: Array<readonly [profileId: string, ownerUserUuid: string]>;
  /** `(kind, key)` of every locally persisted own-plaintext lookup. */
  ownLookups: Array<readonly [kind: "uuid" | "wire", key: string]>;
  /** Number of `persist()` calls the store recorded. */
  persists: () => number;
  freed: () => number;
}>;

type FakeV2Options = Readonly<{
  /** Answer of `receive_dm`; absent fails the test if a v2 wire reaches the store. */
  receive?: (requestJson: string) => string;
  /** Answer of `receive_dm_checked`; falls back to {@link receive} for the existing dispatch tests. */
  checkedReceive?: (requestJson: string) => string;
  /** Answer of `receive_dm_preview`; falls back to {@link receive} for the existing preview tests. */
  previewReceive?: (requestJson: string) => string;
  /** Answer of the own-plaintext lookup; absent fails the test if one is attempted. */
  own?: (kind: "uuid" | "wire", key: string) => string | null | undefined;
}>;

/**
 * Install a fake FCS-2 wasm glue and return its call log.
 *
 * An `fscp2:` wire is dispatched through `receiveV2`, which opens this handle; no wasm is involved.
 * Every v1 glue entry throws, so a misrouted v1 call cannot pass silently.
 */
function installV2Harness(options: FakeV2Options = {}): FakeV2 {
  const receives: string[] = [];
  const opened: Array<readonly [string, string]> = [];
  const ownLookups: Array<readonly ["uuid" | "wire", string]> = [];
  let persists = 0;
  let freed = 0;

  class FakeV2Handle implements FscpWasmV2Handle {
    constructor(_ownerUserUuid: string) {}

    static async open(profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      opened.push([profileId, ownerUserUuid] as const);
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return true;
    }

    async persist(): Promise<void> {
      persists += 1;
    }

    ensure_material(): string {
      return "{}";
    }

    device_bundle(): string {
      throw new Error("device_bundle must not be called by the v1 branch");
    }

    pending_device_bundle(): string {
      throw new Error("pending_device_bundle must not be called by the v1 branch");
    }

    active_device_bundle(): string {
      throw new Error("active_device_bundle must not be called by the v1 branch");
    }

    apply_d2d_envelope(): string {
      throw new Error("apply_d2d_envelope must not be called by the v1 branch");
    }

    async establish_outbound(): Promise<string> {
      return "{}";
    }

    async establish_inbound(): Promise<string> {
      return "{}";
    }

    async send_dm(): Promise<string> {
      return "{}";
    }

    async receive_dm(requestJson: string): Promise<string> {
      receives.push(requestJson);
      if (!options.receive) throw new Error("receive_dm must not be called by the v1 branch");
      return options.receive(requestJson);
    }

    async receive_dm_checked(requestJson: string): Promise<string> {
      receives.push(requestJson);
      const answer = options.checkedReceive ?? options.receive;
      if (!answer) throw new Error("receive_dm_checked must not be called by this test");
      return answer(requestJson);
    }

    async receive_dm_preview(requestJson: string): Promise<string> {
      receives.push(requestJson);
      const answer = options.previewReceive ?? options.receive;
      if (!answer) throw new Error("receive_dm_preview must not be called by this test");
      return answer(requestJson);
    }

    async retry_pending_send(): Promise<string> {
      throw new Error("retry_pending_send must not be called by the v1 branch");
    }

    async bootstrap_epoch(_requestJson: string): Promise<string> {
      throw new Error("bootstrap_epoch must not be called by the v1 branch");
    }

    async bootstrap_discard(): Promise<void> {
      throw new Error("bootstrap_discard must not be called by the v1 branch");
    }

    async restore_key_backup(_requestJson: string): Promise<string> {
      throw new Error("restore_key_backup must not be called by the v1 branch");
    }

    async rotate_key_backup_passphrase(_requestJson: string): Promise<string> {
      throw new Error("rotate_key_backup_passphrase must not be called by the v1 branch");
    }

    async own_plaintext(messageUuid: string): Promise<string | null> {
      ownLookups.push(["uuid", messageUuid] as const);
      if (!options.own) throw new Error("own_plaintext must not be called by this test");
      return options.own("uuid", messageUuid) ?? null;
    }

    async own_plaintext_for_wire(wire: string): Promise<string | null> {
      ownLookups.push(["wire", wire] as const);
      if (!options.own) throw new Error("own_plaintext_for_wire must not be called by this test");
      return options.own("wire", wire) ?? null;
    }

    approve_device(): string {
      throw new Error("approve_device must not be called by the v1 branch");
    }

    sign_device_proof(): string {
      throw new Error("sign_device_proof must not be called by the v1 branch");
    }

    async prepare_d2d_target(): Promise<string> {
      throw new Error("prepare_d2d_target must not be called by the v1 branch");
    }

    async send_d2d_recovery(): Promise<string> {
      throw new Error("send_d2d_recovery must not be called by the v1 branch");
    }

    free(): void {
      freed += 1;
    }
  }

  function unused(): never {
    throw new Error("a v1 glue entry was called from a v2 test");
  }

  const glue: FscpWasmGlue = {
    default: unused,
    fscp_abi_version: unused,
    fscp_import_session_state: unused,
    fscp_open_dm_envelope: unused,
    fscp_safety_number: unused,
    fscp_safety_number_v2: unused,
    fscp_replay_gate_new: unused,
    fscp_profile_load: unused,
    fscp_profile_persist: unused,
    fscp_profile_clear: unused,
    fscp_profile_clear_all: unused,
    fscp_v2_store_clear: unused,
    fscp_create_key_backup: unused,
    fscp_restore_key_backup: unused,
    fscp_bootstrap_key_backup_plaintext: unused,
    fscp_create_recovery_backup: unused,
    fscp_restore_recovery_backup: unused,
    fscp_recovery_phrase_generate: unused,
    fscp_recovery_phrase_normalize: unused,
    fscp_recovery_phrase_validate: unused,
    fscp_build_dm_envelope: unused,
    fscp_open_dm_envelope_unpinned: unused,
    fscp_build_group_envelope: unused,
    fscp_open_group_envelope: unused,
    fscp_is_group_wire: unused,
    fscp_build_organizer_envelope: unused,
    fscp_open_organizer_envelope: unused,
    fscp_is_organizer_wire: unused,
    fscp_plaintext_preview: unused,
    fscp_dm_conversation_uuid: unused,
    fscp_is_dm_wire: unused,
    fscp_transport_set: unused,
    fscp_resolve_material: unused,
    fscp_sync_on_login: unused,
    fscp_ensure_key_backup: unused,
    fscp_check_epoch: unused,
    fscp_review_franking_disclosure: unused,
    FscpSessionState: {},
    FscpReplayGate: {},
    FscpV2Handle: FakeV2Handle,
  };
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });
  return { receives, opened, ownLookups, persists: () => persists, freed: () => freed };
}

/**
 * A checked receive answer of the closed six-key shape with no identity verdict.
 *
 * The plain `receive_dm` parser ignores the extra keys, so both entries share this answer.
 */
function receiveOutcome(outcome: "opened" | "stored" | "dropped", plaintextJson: string | null): string {
  return JSON.stringify({
    outcome,
    plaintextJson,
    identity: null,
    keyChangeWarning: false,
    resetVerifiedState: false,
    resetSafetyNumber: false,
  });
}

/** Assert a rejection is the focused `FscpFacadeError` with the given code. */
async function assertFacadeError(
  run: () => Promise<unknown>,
  code: number,
): Promise<FscpFacadeError> {
  let caught: unknown;
  try {
    await run();
  } catch (error) {
    caught = error;
  }
  if (!(caught instanceof FscpFacadeError)) assert.fail("expected FscpFacadeError");
  assert.equal(caught.code, code);
  return caught;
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
  const captured: Array<{ owner: string; wire: string; plaintext: unknown }> = [];
  installHistoryCapture(captured);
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
    assert.equal(captured.length, 0);
  } finally {
    setV2HistoryBackupSessionForTests(null);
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

test("a transient sealed-store failure does not clear the namespace", async () => {
  const unavailable = new FscpFacadeError(
    "sealed state unavailable",
    FSCP_FACADE_ERROR_CODES.sealedStateUnavailable,
  );
  const fake = createFakeFacade([SUMMARY], unavailable);
  installHarness(fake, RECORD_JSON);
  try {
    await assert.rejects(() => ensureFacadeProfile(OWNER), (error: unknown) => {
      assert.ok(error instanceof FscpFacadeError);
      assert.equal(error.code, FSCP_FACADE_ERROR_CODES.sealedStateUnavailable);
      return true;
    });
    assert.deepEqual(fake.clears, []);
    assert.equal(fake.persists.length, 0);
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

test("openThreadEnvelope captures an opened legacy plaintext into the v2 history backup", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  const captured: Array<{ owner: string; wire: string; plaintext: unknown }> = [];
  installHistoryCapture(captured);
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:inbound",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    assert.deepEqual(captured, [{ owner: OWNER, wire: "fscp1:inbound", plaintext }]);
  } finally {
    setV2HistoryBackupSessionForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("a store-only profile captures the legacy plaintext it opens into the v2 history backup", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, null);
  const captured: Array<{ owner: string; wire: string; plaintext: unknown }> = [];
  installHistoryCapture(captured);
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:restored",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    assert.deepEqual(captured, [{ owner: OWNER, wire: "fscp1:restored", plaintext }]);
  } finally {
    setV2HistoryBackupSessionForTests(null);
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

test("openThreadEnvelope dispatches an fscp2 wire to the v2 store with default context", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  try {
    const before = Math.floor(Date.now() / 1000);
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: ` ${OWNER.toUpperCase()} `,
      wire: "fscp2:AAAA",
      expectedSenderUserUuid: PEER.toUpperCase(),
      expectedSenderDeviceUuid: PEER_DEVICE.toUpperCase(),
    });
    const after = Math.floor(Date.now() / 1000);

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    // The v1 profile and its handles stay untouched.
    assert.equal(v1.loads.length, 0);
    assert.equal(v1.pinned.length, 0);
    assert.equal(v1.unpinned.length, 0);
    // The owner reaches the v2 store normalized; the pins cross normalized in the request.
    assert.deepEqual(v2.opened, [[FSCP_V2_PROFILE_ID, OWNER]]);
    const request = JSON.parse(v2.receives[0] as string) as FscpV2ReceiveRequest;
    assert.deepEqual(Object.keys(request).sort(), [
      "receivedAtUnixSeconds",
      "senderBundleRevisionRetained",
      "senderDeviceStatus",
      "senderDeviceUuid",
      "senderEpochCurrent",
      "senderUserUuid",
      "wire",
    ]);
    assert.equal(request.wire, "fscp2:AAAA");
    assert.equal(request.senderUserUuid, PEER);
    assert.equal(request.senderDeviceUuid, PEER_DEVICE);
    assert.equal(request.senderDeviceStatus, "active");
    assert.equal(request.senderEpochCurrent, true);
    assert.equal(request.senderBundleRevisionRetained, true);
    assert.ok(request.receivedAtUnixSeconds >= before);
    assert.ok(request.receivedAtUnixSeconds <= after);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope forwards the v2 receive context verbatim", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("stored", V2_OPENED_JSON) });
  try {
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:CCCC",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: PEER_DEVICE,
      v2: {
        senderDeviceStatus: "pending",
        senderEpochCurrent: false,
        senderBundleRevisionRetained: true,
        receivedAtUnixSeconds: 1_700_000_000,
      },
    });

    assert.deepEqual(JSON.parse(v2.receives[0] as string), {
      wire: "fscp2:CCCC",
      senderUserUuid: PEER,
      senderDeviceUuid: PEER_DEVICE,
      senderDeviceStatus: "pending",
      senderEpochCurrent: false,
      senderBundleRevisionRetained: true,
      receivedAtUnixSeconds: 1_700_000_000,
    });
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope resolves the v2 credential gate from the sender registry", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  setV2SenderFactsForTests(async () => ({
    primaryKeyEpochId: "00000000-0000-4000-8000-0000000000e1",
    devices: [],
  }));
  try {
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:REGISTRY",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: PEER_DEVICE,
    });

    const request = JSON.parse(v2.receives[0] as string) as FscpV2ReceiveRequest;
    assert.equal(request.senderDeviceStatus, "unknown");
    assert.equal(request.senderEpochCurrent, false);
  } finally {
    installDefaultSenderFactsRegistry();
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope fails open to active/current facts when the registry is unavailable", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  setV2SenderFactsForTests(async () => {
    throw new Error("registry down");
  });
  try {
    await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:REGISTRYDOWN",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: PEER_DEVICE,
    });

    const request = JSON.parse(v2.receives[0] as string) as FscpV2ReceiveRequest;
    assert.equal(request.senderDeviceStatus, "active");
    assert.equal(request.senderEpochCurrent, true);
  } finally {
    installDefaultSenderFactsRegistry();
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope rejects a v2 wire naming another sender before any store or local lookup", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    receive: () => receiveOutcome("opened", V2_OPENED_JSON),
    own: () => undefined,
  });
  const wire = v2WireOf({ senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE });
  try {
    await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire,
          expectedSenderUserUuid: PEER,
          expectedSenderDeviceUuid: SELF_DEVICE,
        }),
      FSCP_FACADE_ERROR_CODES.senderMismatch,
    );
    await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire,
          expectedSenderUserUuid: OWNER,
          expectedSenderDeviceUuid: PEER_DEVICE,
        }),
      FSCP_FACADE_ERROR_CODES.senderMismatch,
    );

    assert.equal(v2.receives.length, 0);
    assert.equal(v2.ownLookups.length, 0);
    assert.equal(v1.loads.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope maps a v2 kernel sender mismatch to senderMismatch without history fallback", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    checkedReceive: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.senderMismatch;
    },
  });
  const wire = v2WireOf({ senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE });
  try {
    const error = await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire,
          expectedSenderUserUuid: PEER,
          expectedSenderDeviceUuid: PEER_DEVICE,
        }),
      FSCP_FACADE_ERROR_CODES.senderMismatch,
    );

    assert.equal(error.message, "FSCP sender does not match the pinned sender");
    assert.equal(v2.receives.length, 1);
    assert.equal(v2.persists(), 0);
    assert.equal(v1.loads.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope rejects a v2 preview wire whose sender differs from the named pair", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  const wire = v2WireOf({ senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE });
  try {
    await assertFacadeError(
      () =>
        openPreviewEnvelope({
          ownerUserUuid: OWNER,
          wire,
          v2: { senderUserUuid: PEER, senderDeviceUuid: SELF_DEVICE },
        }),
      FSCP_FACADE_ERROR_CODES.senderMismatch,
    );
    await assertFacadeError(
      () =>
        openPreviewEnvelope({
          ownerUserUuid: OWNER,
          wire,
          v2: { senderUserUuid: OWNER, senderDeviceUuid: PEER_DEVICE },
        }),
      FSCP_FACADE_ERROR_CODES.senderMismatch,
    );

    assert.equal(v2.receives.length, 0);
    assert.equal(v1.loads.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope maps a dropped v2 outcome to bodyDecryptFailed", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  installV2Harness({ receive: () => receiveOutcome("dropped", null) });
  try {
    await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp2:DDDD",
          expectedSenderUserUuid: PEER,
          expectedSenderDeviceUuid: PEER_DEVICE,
        }),
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope maps a null v2 plaintext to bodyDecryptFailed", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  installV2Harness({ receive: () => receiveOutcome("opened", null) });
  try {
    await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp2:DDDD",
          expectedSenderUserUuid: PEER,
          expectedSenderDeviceUuid: PEER_DEVICE,
        }),
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope maps a malformed v2 plaintext to malformedPlaintext", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  try {
    installHarness(v1, RECORD_JSON);
    for (const plaintextJson of ["not-json", JSON.stringify({ foo: 1 })]) {
      installV2Harness({ receive: () => receiveOutcome("opened", plaintextJson) });
      await assertFacadeError(
        () =>
          openThreadEnvelope({
            ownerUserUuid: OWNER,
            wire: "fscp2:EEEE",
            expectedSenderUserUuid: PEER,
            expectedSenderDeviceUuid: PEER_DEVICE,
          }),
        FSCP_FACADE_ERROR_CODES.malformedPlaintext,
      );
    }
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope opens a checked v2 wire with a bound sender", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    checkedReceive: () =>
      JSON.stringify({
        outcome: "opened",
        plaintextJson: V2_OPENED_JSON,
        identity: "bound",
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      }),
  });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:BOUND",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: PEER_DEVICE,
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    assert.equal(v2.receives.length, 1);
    // The rendered thread read is the durable accept: it persists the replay/identity state.
    assert.equal(v2.persists(), 1);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openThreadEnvelope maps a v2 sender identity rebind to bodyDecryptFailed", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    checkedReceive: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind;
    },
  });
  try {
    const error = await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp2:REBIND",
          expectedSenderUserUuid: PEER,
          expectedSenderDeviceUuid: PEER_DEVICE,
        }),
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );

    assert.equal(error.message, "FSCP v2 sender identity changed");
    assert.equal(v2.receives.length, 1);
    assert.equal(v2.persists(), 0);
    assert.equal(v1.loads.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("an fscp1 wire never reaches the v2 store", async () => {
  const fake = createFakeFacade([null, SUMMARY]);
  installHarness(fake, RECORD_JSON);
  const v2 = installV2Harness();
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp1:thread",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "hello" }]);
    assert.equal(fake.pinned.length, 1);
    assert.equal(v2.opened.length, 0);
    assert.equal(v2.receives.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope needs the sender context of an fscp2 wire", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  try {
    await assertFacadeError(
      () => openPreviewEnvelope({ ownerUserUuid: OWNER, wire: "fscp2:FFFF" }),
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );
    await assertFacadeError(
      () =>
        openPreviewEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp2:FFFF",
          v2: { senderUserUuid: "", senderDeviceUuid: PEER_DEVICE },
        }),
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );
    assert.equal(v1.loads.length, 0);
    assert.equal(v2.receives.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope opens an fscp2 preview with the named sender", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  try {
    const plaintext = await openPreviewEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:GGGG",
      v2: {
        senderUserUuid: PEER,
        senderDeviceUuid: PEER_DEVICE,
        receivedAtUnixSeconds: 1_700_000_001,
      },
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    assert.deepEqual(JSON.parse(v2.receives[0] as string), {
      wire: "fscp2:GGGG",
      senderUserUuid: PEER,
      senderDeviceUuid: PEER_DEVICE,
      senderDeviceStatus: "active",
      senderEpochCurrent: true,
      senderBundleRevisionRetained: true,
      receivedAtUnixSeconds: 1_700_000_001,
    });
    assert.equal(v1.unpinned.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope routes an fscp2 wire through the preview entry and never persists", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    checkedReceive: () => {
      throw new Error("an fscp2 preview must use the preview receive");
    },
    previewReceive: () => receiveOutcome("opened", V2_OPENED_JSON),
  });
  try {
    const plaintext = await openPreviewEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:PREVIEW",
      v2: { senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE },
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    assert.equal(v2.receives.length, 1);
    // The preview decrypt is read-only: it never persists replay, session or identity state.
    assert.equal(v2.persists(), 0);
    assert.equal(v1.unpinned.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope maps a v2 sender identity rebind to bodyDecryptFailed", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  installV2Harness({
    previewReceive: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind;
    },
  });
  try {
    await assertFacadeError(
      () =>
        openPreviewEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp2:REBINDPREVIEW",
          v2: { senderUserUuid: PEER, senderDeviceUuid: PEER_DEVICE },
        }),
      FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    );
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

const OWN_MESSAGE_UUID = "abababab-abab-4bab-8bab-abababababab";
const SELF_DEVICE = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";

const MEDIA_ENCRYPTION = {
  version: 2,
  algorithm: "xchacha20-poly1305-stream",
  keyBase64Url: "stream-key",
  headerBase64Url: "stream-header",
  chunkSize: 65536,
  size: 8,
} as const;

/** Stored plaintext of an own send with every display field the sender rendered with. */
const OWN_DISPLAY_PLAINTEXT = {
  type: "blocks",
  version: 2,
  frankingKeyBase64Url: null,
  blocks: [
    { kind: "text", body: "own hello" },
    {
      kind: "image",
      assetUuid: "img-asset",
      contentType: "image/x-flora-frc-i",
      encryption: MEDIA_ENCRYPTION,
    },
    {
      kind: "voice",
      assetUuid: "voice-asset",
      contentType: "audio/ogg; codecs=opus",
      durationMs: 4200,
      waveform: [0.5, 1],
      encryption: MEDIA_ENCRYPTION,
    },
    {
      kind: "video",
      assetUuid: "video-asset",
      contentType: "video/x-flora-frc-v",
      durationMs: 9000,
      width: 640,
      height: 360,
      encryption: MEDIA_ENCRYPTION,
    },
  ],
  clientCreatedAt: "2026-12-05T10:00:00.000Z",
};

/** Closed record the store answers for one own send; `wirePrefix` is the 96-char index. */
function ownRecordJson(plaintext: unknown): string {
  return JSON.stringify({
    messageUuid: OWN_MESSAGE_UUID,
    conversationUuid: CONVERSATION,
    wirePrefix: `fscp2:${"A".repeat(90)}`,
    createdAt: "2026-12-05T10:00:00.000Z",
    plaintext,
  });
}

test("openThreadEnvelope reads an own v2 row from the local copy without receive", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ own: () => ownRecordJson(OWN_DISPLAY_PLAINTEXT) });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: ` ${OWNER.toUpperCase()} `,
      wire: "fscp2:OWNTHREAD",
      expectedSenderUserUuid: OWNER,
      expectedSenderDeviceUuid: SELF_DEVICE,
      messageUuid: OWN_MESSAGE_UUID,
    });

    // The stored copy is the local chat model, display fields included.
    assert.deepEqual(plaintext.blocks, OWN_DISPLAY_PLAINTEXT.blocks);
    assert.equal(plaintext.version, 1);
    // The wire never reaches receive: the sender is not its own recipient (§6.3).
    assert.equal(v2.receives.length, 0);
    assert.deepEqual(v2.ownLookups, [["uuid", OWN_MESSAGE_UUID]]);
    // The v1 profile and its handles stay untouched.
    assert.equal(v1.loads.length, 0);
    assert.equal(v1.pinned.length, 0);
    assert.equal(v1.unpinned.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("a server-minted own row id misses the store and the wire index still answers", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    own: (kind) => (kind === "wire" ? ownRecordJson(OWN_DISPLAY_PLAINTEXT) : null),
  });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:OWNROW",
      expectedSenderUserUuid: OWNER,
      expectedSenderDeviceUuid: SELF_DEVICE,
      // v2 mints the row id independently of the `messageUuid` inside the wire.
      messageUuid: "0192f3a4-5b6c-7d8e-9f01-0000000000ff",
    });

    assert.deepEqual(plaintext.blocks, OWN_DISPLAY_PLAINTEXT.blocks);
    assert.equal(v2.receives.length, 0);
    assert.deepEqual(v2.ownLookups, [
      ["uuid", "0192f3a4-5b6c-7d8e-9f01-0000000000ff"],
      ["wire", "fscp2:OWNROW"],
    ]);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("a stored own plaintext fills absent display fields with the wire defaults", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    own: () =>
      ownRecordJson({
        type: "blocks",
        version: 2,
        blocks: [
          { kind: "image", assetUuid: "img-asset", encryption: MEDIA_ENCRYPTION },
          { kind: "voice", assetUuid: "voice-asset", encryption: MEDIA_ENCRYPTION },
          { kind: "video", assetUuid: "video-asset", encryption: MEDIA_ENCRYPTION },
        ],
        clientCreatedAt: "2026-12-05T10:00:00.000Z",
      }),
  });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:OWNDEFAULTS",
      expectedSenderUserUuid: OWNER,
      expectedSenderDeviceUuid: SELF_DEVICE,
      messageUuid: OWN_MESSAGE_UUID,
    });

    assert.deepEqual(plaintext.blocks, [
      {
        kind: "image",
        assetUuid: "img-asset",
        contentType: "image/x-flora-frc-i",
        encryption: MEDIA_ENCRYPTION,
      },
      {
        kind: "voice",
        assetUuid: "voice-asset",
        contentType: "application/octet-stream",
        durationMs: 0,
        waveform: [],
        encryption: MEDIA_ENCRYPTION,
      },
      {
        kind: "video",
        assetUuid: "video-asset",
        contentType: "application/octet-stream",
        durationMs: 0,
        width: 0,
        height: 0,
        encryption: MEDIA_ENCRYPTION,
      },
    ]);
    assert.equal(v2.receives.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("openPreviewEnvelope resolves an own v2 preview through the wire form", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    own: () =>
      ownRecordJson({
        type: "blocks",
        version: 2,
        blocks: [{ kind: "text", body: "own preview" }],
        clientCreatedAt: "2026-12-05T10:00:00.000Z",
      }),
  });
  try {
    const plaintext = await openPreviewEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:OWNPREVIEW",
      v2: { senderUserUuid: OWNER, senderDeviceUuid: SELF_DEVICE },
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "own preview" }]);
    assert.equal(v2.receives.length, 0);
    assert.deepEqual(v2.ownLookups, [["wire", "fscp2:OWNPREVIEW"]]);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("an absent own record falls back to receive with the exact request", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    receive: () => receiveOutcome("opened", V2_OPENED_JSON),
    own: () => undefined,
  });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:OWNMISS",
      expectedSenderUserUuid: OWNER,
      expectedSenderDeviceUuid: SELF_DEVICE,
      v2: { receivedAtUnixSeconds: 1_700_000_002 },
      messageUuid: OWN_MESSAGE_UUID,
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    assert.deepEqual(v2.ownLookups, [
      ["uuid", OWN_MESSAGE_UUID],
      ["wire", "fscp2:OWNMISS"],
    ]);
    assert.deepEqual(JSON.parse(v2.receives[0] as string), {
      wire: "fscp2:OWNMISS",
      senderUserUuid: OWNER,
      senderDeviceUuid: SELF_DEVICE,
      senderDeviceStatus: "active",
      senderEpochCurrent: true,
      senderBundleRevisionRetained: true,
      receivedAtUnixSeconds: 1_700_000_002,
    });
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("a failing own lookup falls back to receive", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({
    receive: () => receiveOutcome("opened", V2_OPENED_JSON),
    own: () => {
      throw new Error("store unavailable");
    },
  });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:OWNSTOREERR",
      expectedSenderUserUuid: OWNER,
      expectedSenderDeviceUuid: SELF_DEVICE,
      messageUuid: OWN_MESSAGE_UUID,
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    assert.equal(v2.receives.length, 1);
    assert.deepEqual(v2.ownLookups, [["uuid", OWN_MESSAGE_UUID]]);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("a malformed stored own plaintext is malformedPlaintext", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ own: () => ownRecordJson({ type: "blocks" }) });
  try {
    await assertFacadeError(
      () =>
        openThreadEnvelope({
          ownerUserUuid: OWNER,
          wire: "fscp2:OWNBAD",
          expectedSenderUserUuid: OWNER,
          expectedSenderDeviceUuid: SELF_DEVICE,
          messageUuid: OWN_MESSAGE_UUID,
        }),
      FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    );
    assert.equal(v2.receives.length, 0);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("an inbound v2 row keeps using receive and never the local copy", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  const v2 = installV2Harness({ receive: () => receiveOutcome("opened", V2_OPENED_JSON) });
  try {
    const plaintext = await openThreadEnvelope({
      ownerUserUuid: OWNER,
      wire: "fscp2:PEERROW",
      expectedSenderUserUuid: PEER,
      expectedSenderDeviceUuid: PEER_DEVICE,
      messageUuid: OWN_MESSAGE_UUID,
    });

    assert.deepEqual(plaintext.blocks, [{ kind: "text", body: "v2 hello" }]);
    assert.deepEqual(v2.ownLookups, []);
    assert.equal(v2.receives.length, 1);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
    setFscpFacadeHarnessForTests(null);
  }
});

test("a v2 store failure crosses as FscpV2FacadeError unchanged", async () => {
  const v1 = createFakeFacade([SUMMARY]);
  installHarness(v1, RECORD_JSON);
  installV2Harness({
    receive: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.receive;
    },
  });
  try {
    let caught: unknown;
    try {
      await openThreadEnvelope({
        ownerUserUuid: OWNER,
        wire: "fscp2:HHHH",
        expectedSenderUserUuid: PEER,
        expectedSenderDeviceUuid: PEER_DEVICE,
      });
    } catch (error) {
      caught = error;
    }
    if (!(caught instanceof FscpV2FacadeError)) assert.fail("expected FscpV2FacadeError");
    assert.equal(caught.code, FSCP_V2_FACADE_ERROR_CODES.receive);
  } finally {
    setFscpV2FacadeHarnessForTests(null);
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


const ED25519_PUBLIC_KEY_B64 = Buffer.alloc(32).toString("base64url");
const ML_DSA_65_PUBLIC_KEY_B64 = Buffer.alloc(1952, 7).toString("base64url");

const SELF_IDENTITY: SafetyNumberV2Identity = {
  userUuid: OWNER,
  keyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
  ed25519PublicKey: ED25519_PUBLIC_KEY_B64,
  mlDsa65PublicKey: ML_DSA_65_PUBLIC_KEY_B64,
};

const PEER_IDENTITY: SafetyNumberV2Identity = {
  ...SELF_IDENTITY,
  userUuid: PEER,
};

/** Envelope-copy `UserDeviceKey` bundle as `fscp2:` wires and `deviceBundle()` carry it. */
function v2IdentityBundle(overrides: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    userUuid: PEER,
    keyEpochId: FSCP_BOOTSTRAP_KEY_EPOCH_ID,
    accountIdentity: {
      ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_B64,
      mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_B64,
    },
    ...overrides,
  };
}

function v2WireOf(envelope: Record<string, unknown>): string {
  return `fscp2:${Buffer.from(JSON.stringify(envelope)).toString("base64url")}`;
}

test("safetyNumberV2 delegates both identities without touching the profile", async () => {
  const fake = createFakeFacade([SUMMARY]);
  installHarness(fake, RECORD_JSON);
  try {
    const number = await safetyNumberV2({
      conversationUuid: CONVERSATION,
      first: SELF_IDENTITY,
      second: PEER_IDENTITY,
    });
    assert.equal(number, "cd".repeat(64));
    assert.deepEqual(fake.numbersV2, [
      { conversationUuid: CONVERSATION, first: SELF_IDENTITY, second: PEER_IDENTITY },
    ]);
    // Stateless: neither the profile load nor the vault migration may run.
    assert.equal(fake.loads.length, 0);
    assert.equal(fake.persists.length, 0);
  } finally {
    setFscpFacadeHarnessForTests(null);
  }
});

test("v2PeerIdentityFromWire reads the sender bundle identity", () => {
  const wire = v2WireOf({
    senderUserUuid: PEER,
    senderDeviceKeyBundle: v2IdentityBundle(),
  });
  assert.deepEqual(v2PeerIdentityFromWire(`  ${wire}\n`), PEER_IDENTITY);
});

test("v2PeerIdentityFromWire accepts a padded standard base64 body", () => {
  const json = JSON.stringify({ senderDeviceKeyBundle: v2IdentityBundle() });
  const wire = `fscp2:${Buffer.from(json).toString("base64")}`;
  assert.deepEqual(v2PeerIdentityFromWire(wire), PEER_IDENTITY);
});

test("v2PeerIdentityFromWire rejects a wrong prefix, broken base64 and non-JSON", () => {
  const body = Buffer.from(JSON.stringify({ senderDeviceKeyBundle: v2IdentityBundle() }));
  assert.equal(v2PeerIdentityFromWire(`fscp1:${body.toString("base64url")}`), null);
  assert.equal(v2PeerIdentityFromWire(`FSCP2:${body.toString("base64url")}`), null);
  assert.equal(v2PeerIdentityFromWire("fscp2:!!!!"), null);
  assert.equal(
    v2PeerIdentityFromWire(`fscp2:${Buffer.from("not json").toString("base64url")}`),
    null,
  );
  assert.equal(v2PeerIdentityFromWire(`fscp2:${Buffer.from("[]").toString("base64url")}`), null);
  assert.equal(v2PeerIdentityFromWire(""), null);
});

test("v2PeerIdentityFromWire requires an object senderDeviceKeyBundle", () => {
  assert.equal(v2PeerIdentityFromWire(v2WireOf({})), null);
  assert.equal(v2PeerIdentityFromWire(v2WireOf({ senderDeviceKeyBundle: null })), null);
  assert.equal(v2PeerIdentityFromWire(v2WireOf({ senderDeviceKeyBundle: "bundle" })), null);
});

test("v2PeerIdentityFromWire reconciles the envelope sender with the bundle", () => {
  const mismatched = v2WireOf({
    senderUserUuid: OWNER,
    senderDeviceKeyBundle: v2IdentityBundle(),
  });
  assert.equal(v2PeerIdentityFromWire(mismatched), null);

  for (const senderUserUuid of [undefined, "", PEER]) {
    const envelope: Record<string, unknown> = { senderDeviceKeyBundle: v2IdentityBundle() };
    if (senderUserUuid !== undefined) envelope.senderUserUuid = senderUserUuid;
    assert.deepEqual(v2PeerIdentityFromWire(v2WireOf(envelope)), PEER_IDENTITY);
  }
});

test("v2PeerIdentityFromWire rejects keys of the wrong length or with padding", () => {
  const cases = [
    {
      ed25519PublicKeyBase64Url: Buffer.alloc(31).toString("base64url"),
      mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_B64,
    },
    {
      ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_B64,
      mlDsa65PublicKeyBase64Url: Buffer.alloc(1951).toString("base64url"),
    },
    {
      ed25519PublicKeyBase64Url: `${ED25519_PUBLIC_KEY_B64}=`,
      mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_B64,
    },
  ];
  for (const accountIdentity of cases) {
    const wire = v2WireOf({
      senderDeviceKeyBundle: v2IdentityBundle({ accountIdentity }),
    });
    assert.equal(v2PeerIdentityFromWire(wire), null);
  }
});

test("v2PeerIdentityFromWire rejects a non-canonical bundle UUID", () => {
  for (const userUuid of [
    "AAAAAAAA-AAAA-4AAA-8AAA-AAAAAAAAAAAA",
    ` ${PEER}`,
    "not-a-uuid",
    "",
  ]) {
    const wire = v2WireOf({ senderDeviceKeyBundle: v2IdentityBundle({ userUuid }) });
    assert.equal(v2PeerIdentityFromWire(wire), null, String(userUuid));
  }
  const badEpoch = v2WireOf({
    senderDeviceKeyBundle: v2IdentityBundle({
      keyEpochId: "00000000-0000-4000-8000-00000000000A",
    }),
  });
  assert.equal(v2PeerIdentityFromWire(badEpoch), null);
});

test("v2OwnIdentityFromDeviceBundle reads the own account identity", () => {
  assert.deepEqual(v2OwnIdentityFromDeviceBundle(v2IdentityBundle()), PEER_IDENTITY);
});

test("v2OwnIdentityFromDeviceBundle rejects a missing account identity or bad keys", () => {
  const { accountIdentity: _omitted, ...withoutAccountIdentity } = v2IdentityBundle();
  assert.equal(v2OwnIdentityFromDeviceBundle(withoutAccountIdentity), null);
  assert.equal(v2OwnIdentityFromDeviceBundle(v2IdentityBundle({ accountIdentity: {} })), null);
  assert.equal(
    v2OwnIdentityFromDeviceBundle(
      v2IdentityBundle({
        accountIdentity: {
          ed25519PublicKeyBase64Url: ED25519_PUBLIC_KEY_B64,
          mlDsa65PublicKeyBase64Url: Buffer.alloc(1951).toString("base64url"),
        },
      }),
    ),
    null,
  );
  assert.equal(
    v2OwnIdentityFromDeviceBundle(
      v2IdentityBundle({
        accountIdentity: {
          ed25519PublicKeyBase64Url: 42,
          mlDsa65PublicKeyBase64Url: ML_DSA_65_PUBLIC_KEY_B64,
        },
      }),
    ),
    null,
  );
});
