import assert from "node:assert/strict";
import test from "node:test";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2DeviceRef,
} from "@flora/client-core/fscp/v2";
import type { FscpWasmGlue, FscpWasmV2Handle } from "@flora/client-core/fscp/wasm";
import { FscpFacadeProfileError } from "./facade.js";
import { FSCP_V2_PROFILE_ID, setFscpV2FacadeHarnessForTests } from "./v2_facade.js";
import {
  FSCP_V2_SEND_SESSION_CACHE_MAX,
  forgetV2SendSessions,
  sendV2Message,
  type FscpV2SendParams,
  type FscpV2SendRecipientPlan,
} from "./v2_send.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OWNER_TWO = "12121212-1212-4212-8212-121212121212";
const PEER = "22222222-2222-4222-8222-222222222222";
const PEER_DEVICE_A = "33333333-3333-4333-8333-333333333333";
const PEER_DEVICE_B = "44444444-4444-4444-8444-444444444444";
const PEER_DEVICE_KEY_A = "55555555-5555-4555-8555-555555555551";
const PEER_DEVICE_KEY_B = "55555555-5555-4555-8555-555555555552";
const SELF_DEVICE = "66666666-6666-4666-8666-666666666666";
const SELF_DEVICE_KEY = "66666666-6666-4666-8666-666666666661";
const OTHER_DEVICE = "77777777-7777-4777-8777-777777777777";
const OTHER_DEVICE_KEY = "77777777-7777-4777-8777-777777777771";
const OWNER_TWO_DEVICE = "88888888-8888-4888-8888-888888888888";
const OWNER_TWO_DEVICE_KEY = "88888888-8888-4888-8888-888888888881";

const CONVERSATION = "99999999-9999-4999-8999-999999999999";
const EPOCH = "00000000-0000-4000-8000-000000000001";
const MESSAGE = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const MESSAGE_KEY = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const CREATED_AT = "2026-01-02T03:04:05.000Z";

const SELF_REF: FscpV2DeviceRef = {
  userUuid: OWNER,
  deviceUuid: SELF_DEVICE,
  deviceKeyId: SELF_DEVICE_KEY,
};
const OTHER_SELF_REF: FscpV2DeviceRef = {
  userUuid: OWNER,
  deviceUuid: OTHER_DEVICE,
  deviceKeyId: OTHER_DEVICE_KEY,
};
const OWNER_TWO_REF: FscpV2DeviceRef = {
  userUuid: OWNER_TWO,
  deviceUuid: OWNER_TWO_DEVICE,
  deviceKeyId: OWNER_TWO_DEVICE_KEY,
};
const PEER_REF_A: FscpV2DeviceRef = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_A,
  deviceKeyId: PEER_DEVICE_KEY_A,
};
const PEER_REF_B: FscpV2DeviceRef = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_B,
  deviceKeyId: PEER_DEVICE_KEY_B,
};

const SENDER_BUNDLE: Record<string, unknown> = {
  userUuid: OWNER,
  deviceUuid: SELF_DEVICE,
  deviceKeyId: SELF_DEVICE_KEY,
};
const PEER_BUNDLE_A: Record<string, unknown> = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_A,
  deviceKeyId: PEER_DEVICE_KEY_A,
};
const PEER_BUNDLE_B: Record<string, unknown> = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_B,
  deviceKeyId: PEER_DEVICE_KEY_B,
};

const RECIPIENT_A: FscpV2SendRecipientPlan = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_A,
  deviceKeyId: PEER_DEVICE_KEY_A,
  bundle: PEER_BUNDLE_A,
  oneTimePreKeyId: "otpk-a",
};
const RECIPIENT_B: FscpV2SendRecipientPlan = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_B,
  deviceKeyId: PEER_DEVICE_KEY_B,
  bundle: PEER_BUNDLE_B,
  oneTimePreKeyId: null,
};
const RECIPIENT_WITHOUT_LEASE: FscpV2SendRecipientPlan = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE_B,
  deviceKeyId: PEER_DEVICE_KEY_B,
  bundle: PEER_BUNDLE_B,
};

