import assert from "node:assert/strict";
import test from "node:test";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";
import type { FscpFacade, FscpOpenedPlaintext, FscpProfileSummary } from "@flora/client-core/fscp/wasm";
import type { FscpWasmGlue } from "@flora/client-core/fscp/wasm";
import type { ConversationListItemDto } from "@/lib/social_api";
import { FSCP_BOOTSTRAP_DEVICE_UUID, setFscpFacadeHarnessForTests } from "@/lib/fscp/facade";
import { setFscpV2FacadeHarnessForTests } from "@/lib/fscp/v2_facade";
import { setV2SenderFactsForTests } from "@/lib/fscp/v2_sender_facts";
import { previewSenderUserUuid } from "@/app/(dashboard)/messages/use_messages_list_preview_decrypt";
import {
  scheduleMessagesListPreviewBatch,
  type MessagesListPreviewJob,
} from "./messages_list_preview_queue";

const VIEWER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const OTHER_PEER = "99999999-9999-4999-8999-999999999999";
const CONVERSATION = "33333333-3333-4333-8333-333333333333";

const OWN_DEVICE = "77777777-7777-4777-8777-777777777777";
const PEER_DEVICE = "88888888-8888-4888-8888-888888888888";

function v2WireOf(senderUserUuid: string, senderDeviceUuid: string): string {
  const json = JSON.stringify({ senderUserUuid, senderDeviceUuid });
  return `fscp2:${btoa(json).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "")}`;
}

const OWN_WIRE = v2WireOf(VIEWER, OWN_DEVICE);
const PEER_WIRE = v2WireOf(OTHER_PEER, PEER_DEVICE);

// Deterministic registry answer for the preview credential gate: both sender devices are active
// in their current epoch, so the production `getUserDevicesV2` read is never attempted here.
setV2SenderFactsForTests(async () => ({
  primaryKeyEpochId: "00000000-0000-4000-8000-0000000000e1",
  devices: [
    { deviceUuid: OWN_DEVICE, deviceKeyId: "own-device-key" },
    { deviceUuid: PEER_DEVICE, deviceKeyId: "peer-device-key" },
  ],
}));

const V2_PLAINTEXT_JSON = JSON.stringify({
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "v2 preview" }],
  clientCreatedAt: "2026-12-05T10:00:00.000Z",
});

const OWN_STORE_PLAINTEXT = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "own local preview" }],
  clientCreatedAt: "2026-12-05T10:05:00.000Z",
} as const;

/** Closed shape of the local copy the store keeps for an own send (`fscp_v2.md` §6.3). */
const OWN_STORE_RECORD_JSON = JSON.stringify({
  messageUuid: "66666666-6666-4666-8666-666666666666",
  conversationUuid: CONVERSATION,
  wirePrefix: "fscp2:store-index",
  createdAt: "2026-12-05T10:05:00.000Z",
  plaintext: OWN_STORE_PLAINTEXT,
});

/**
 * Closed-shape store record whose own `plaintext` is unrealizable: `type: "blocks"` without the
 * `blocks` array (an empty array would normalize to a block-less preview instead of failing).
 *
 * The record shape is closed on purpose. Raw invalid JSON at the `own_plaintext_for_wire` seam
 * throws inside the wasm wrapper, where `readOwnV2Plaintext` treats any store failure as a miss and
 * falls back to `receive_dm`; only a well-formed record with a malformed `plaintext` is the
 * authoritative fail-closed branch (`malformedPlaintext`).
 */
const MALFORMED_OWN_STORE_RECORD_JSON = JSON.stringify({
  messageUuid: "77777777-7777-4777-8777-777777777777",
  conversationUuid: CONVERSATION,
  wirePrefix: "fscp2:store-index",
  createdAt: "2026-12-05T10:06:00.000Z",
  plaintext: { type: "blocks" },
});

const V1_PLAINTEXT: FscpOpenedPlaintext = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "v1 preview" }],
  clientCreatedAt: "2026-11-29T12:00:00.000Z",
};

const V1_ENVELOPE = {
  version: 1,
  messageUuid: "44444444-4444-4444-8444-444444444444",
  conversationUuid: CONVERSATION,
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  senderUserUuid: PEER,
  senderDeviceUuid: FSCP_BOOTSTRAP_DEVICE_UUID,
  messageKeyId: "55555555-5555-4555-8555-555555555555",
  createdAt: "2026-11-29T12:00:00.000Z",
  ciphertextBase64Url: "ciphertext",
  aead: { name: "xchacha20-poly1305", nonceBase64Url: "nonce" },
  recipients: [],
} as const;

const SUMMARY: FscpProfileSummary = {
  ownerUserUuid: VIEWER,
  deviceKeyId: null,
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  agreementPublicKeyBase64Url: "agreement-public",
  deviceAgreementPublicKeyBase64Url: "device-agreement-public",
  signingPublicKeyBase64Url: "self-identity-public",
  deviceSigningPublicKeyBase64Url: "device-signing-public",
  hasDeviceHalves: false,
};

/** Local copy one fake store answers for an own wire; the default store holds none. */
type FakeOwnStoreRecord = Readonly<{ wire: string; recordJson: string }>;

/** Fake v2 store log: raw receive requests and the number of `persist()` calls. */
type FakeV2Store = Readonly<{ receives: string[]; persists: () => number }>;

/** Install a fake v2 store and return the raw receive requests it recorded. */
function installV2Store(own?: FakeOwnStoreRecord): FakeV2Store {
  const receives: string[] = [];
  let persists = 0;

  class FakeV2Handle {
    constructor(_ownerUserUuid: string) {}

    static async open(_profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return true;
    }

    async persist(): Promise<void> {
      persists += 1;
    }

    async receive_dm(requestJson: string): Promise<string> {
      return this.receive_dm_checked(requestJson);
    }

    /** The preview path must land here: a read-only decrypt that records nothing. */
    async receive_dm_preview(requestJson: string): Promise<string> {
      return this.receive_dm_checked(requestJson);
    }

    /** Checked receive answer of the closed six-key shape; the plain parser ignores the extras. */
    async receive_dm_checked(requestJson: string): Promise<string> {
      receives.push(requestJson);
      return JSON.stringify({
        outcome: "opened",
        plaintextJson: V2_PLAINTEXT_JSON,
        identity: null,
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      });
    }

    /** No message-id copy: the preview path keys the local lookup by wire. */
    async own_plaintext(): Promise<string | null> {
      return null;
    }

    /** The seeded local copy of one own wire, or `null` when the store holds none. */
    async own_plaintext_for_wire(wire: string): Promise<string | null> {
      return own !== undefined && wire === own.wire ? own.recordJson : null;
    }
  }

  const glue = { FscpV2Handle: FakeV2Handle } as unknown as FscpWasmGlue;
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });
  return { receives, persists: () => persists };
}

/** Install a store-backed v1 profile whose unpinned read always answers `V1_PLAINTEXT`. */
function installV1Facade(): void {
  const facade = {
    setTransport: () => undefined,
    profileLoad: async () => SUMMARY,
    openDmEnvelopeUnpinned: async () => ({ plaintext: V1_PLAINTEXT, envelope: V1_ENVELOPE }),
  } as unknown as FscpFacade;
  setFscpFacadeHarnessForTests({
    loadFacade: async () => facade,
    readRecordJson: async () => null,
  });
}

function resetHarnesses(): void {
  setFscpV2FacadeHarnessForTests(null);
  setFscpFacadeHarnessForTests(null);
}