function sendParams(overrides: Partial<FscpV2SendParams> = {}): FscpV2SendParams {
  return {
    ownerUserUuid: OWNER,
    conversationUuid: CONVERSATION,
    keyEpochId: EPOCH,
    messageUuid: MESSAGE,
    messageKeyId: MESSAGE_KEY,
    createdAt: CREATED_AT,
    plaintext: { body: "hello" },
    recipients: [RECIPIENT_A],
    senderDeviceKeyBundle: SENDER_BUNDLE,
    frankTagBase64Url: null,
    senderDevices: [SELF_REF],
    receiverDevices: [PEER_REF_A, PEER_REF_B],
    senderOtherEpochDevices: [],
    ...overrides,
  };
}

/** Calls the fake handle records, asserted per test. */
type FakeCalls = {
  opened: Array<readonly [profileId: string, ownerUserUuid: string]>;
  establishes: Array<Readonly<{ bundleJson: string; oneTimePreKeyId: string | null }>>;
  sends: string[];
  persists: number;
  order: string[];
};

type FakeOptions = Readonly<{
  establish?: (bundleJson: string, oneTimePreKeyId: string | null) => string | Promise<string>;
  send?: (requestJson: string) => string | Promise<string>;
}>;

function freshCalls(): FakeCalls {
  return { opened: [], establishes: [], sends: [], persists: 0, order: [] };
}

function readBundleField(bundleJson: string, field: string): string {
  const value: unknown = JSON.parse(bundleJson);
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error("test bundle is not an object");
  }
  const fieldValue = (value as Record<string, unknown>)[field];
  if (typeof fieldValue !== "string" || fieldValue.length === 0) {
    throw new Error(`test bundle has no ${field}`);
  }
  return fieldValue;
}

/** A closed `{ sessionId, handshake }` answer derived from the recipient bundle. */
function establishedAnswer(bundleJson: string, oneTimePreKeyId: string | null): string {
  const recipientDeviceKeyId = readBundleField(bundleJson, "deviceKeyId");
  return JSON.stringify({
    sessionId: `session:${recipientDeviceKeyId}`,
    handshake: {
      recipientDeviceKeyId,
      recipientSignedPreKeyId: "signed-pre-key",
      recipientOneTimePreKeyId: oneTimePreKeyId,
      ephemeralPublicKeyBase64Url: "ephemeral",
      mlKemCiphertextBase64Url: "kem",
    },
  });
}

/**
 * A fake `FscpV2Handle` class with the static `open` the durable wrapper drives; no wasm is
 * involved. Every call the wrapper makes is recorded on {@link FakeCalls}.
 */
function makeV2Class(calls: FakeCalls, options: FakeOptions): FscpWasmGlue["FscpV2Handle"] {
  class FakeV2Handle implements FscpWasmV2Handle {
    constructor(_ownerUserUuid: string) {}

    static async open(profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      calls.opened.push([profileId, ownerUserUuid] as const);
      calls.order.push("open");
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return true;
    }

    async persist(): Promise<void> {
      calls.order.push("persist");
      calls.persists += 1;
    }

    ensure_material(_specJson: string): string {
      throw new Error("ensure_material must not be called by sendV2Message");
    }

    device_bundle(): string {
      throw new Error("device_bundle must not be called by sendV2Message");
    }

    pending_device_bundle(): string {
      throw new Error("pending_device_bundle must not be called by sendV2Message");
    }

    active_device_bundle(): string {
      throw new Error("active_device_bundle must not be called by sendV2Message");
    }

    apply_d2d_envelope(): string {
      throw new Error("apply_d2d_envelope must not be called by sendV2Message");
    }

    async establish_outbound(
      bundleJson: string,
      oneTimePreKeyId?: string | null,
    ): Promise<string> {
      const leaseId = oneTimePreKeyId ?? null;
      calls.establishes.push({ bundleJson, oneTimePreKeyId: leaseId });
      calls.order.push("establish");
      if (options.establish) return options.establish(bundleJson, leaseId);
      return establishedAnswer(bundleJson, leaseId);
    }

    async establish_inbound(_requestJson: string): Promise<string> {
      throw new Error("establish_inbound must not be called by sendV2Message");
    }

    async send_dm(requestJson: string): Promise<string> {
      calls.sends.push(requestJson);
      calls.order.push("send");
      if (options.send) return options.send(requestJson);
      return "fscp2:test-wire";
    }

    async receive_dm(_requestJson: string): Promise<string> {
      throw new Error("receive_dm must not be called by sendV2Message");
    }

    async receive_dm_checked(requestJson: string): Promise<string> {
      return this.receive_dm(requestJson);
    }

    async receive_dm_preview(requestJson: string): Promise<string> {
      return this.receive_dm(requestJson);
    }

    async retry_pending_send(): Promise<string> {
      throw new Error("retry_pending_send must not be called by sendV2Message");
    }

    async bootstrap_epoch(_requestJson: string): Promise<string> {
      throw new Error("bootstrap_epoch must not be called by sendV2Message");
    }

    async bootstrap_discard(): Promise<void> {
      throw new Error("bootstrap_discard must not be called by sendV2Message");
    }

    async restore_key_backup(_requestJson: string): Promise<string> {
      throw new Error("restore_key_backup must not be called by sendV2Message");
    }

    async rotate_key_backup_passphrase(_requestJson: string): Promise<string> {
      throw new Error("rotate_key_backup_passphrase must not be called by sendV2Message");
    }

    async own_plaintext(): Promise<string | null> {
      throw new Error("own_plaintext must not be called by sendV2Message");
    }

    async own_plaintext_for_wire(): Promise<string | null> {
      throw new Error("own_plaintext_for_wire must not be called by sendV2Message");
    }

    approve_device(): string {
      throw new Error("approve_device must not be called by sendV2Message");
    }

    sign_device_proof(): string {
      throw new Error("sign_device_proof must not be called by sendV2Message");
    }

    async prepare_d2d_target(): Promise<string> {
      throw new Error("prepare_d2d_target must not be called by sendV2Message");
    }

    async send_d2d_recovery(): Promise<string> {
      throw new Error("send_d2d_recovery must not be called by sendV2Message");
    }

    free(): void {}
  }
  return FakeV2Handle;
}

/** Fail a call into a v1 glue entry; the v2 wrapper never touches these. */
function unused(): never {
  throw new Error("a v1 glue entry was called from a v2 test");
}

/** Minimal `FscpWasmGlue` exposing only the v2 handle class the wrapper reads. */
function makeGlue(handle: FscpWasmGlue["FscpV2Handle"]): FscpWasmGlue {
  return {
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
    FscpV2Handle: handle,
  };
}

/** Install a fresh harness and an empty session cache; returns the call log. */
function install(options: FakeOptions = {}): FakeCalls {
  const calls = freshCalls();
  forgetV2SendSessions();
  const glue = makeGlue(makeV2Class(calls, options));
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });
  return calls;
}

type SentHandshake = {
  recipientDeviceKeyId: string;
  recipientSignedPreKeyId: string;
  recipientOneTimePreKeyId: string | null;
  ephemeralPublicKeyBase64Url: string;
  mlKemCiphertextBase64Url: string;
};

type SentRecipient = {
  userUuid: string;
  deviceUuid: string;
  recipientDeviceKeyId: string;
  sessionId: string;
  handshake: SentHandshake | null;
};

type SentRequest = {
  conversationUuid: string;
  keyEpochId: string;
  messageUuid: string;
  messageKeyId: string;
  senderUserUuid: string;
  senderDeviceUuid: string;
  createdAt: string;
  plaintext: Record<string, unknown>;
  recipients: SentRecipient[];
  senderDeviceKeyBundle: Record<string, unknown> | null;
  frankTagBase64Url: string | null;
  senderDevices: FscpV2DeviceRef[];
  receiverDevices: FscpV2DeviceRef[];
  senderOtherEpochDevices: FscpV2DeviceRef[];
};