async function waitFor(predicate: () => boolean, label: string): Promise<void> {
  const deadline = Date.now() + 2_000;
  while (!predicate()) {
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${label}`);
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
}

type Recorded = Readonly<{
  successes: Array<Readonly<{ peerUuid: string; msgKey: string; plain: FscpMessagePlaintext }>>;
  failures: string[];
  cancel: () => void;
}>;

function runJobs(jobs: MessagesListPreviewJob[]): Recorded {
  const successes: Array<Readonly<{ peerUuid: string; msgKey: string; plain: FscpMessagePlaintext }>> =
    [];
  const failures: string[] = [];
  const keys = new Map(jobs.map((job) => [job.peerUuid, job.msgKey]));
  const cancel = scheduleMessagesListPreviewBatch({
    jobs,
    viewerNorm: VIEWER,
    getLatestMsgKey: (peerUuid) => keys.get(peerUuid) ?? null,
    onSuccess: (peerUuid, msgKey, plain) => {
      successes.push({ peerUuid, msgKey, plain });
    },
    onFail: (peerUuid, msgKey) => {
      failures.push(`${peerUuid}:${msgKey}`);
    },
  });
  return { successes, failures, cancel };
}

test("an fscp2 preview carries the row sender and the wire sender device", async () => {
  const store = installV2Store();
  const own: MessagesListPreviewJob = {
    peerUuid: PEER,
    enc: OWN_WIRE,
    msgKey: "own-key",
    senderUserUuid: VIEWER,
  };
  const inbound: MessagesListPreviewJob = {
    peerUuid: OTHER_PEER,
    enc: PEER_WIRE,
    msgKey: "peer-key",
    senderUserUuid: OTHER_PEER,
  };
  const run = runJobs([own, inbound]);
  try {
    await waitFor(() => run.successes.length + run.failures.length === 2, "both previews");

    assert.deepEqual(run.failures, []);
    assert.equal(run.successes.length, 2);

    const requests = store.receives.map(
      (raw) => JSON.parse(raw) as Readonly<{ wire: string; senderUserUuid: string; senderDeviceUuid: string }>,
    );
    const ownRequest = requests.find((request) => request.wire === OWN_WIRE);
    const peerRequest = requests.find((request) => request.wire === PEER_WIRE);
    assert.equal(ownRequest?.senderUserUuid, VIEWER);
    assert.equal(ownRequest?.senderDeviceUuid, OWN_DEVICE);
    assert.equal(peerRequest?.senderUserUuid, OTHER_PEER);
    assert.equal(peerRequest?.senderDeviceUuid, PEER_DEVICE);
    // The preview decrypt is read-only and must never persist.
    assert.equal(store.persists(), 0);
  } finally {
    run.cancel();
    resetHarnesses();
  }
});

test("a peer-row fscp2 preview of a wire naming another sender fails without a store call", async () => {
  const store = installV2Store();
  // The row says the peer wrote last, but the wire is signed by a third account.
  const run = runJobs([
    { peerUuid: OTHER_PEER, enc: PEER_WIRE, msgKey: "spoof-key", senderUserUuid: PEER },
  ]);
  try {
    await waitFor(() => run.successes.length + run.failures.length === 1, "the spoofed preview");

    assert.deepEqual(run.failures, [`${OTHER_PEER}:spoof-key`]);
    assert.equal(run.successes.length, 0);
    assert.equal(store.receives.length, 0, "a mismatching sender never reaches the store");
  } finally {
    run.cancel();
    resetHarnesses();
  }
});

test("an own fscp2 preview opens the stored local copy and never calls receive_dm", async () => {
  const store = installV2Store({ wire: OWN_WIRE, recordJson: OWN_STORE_RECORD_JSON });
  const run = runJobs([
    { peerUuid: PEER, enc: OWN_WIRE, msgKey: "own-key", senderUserUuid: VIEWER },
    { peerUuid: OTHER_PEER, enc: PEER_WIRE, msgKey: "peer-key", senderUserUuid: OTHER_PEER },
  ]);
  try {
    await waitFor(() => run.successes.length + run.failures.length === 2, "both previews");

    assert.deepEqual(run.failures, []);
    assert.equal(run.successes.length, 2);

    const ownPreview = run.successes.find((entry) => entry.peerUuid === PEER);
    assert.deepEqual(ownPreview?.plain.blocks, OWN_STORE_PLAINTEXT.blocks);

    // Only the inbound row falls through to the store gate; the own row is served locally.
    const requestWires = store.receives.map((raw) => (JSON.parse(raw) as Readonly<{ wire: string }>).wire);
    assert.deepEqual(requestWires, [PEER_WIRE]);
    assert.equal(store.persists(), 0);
  } finally {
    run.cancel();
    resetHarnesses();
  }
});

test("a closed-shape store record with an invalid plaintext fails the own fscp2 preview closed and never calls receive_dm", async () => {
  const store = installV2Store({
    wire: OWN_WIRE,
    recordJson: MALFORMED_OWN_STORE_RECORD_JSON,
  });
  const run = runJobs([
    { peerUuid: PEER, enc: OWN_WIRE, msgKey: "own-key", senderUserUuid: VIEWER },
    { peerUuid: OTHER_PEER, enc: PEER_WIRE, msgKey: "peer-key", senderUserUuid: OTHER_PEER },
  ]);
  try {
    await waitFor(() => run.successes.length + run.failures.length === 2, "both previews");

    // The authoritative local copy fails the own row; the inbound row of the same batch still opens.
    assert.deepEqual(run.failures, [`${PEER}:own-key`]);
    assert.deepEqual(run.successes.map((entry) => entry.peerUuid), [OTHER_PEER]);

    // Fail closed: the malformed own wire never falls through to the store gate.
    const requestWires = store.receives.map((raw) => (JSON.parse(raw) as Readonly<{ wire: string }>).wire);
    assert.deepEqual(requestWires, [PEER_WIRE]);
    assert.equal(store.persists(), 0);
  } finally {
    run.cancel();
    resetHarnesses();
  }
});

test("an fscp1 preview takes the same context and still opens", async () => {
  installV1Facade();
  const run = runJobs([
    { peerUuid: PEER, enc: "fscp1:preview", msgKey: "v1-key", senderUserUuid: VIEWER },
  ]);
  try {
    await waitFor(() => run.successes.length + run.failures.length === 1, "the v1 preview");

    assert.deepEqual(run.failures, []);
    assert.deepEqual(run.successes[0]?.plain.blocks, [{ kind: "text", body: "v1 preview" }]);
  } finally {
    run.cancel();
    resetHarnesses();
  }
});

test("previewSenderUserUuid names the viewer for an own row and the peer otherwise", () => {
  const row = (lastMessageIsFromMe: boolean): ConversationListItemDto =>
    ({ otherUserUuid: PEER, lastMessageIsFromMe }) as ConversationListItemDto;

  assert.equal(previewSenderUserUuid(row(true), VIEWER), VIEWER);
  assert.equal(previewSenderUserUuid(row(false), VIEWER), PEER);
});