function sentRequest(calls: FakeCalls, index: number): SentRequest {
  const raw = calls.sends[index];
  if (raw === undefined) throw new Error(`no send recorded at index ${index}`);
  return JSON.parse(raw) as SentRequest;
}

test("fails closed before establish when a fresh handshake plan has no bundle", async () => {
  const calls = install();
  const plan: FscpV2SendRecipientPlan = {
    userUuid: PEER,
    deviceUuid: PEER_DEVICE_A,
    deviceKeyId: PEER_DEVICE_KEY_A,
    oneTimePreKeyId: "otpk-a",
  };

  await assert.rejects(
    sendV2Message(sendParams({ recipients: [plan] })),
    (error: unknown) => {
      assert.ok(error instanceof FscpV2FacadeError);
      assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.bundle);
      return true;
    },
  );
  assert.equal(calls.establishes.length, 0);
  assert.equal(calls.sends.length, 0);
  assert.equal(calls.persists, 0);
});

test("the first send establishes every recipient, announces each handshake and caches the session", async () => {
  const calls = install();

  const wire = await sendV2Message(sendParams({ recipients: [RECIPIENT_A, RECIPIENT_B] }));

  assert.equal(wire, "fscp2:test-wire");
  assert.equal(calls.establishes.length, 2);
  const [first, second] = calls.establishes;
  assert.ok(first);
  assert.ok(second);
  assert.deepEqual(JSON.parse(first.bundleJson), PEER_BUNDLE_A);
  assert.equal(first.oneTimePreKeyId, "otpk-a");
  assert.deepEqual(JSON.parse(second.bundleJson), PEER_BUNDLE_B);
  assert.equal(second.oneTimePreKeyId, null);

  const sent = sentRequest(calls, 0);
  assert.equal(sent.senderDeviceUuid, SELF_DEVICE);
  assert.deepEqual(sent.recipients[0], {
    userUuid: PEER,
    deviceUuid: PEER_DEVICE_A,
    recipientDeviceKeyId: PEER_DEVICE_KEY_A,
    sessionId: `session:${PEER_DEVICE_KEY_A}`,
    handshake: {
      recipientDeviceKeyId: PEER_DEVICE_KEY_A,
      recipientSignedPreKeyId: "signed-pre-key",
      recipientOneTimePreKeyId: "otpk-a",
      ephemeralPublicKeyBase64Url: "ephemeral",
      mlKemCiphertextBase64Url: "kem",
    },
  });
  assert.equal(sent.recipients[1]?.sessionId, `session:${PEER_DEVICE_KEY_B}`);
  assert.equal(sent.recipients[1]?.handshake?.recipientOneTimePreKeyId, null);
  assert.deepEqual(calls.order, ["open", "establish", "establish", "send", "persist"]);
});

test("a repeat send reuses the cached sessions and sends null handshakes", async () => {
  const calls = install();

  await sendV2Message(sendParams({ recipients: [RECIPIENT_A, RECIPIENT_B] }));
  await sendV2Message(sendParams({ recipients: [RECIPIENT_A, RECIPIENT_B] }));

  assert.equal(calls.establishes.length, 2);
  const secondSend = sentRequest(calls, 1);
  assert.equal(secondSend.recipients[0]?.sessionId, `session:${PEER_DEVICE_KEY_A}`);
  assert.equal(secondSend.recipients[0]?.handshake, null);
  assert.equal(secondSend.recipients[1]?.sessionId, `session:${PEER_DEVICE_KEY_B}`);
  assert.equal(secondSend.recipients[1]?.handshake, null);
  assert.equal(calls.persists, 2);
});

test("forgetV2SendSessions makes the next send establish again", async () => {
  const calls = install();

  await sendV2Message(sendParams({ recipients: [RECIPIENT_A] }));
  forgetV2SendSessions();
  await sendV2Message(sendParams({ recipients: [RECIPIENT_A] }));

  assert.equal(calls.establishes.length, 2);
  assert.notEqual(sentRequest(calls, 1).recipients[0]?.handshake, null);
});

test("forgetV2SendSessions(owner) keeps the sessions of another owner", async () => {
  const calls = install();

  await sendV2Message(sendParams({ ownerUserUuid: OWNER, recipients: [RECIPIENT_A] }));
  await sendV2Message(
    sendParams({
      ownerUserUuid: OWNER_TWO,
      recipients: [RECIPIENT_A],
      senderDeviceKeyBundle: null,
      senderDevices: [OWNER_TWO_REF],
    }),
  );
  forgetV2SendSessions(OWNER);
  await sendV2Message(sendParams({ ownerUserUuid: OWNER, recipients: [RECIPIENT_A] }));
  await sendV2Message(
    sendParams({
      ownerUserUuid: OWNER_TWO,
      recipients: [RECIPIENT_A],
      senderDeviceKeyBundle: null,
      senderDevices: [OWNER_TWO_REF],
    }),
  );

  assert.equal(calls.establishes.length, 3);
  assert.equal(calls.sends.length, 4);
});

test("sends the exact fourteen fields, mapping absent optionals to null", async () => {
  const calls = install();

  await sendV2Message(
    sendParams({
      recipients: [RECIPIENT_A, RECIPIENT_WITHOUT_LEASE],
      senderDeviceKeyBundle: null,
      frankTagBase64Url: null,
    }),
  );

  const sent = sentRequest(calls, 0);
  assert.deepEqual(Object.keys(sent), [
    "conversationUuid",
    "keyEpochId",
    "messageUuid",
    "messageKeyId",
    "senderUserUuid",
    "senderDeviceUuid",
    "createdAt",
    "plaintext",
    "recipients",
    "senderDeviceKeyBundle",
    "frankTagBase64Url",
    "senderDevices",
    "receiverDevices",
    "senderOtherEpochDevices",
  ]);
  assert.deepEqual(sent, {
    conversationUuid: CONVERSATION,
    keyEpochId: EPOCH,
    messageUuid: MESSAGE,
    messageKeyId: MESSAGE_KEY,
    senderUserUuid: OWNER,
    senderDeviceUuid: SELF_DEVICE,
    createdAt: CREATED_AT,
    plaintext: { body: "hello" },
    recipients: [
      {
        userUuid: PEER,
        deviceUuid: PEER_DEVICE_A,
        recipientDeviceKeyId: PEER_DEVICE_KEY_A,
        sessionId: `session:${PEER_DEVICE_KEY_A}`,
        handshake: {
          recipientDeviceKeyId: PEER_DEVICE_KEY_A,
          recipientSignedPreKeyId: "signed-pre-key",
          recipientOneTimePreKeyId: "otpk-a",
          ephemeralPublicKeyBase64Url: "ephemeral",
          mlKemCiphertextBase64Url: "kem",
        },
      },
      {
        userUuid: PEER,
        deviceUuid: PEER_DEVICE_B,
        recipientDeviceKeyId: PEER_DEVICE_KEY_B,
        sessionId: `session:${PEER_DEVICE_KEY_B}`,
        handshake: {
          recipientDeviceKeyId: PEER_DEVICE_KEY_B,
          recipientSignedPreKeyId: "signed-pre-key",
          recipientOneTimePreKeyId: null,
          ephemeralPublicKeyBase64Url: "ephemeral",
          mlKemCiphertextBase64Url: "kem",
        },
      },
    ],
    senderDeviceKeyBundle: null,
    frankTagBase64Url: null,
    senderDevices: [SELF_REF],
    receiverDevices: [PEER_REF_A, PEER_REF_B],
    senderOtherEpochDevices: [],
  });
  assert.equal(calls.persists, 1);
  assert.deepEqual(calls.order, ["open", "establish", "establish", "send", "persist"]);
});

test("a send failure propagates as FscpV2FacadeError and never persists", async () => {
  const calls = install({
    send: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.send;
    },
  });

  await assert.rejects(sendV2Message(sendParams()), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.send);
    return true;
  });

  assert.equal(calls.persists, 0);
  assert.deepEqual(calls.order, ["open", "establish", "send"]);
});

test("an establish failure propagates as FscpV2FacadeError before any send", async () => {
  const calls = install({
    establish: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.session;
    },
  });

  await assert.rejects(sendV2Message(sendParams()), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.session);
    return true;
  });

  assert.equal(calls.sends.length, 0);
  assert.equal(calls.persists, 0);
});

test("a later establish failure keeps the sessions established before it", async () => {
  const calls = install({
    establish: (bundleJson, oneTimePreKeyId) => {
      if (readBundleField(bundleJson, "deviceUuid") === PEER_DEVICE_B) {
        throw FSCP_V2_FACADE_ERROR_CODES.session;
      }
      return establishedAnswer(bundleJson, oneTimePreKeyId);
    },
  });

  await assert.rejects(
    sendV2Message(sendParams({ recipients: [RECIPIENT_A, RECIPIENT_B] })),
    (error: unknown) => {
      assert.ok(error instanceof FscpV2FacadeError);
      assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.session);
      return true;
    },
  );
  assert.equal(calls.establishes.length, 2);
  assert.equal(calls.sends.length, 0);

  const wire = await sendV2Message(sendParams({ recipients: [RECIPIENT_A] }));

  assert.equal(wire, "fscp2:test-wire");
  assert.equal(calls.establishes.length, 2);
  assert.equal(sentRequest(calls, 0).recipients[0]?.handshake, null);
});

test("a failed establish is not cached", async () => {
  let attempts = 0;
  const calls = install({
    establish: (bundleJson, oneTimePreKeyId) => {
      attempts += 1;
      if (attempts === 1) throw FSCP_V2_FACADE_ERROR_CODES.session;
      return establishedAnswer(bundleJson, oneTimePreKeyId);
    },
  });

  await assert.rejects(sendV2Message(sendParams({ recipients: [RECIPIENT_A] })));
  await sendV2Message(sendParams({ recipients: [RECIPIENT_A] }));

  assert.equal(calls.establishes.length, 2);
  assert.equal(calls.sends.length, 1);
});

test("different owners do not share cached sessions", async () => {
  const calls = install();

  await sendV2Message(sendParams({ ownerUserUuid: OWNER, recipients: [RECIPIENT_A] }));
  await sendV2Message(
    sendParams({
      ownerUserUuid: OWNER_TWO,
      recipients: [RECIPIENT_A],
      senderDeviceKeyBundle: null,
      senderDevices: [OWNER_TWO_REF],
    }),
  );

  assert.equal(calls.establishes.length, 2);
  assert.equal(sentRequest(calls, 0).senderUserUuid, OWNER);
  assert.equal(sentRequest(calls, 1).senderUserUuid, OWNER_TWO);
});

test("an empty recipient set sends an envelope without directed sessions", async () => {
  const calls = install();

  const wire = await sendV2Message(
    sendParams({ recipients: [], senderDeviceKeyBundle: null }),
  );

  assert.equal(wire, "fscp2:test-wire");
  assert.equal(calls.establishes.length, 0);
  const sent = sentRequest(calls, 0);
  assert.deepEqual(sent.recipients, []);
  assert.equal(sent.senderDeviceUuid, SELF_DEVICE);
  assert.equal(calls.persists, 1);
});

test("an empty owner rejects with invalid-owner before opening the facade", async () => {
  const calls = install();

  await assert.rejects(sendV2Message(sendParams({ ownerUserUuid: "   " })), (error: unknown) => {
    assert.ok(error instanceof FscpFacadeProfileError);
    assert.equal(error.code, "invalid-owner");
    return true;
  });

  assert.equal(calls.opened.length, 0);
  assert.equal(calls.sends.length, 0);
});

test("normalizes the owner for the facade, the request and the session cache", async () => {
  const calls = install();

  await sendV2Message(
    sendParams({ ownerUserUuid: `  ${OWNER.toUpperCase()}  `, recipients: [RECIPIENT_A] }),
  );
  await sendV2Message(sendParams({ ownerUserUuid: OWNER, recipients: [RECIPIENT_A] }));

  assert.deepEqual(calls.opened, [[FSCP_V2_PROFILE_ID, OWNER]]);
  assert.equal(sentRequest(calls, 0).senderUserUuid, OWNER);
  assert.equal(calls.establishes.length, 1);
});

test("fails closed when the sender device cannot be resolved", async () => {
  const calls = install();

  await assert.rejects(
    sendV2Message(
      sendParams({
        senderDeviceKeyBundle: null,
        senderDevices: [SELF_REF, OTHER_SELF_REF],
      }),
    ),
    (error: unknown) => {
      assert.ok(error instanceof FscpV2FacadeError);
      assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.malformed);
      return true;
    },
  );

  assert.equal(calls.establishes.length, 0);
  assert.equal(calls.sends.length, 0);
});

/** One recipient plan on a unique device key id, so every call would establish its own session. */
function uniqueRecipient(index: number): FscpV2SendRecipientPlan {
  const deviceKeyId = `device-key-${index}`;
  return {
    userUuid: PEER,
    deviceUuid: PEER_DEVICE_A,
    deviceKeyId,
    bundle: { ...PEER_BUNDLE_A, deviceKeyId },
    oneTimePreKeyId: null,
  };
}

test("the session cache keeps at most its cap and evicts the least recently used entry", async () => {
  const calls = install();
  const cap = FSCP_V2_SEND_SESSION_CACHE_MAX;
  assert.ok(cap > 0);

  for (let index = 0; index < cap; index += 1) {
    await sendV2Message(sendParams({ recipients: [uniqueRecipient(index)] }));
  }
  assert.equal(calls.establishes.length, cap);

  // Touching the oldest entry makes it the most recent; the second oldest is evicted next.
  await sendV2Message(sendParams({ recipients: [uniqueRecipient(0)] }));
  assert.equal(calls.establishes.length, cap, "the cached entry is reused");
  assert.equal(sentRequest(calls, cap).recipients[0]?.handshake, null);

  await sendV2Message(sendParams({ recipients: [uniqueRecipient(cap)] }));
  assert.equal(calls.establishes.length, cap + 1, "a new entry is established and evicts one");

  await sendV2Message(sendParams({ recipients: [uniqueRecipient(0)] }));
  assert.equal(calls.establishes.length, cap + 1, "the refreshed entry survived eviction");
  assert.equal(sentRequest(calls, cap + 2).recipients[0]?.handshake, null);

  await sendV2Message(sendParams({ recipients: [uniqueRecipient(1)] }));
  assert.equal(calls.establishes.length, cap + 2, "the evicted entry is established again");
  assert.notEqual(sentRequest(calls, cap + 3).recipients[0]?.handshake, null);
});

test("an establish in flight across forgetV2SendSessions is not cached", async () => {
  let attempts = 0;
  let releaseEstablish!: (answer: string) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install({
    establish: (bundleJson, oneTimePreKeyId) => {
      attempts += 1;
      if (attempts === 1) {
        markStarted();
        return new Promise<string>((resolve) => {
          releaseEstablish = resolve;
        });
      }
      return establishedAnswer(bundleJson, oneTimePreKeyId);
    },
  });

  const pending = sendV2Message(sendParams({ recipients: [RECIPIENT_A] }));
  await started;
  forgetV2SendSessions();
  releaseEstablish(establishedAnswer(JSON.stringify(PEER_BUNDLE_A), "otpk-a"));
  await pending;

  await sendV2Message(sendParams({ recipients: [RECIPIENT_A] }));

  assert.equal(calls.establishes.length, 2, "the stale establish did not populate the cache");
  assert.notEqual(sentRequest(calls, 1).recipients[0]?.handshake, null);
});
