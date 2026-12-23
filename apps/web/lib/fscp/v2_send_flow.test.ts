import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  type FscpV2SendAttemptOutcome,
  type FscpV2SendRetryAction,
} from "@flora/client-core/fscp/v2";
import type { FscpWasmGlue, FscpWasmV2Handle } from "@flora/client-core/fscp/wasm";
import type { MsgSentMessageDto } from "../messaging_api";
import type { E2eV2Fetch, UserDevicesV2 } from "../messaging_e2e_v2_api";
import { setFscpV2FacadeHarnessForTests } from "./v2_facade";
import { forgetV2SendSessions } from "./v2_send";
import {
  SEND_V2_MAX_REBUILDS,
  SEND_V2_MAX_TRANSPORT_RETRIES,
  sendV2DmWithRetry,
  type SendV2DmFlowDeps,
  type SendV2DmFlowResult,
} from "./v2_send_flow";
import type { SendV2DmParams } from "./v2_send_message";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OWNER_DEVICE = "33333333-3333-4333-8333-333333333333";
const OWNER_DEVICE_KEY = "44444444-4444-4444-8444-444444444444";
const OWNER_EPOCH = "00000000-0000-4000-8000-000000000001";
const PEER = "22222222-2222-4222-8222-222222222222";
const PEER_DEVICE = "66666666-6666-4666-8666-666666666666";
const PEER_DEVICE_KEY = "77777777-7777-4777-8777-777777777777";
const PEER_EPOCH = "00000000-0000-4000-8000-000000000002";
const CONVERSATION = "88888888-8888-4888-8888-888888888888";
const MESSAGE = "99999999-9999-4999-8999-999999999999";
const MESSAGE_KEY = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const CREATED_AT = "2026-01-02T03:04:05.000Z";
const REBUILT_UUID = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
const REBUILT_AT = "2026-01-02T03:05:06.000Z";
const FUTURE = "2999-01-01T00:00:00.000Z";

const WIRE = "fscp2:test-wire";
const RECIPIENTS_INCOMPLETE = "messaging.e2e.wire.recipients_incomplete";
const PREKEY_LEASE_EXPIRED = "messaging.e2e.wire.prekey_lease_expired";
const MESSAGE_UUID_CONFLICT = "messaging.e2e.wire.message_uuid_conflict";
const UNSUPPORTED_SUITE = "messaging.e2e.wire.unsupported_suite";

const ENVELOPE_BUNDLE = {
  userUuid: OWNER,
  deviceUuid: OWNER_DEVICE,
  deviceKeyId: OWNER_DEVICE_KEY,
  keyEpochId: OWNER_EPOCH,
  oneTimePreKeys: [],
};

const OWN_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: OWNER_EPOCH,
  devices: [{ deviceUuid: OWNER_DEVICE, deviceKeyId: OWNER_DEVICE_KEY }],
};
const PEER_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: PEER_EPOCH,
  devices: [{ deviceUuid: PEER_DEVICE, deviceKeyId: PEER_DEVICE_KEY }],
};

const SENT: MsgSentMessageDto = {
  messageUuid: MESSAGE,
  createdAt: CREATED_AT,
  encryptedForMe: "fscp2:for-me",
};

function dmParams(overrides: Partial<SendV2DmParams> = {}): SendV2DmParams {
  return {
    ownerUserUuid: OWNER,
    conversationUuid: CONVERSATION,
    messageUuid: MESSAGE,
    messageKeyId: MESSAGE_KEY,
    createdAt: CREATED_AT,
    plaintext: { body: "hello" },
    recipientUserUuid: PEER,
    frankTagBase64Url: null,
    ...overrides,
  };
}

// ── fake kernel (wasm handle) ────────────────────────────────────────────────

/** One `retry_pending_send` call as the flow reported it. */
type KernelCall = Readonly<{
  messageUuid: string;
  outcome: FscpV2SendAttemptOutcome;
  regeneratedMessageUuid: string;
}>;

/** Everything the fake handle and the fake API recorded, asserted per test. */
type Log = {
  kernel: KernelCall[];
  order: string[];
  persists: number;
  sends: string[];
  deviceLists: string[];
};

type FakeOptions = Readonly<{
  /** Envelope copy `device_bundle` answers; a test can drop a field to fail the bundle check. */
  deviceBundle?: () => Record<string, unknown>;
  /** Wire `send_dm` returns; the composition's persisted wire. */
  sendDm?: () => string;
  /** Kernel decision per reported outcome; absent means the kernel must not be called. */
  retry?: (call: KernelCall) => FscpV2SendRetryAction;
}>;

function freshLog(): Log {
  return { kernel: [], order: [], persists: 0, sends: [], deviceLists: [] };
}

function establishedAnswer(bundleJson: string, oneTimePreKeyId: string | null): string {
  const bundle: unknown = JSON.parse(bundleJson);
  const deviceKeyId =
    typeof bundle === "object" && bundle !== null
      ? (bundle as Record<string, unknown>).deviceKeyId
      : undefined;
  return JSON.stringify({
    sessionId: `session:${String(deviceKeyId)}`,
    handshake: {
      recipientDeviceKeyId: deviceKeyId,
      recipientSignedPreKeyId: "signed-pre-key",
      recipientOneTimePreKeyId: oneTimePreKeyId,
      ephemeralPublicKeyBase64Url: "ephemeral",
      mlKemCiphertextBase64Url: "kem",
    },
  });
}

/** A fake `FscpV2Handle` class with the static `open` the durable facade drives. */
function makeV2Class(log: Log, options: FakeOptions): FscpWasmGlue["FscpV2Handle"] {
  class FakeV2Handle implements FscpWasmV2Handle {
    constructor(_ownerUserUuid: string) {}

    static async open(_profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return true;
    }

    async persist(): Promise<void> {
      log.order.push("persist");
      log.persists += 1;
    }

    ensure_material(_specJson: string): string {
      throw new Error("ensure_material must not be called by the send flow");
    }

    device_bundle(): string {
      log.order.push("bundle");
      return JSON.stringify(options.deviceBundle?.() ?? ENVELOPE_BUNDLE);
    }

    pending_device_bundle(): string {
      throw new Error("pending_device_bundle must not be called by the send flow");
    }

    active_device_bundle(): string {
      throw new Error("active_device_bundle must not be called by the send flow");
    }

    apply_d2d_envelope(): string {
      throw new Error("apply_d2d_envelope must not be called by the send flow");
    }

    async establish_outbound(
      bundleJson: string,
      oneTimePreKeyId?: string | null,
    ): Promise<string> {
      log.order.push("establish");
      return establishedAnswer(bundleJson, oneTimePreKeyId ?? null);
    }

    async establish_inbound(_requestJson: string): Promise<string> {
      throw new Error("establish_inbound must not be called by the send flow");
    }

    async send_dm(requestJson: string): Promise<string> {
      log.sends.push(requestJson);
      log.order.push("send");
      return options.sendDm?.() ?? WIRE;
    }

    async receive_dm(_requestJson: string): Promise<string> {
      throw new Error("receive_dm must not be called by the send flow");
    }

    async receive_dm_checked(requestJson: string): Promise<string> {
      return this.receive_dm(requestJson);
    }

    async receive_dm_preview(requestJson: string): Promise<string> {
      return this.receive_dm(requestJson);
    }

    async retry_pending_send(
      messageUuid: string,
      outcome: FscpV2SendAttemptOutcome,
      regeneratedMessageUuid: string,
    ): Promise<string> {
      const call: KernelCall = { messageUuid, outcome, regeneratedMessageUuid };
      log.kernel.push(call);
      log.order.push(`retry:${outcome}`);
      const decision = options.retry;
      if (decision === undefined) {
        throw new Error("retry_pending_send must not be called by this test");
      }
      return JSON.stringify(decision(call));
    }

    async bootstrap_epoch(_requestJson: string): Promise<string> {
      throw new Error("bootstrap_epoch must not be called by the send flow");
    }

    async bootstrap_discard(): Promise<void> {
      throw new Error("bootstrap_discard must not be called by the send flow");
    }

    async restore_key_backup(_requestJson: string): Promise<string> {
      throw new Error("restore_key_backup must not be called by the send flow");
    }

    async rotate_key_backup_passphrase(_requestJson: string): Promise<string> {
      throw new Error("rotate_key_backup_passphrase must not be called by the send flow");
    }

    async own_plaintext(): Promise<string | null> {
      throw new Error("own_plaintext must not be called by the send flow");
    }

    async own_plaintext_for_wire(): Promise<string | null> {
      throw new Error("own_plaintext_for_wire must not be called by the send flow");
    }

    approve_device(): string {
      throw new Error("approve_device must not be called by the send flow");
    }

    sign_device_proof(): string {
      throw new Error("sign_device_proof must not be called by the send flow");
    }

    async prepare_d2d_target(): Promise<string> {
      throw new Error("prepare_d2d_target must not be called by the send flow");
    }

    async send_d2d_recovery(): Promise<string> {
      throw new Error("send_d2d_recovery must not be called by the send flow");
    }

    free(): void {}
  }
  return FakeV2Handle;
}

/** Fail a call into a v1 glue entry; the v2 wrapper never touches these. */
function unused(): never {
  throw new Error("a v1 glue entry was called from a v2 test");
}

/** Minimal `FscpWasmGlue` exposing only the v2 handle class the facade reads. */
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
function install(options: FakeOptions = {}): Log {
  const log = freshLog();
  forgetV2SendSessions();
  const glue = makeGlue(makeV2Class(log, options));
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });
  return log;
}

// ── fake API (device lists and the pre-key lease) ───────────────────────────

const USER_DEVICES_RE = /^\/api\/messaging\/e2e\/users\/([^/]+)\/devices$/;
const PRE_KEY_RE = /^\/api\/messaging\/e2e\/epochs\/([^/]+)\/devices\/([^/]+)\/pre-key$/;

function matchOrThrow(pattern: RegExp, path: string): RegExpExecArray {
  const match = pattern.exec(path);
  if (match === null) throw new Error(`test API: unexpected path ${path}`);
  return match;
}

function group(match: RegExpExecArray, index: number): string {
  const value = match[index];
  if (value === undefined) throw new Error(`test API: no path group ${index}`);
  return decodeURIComponent(value);
}

/**
 * A fake HTTP seam answering the owner/peer device lists and the pre-key lease. A list source may
 * throw, which is how a test fails the composition itself rather than the upload.
 */
function makeApi(
  config: Readonly<{ own?: () => UserDevicesV2; peer?: () => UserDevicesV2 }>,
  log: Log,
): E2eV2Fetch {
  const primaryEpochs = new Map<string, string | null>();
  return async (urlOrPath, init) => {
    const path = urlOrPath;

    if (USER_DEVICES_RE.test(path)) {
      const userUuid = group(matchOrThrow(USER_DEVICES_RE, path), 1);
      log.deviceLists.push(userUuid);
      const answer =
        userUuid === OWNER
          ? (config.own ?? (() => OWN_DEVICES))()
          : (config.peer ?? (() => PEER_DEVICES))();
      primaryEpochs.set(userUuid, answer.primaryKeyEpochId);
      return Response.json(answer, { status: 200 });
    }

    const preKey = matchOrThrow(PRE_KEY_RE, path);
    const body = JSON.parse(String(init?.body ?? "")) as Record<string, unknown>;
    const recipientUserUuid = String(body.recipientUserUuid);
    const recipientEpoch = primaryEpochs.get(recipientUserUuid);
    return Response.json(
      {
        deviceKeyBundle: {
          userUuid: recipientUserUuid,
          deviceUuid: body.recipientDeviceUuid,
          deviceKeyId: body.recipientDeviceKeyId,
          keyEpochId: recipientEpoch ?? PEER_EPOCH,
        },
        lease: {
          leaseId: `lease-${String(body.recipientDeviceUuid)}`,
          reservedByDeviceUuid: group(preKey, 2),
          expiresAt: FUTURE,
          preKeyId: `otpk-${String(body.recipientDeviceUuid)}`,
        },
      },
      { status: 200 },
    );
  };
}

// ── small helpers ───────────────────────────────────────────────────────────

/** Sequential `newUuid` so a test can name the fresh ids the flow generated. */
function uuidSource(): () => string {
  let next = 0;
  return () => {
    next += 1;
    return `generated-${next}`;
  };
}

/** The `messageUuid`/`messageKeyId`/`createdAt` of one `send_dm` request. */
function sentIds(log: Log, index: number): {
  messageUuid: string;
  messageKeyId: string;
  createdAt: string;
} {
  const raw = log.sends[index];
  if (raw === undefined) throw new Error(`no send recorded at index ${index}`);
  const record = JSON.parse(raw) as Record<string, unknown>;
  return {
    messageUuid: String(record.messageUuid),
    messageKeyId: String(record.messageKeyId),
    createdAt: String(record.createdAt),
  };
}

/** The flow deps of one test: a transport stub plus the optional clock/id/sleep seams. */
function flowDeps(
  log: Log,
  overrides: Partial<SendV2DmFlowDeps> = {},
): SendV2DmFlowDeps {
  return {
    fetchImpl: makeApi({}, log),
    sendWire: async () => SENT,
    newUuid: uuidSource(),
    nowIso: () => REBUILT_AT,
    ...overrides,
  };
}

/** A transport that records every wire and answers the fixed sent DTO. */
function recordingTransport(wires: string[]): SendV2DmFlowDeps["sendWire"] {
  return async (wire) => {
    wires.push(wire);
    return SENT;
  };
}

const CLEAR_STORED = (call: KernelCall): FscpV2SendRetryAction => ({
  action: "clearStored",
  messageUuid: call.messageUuid,
  newMessageUuid: null,
  wire: null,
  code: null,
});

// ── upload outcomes ─────────────────────────────────────────────────────────

test("an acked wire clears the outbox record and returns the sent message", async () => {
  const log = install({ retry: CLEAR_STORED });
  const wires: string[] = [];

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, { sendWire: recordingTransport(wires) }),
  );

  assert.deepEqual(result, { kind: "sent", sent: SENT });
  assert.deepEqual(wires, [WIRE]);
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["acked"],
  );
  assert.equal(log.kernel[0]?.messageUuid, MESSAGE);
  assert.equal(log.kernel[0]?.regeneratedMessageUuid, "generated-1");
  assert.equal(log.sends.length, 1);
  assert.equal(log.persists, 2);
  assert.deepEqual(log.order.slice(-2), ["retry:acked", "persist"]);
});

test("a transport failure resends the stored wire byte-for-byte without re-signing", async () => {
  const log = install({
    retry: (call) =>
      call.outcome === "transportFailure"
        ? {
            action: "retryPersistedWire",
            messageUuid: call.messageUuid,
            newMessageUuid: null,
            wire: WIRE,
            code: null,
          }
        : CLEAR_STORED(call),
  });
  const wires: string[] = [];
  let attempts = 0;

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async (wire) => {
        wires.push(wire);
        attempts += 1;
        if (attempts === 1) throw new TypeError("network down");
        return SENT;
      },
      sleep: async () => undefined,
    }),
  );

  assert.deepEqual(result, { kind: "sent", sent: SENT });
  assert.deepEqual(wires, [WIRE, WIRE]);
  assert.equal(log.sends.length, 1, "the resend must not rebuild or re-sign the envelope");
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["transportFailure", "acked"],
  );
  assert.ok(
    log.order.indexOf("retry:transportFailure") < log.order.lastIndexOf("persist"),
    "the retry decision is persisted before the resend finishes",
  );
  assert.equal(log.persists, 3);
});

test("exhausted transport retries keep the stored wire as pending with a doubling backoff", async () => {
  const log = install({
    retry: (call) => ({
      action: "retryPersistedWire",
      messageUuid: call.messageUuid,
      newMessageUuid: null,
      wire: WIRE,
      code: null,
    }),
  });
  const wires: string[] = [];
  const sleeps: number[] = [];

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async (wire) => {
        wires.push(wire);
        throw new TypeError("network down");
      },
      sleep: async (ms) => {
        sleeps.push(ms);
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "pending",
    messageUuid: MESSAGE,
    wire: WIRE,
    createdAt: CREATED_AT,
  });
  assert.equal(wires.length, SEND_V2_MAX_TRANSPORT_RETRIES + 1);
  assert.deepEqual(sleeps, [300, 600]);
  assert.equal(log.kernel.length, SEND_V2_MAX_TRANSPORT_RETRIES + 1);
  assert.ok(log.kernel.every((call) => call.outcome === "transportFailure"));
  assert.ok(log.kernel.every((call) => call.messageUuid === MESSAGE));
});

test("a transport failure the kernel refuses to retry returns the last wire as pending", async () => {
  const log = install({
    retry: (call) => ({
      action: "fail",
      messageUuid: call.messageUuid,
      newMessageUuid: null,
      wire: null,
      code: "envelope_rejected",
    }),
  });
  const wires: string[] = [];
  const sleeps: number[] = [];

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async (wire) => {
        wires.push(wire);
        throw new TypeError("network down");
      },
      sleep: async (ms) => {
        sleeps.push(ms);
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "pending",
    messageUuid: MESSAGE,
    wire: WIRE,
    createdAt: CREATED_AT,
  });
  assert.deepEqual(wires, [WIRE]);
  assert.deepEqual(sleeps, []);
});

// ── stale recipient set ─────────────────────────────────────────────────────

test("recipients_incomplete rebuilds the composition under a fresh messageUuid", async () => {
  const log = install({
    retry: (call) =>
      call.outcome === "recipientsIncomplete"
        ? {
            action: "rebuild",
            messageUuid: call.messageUuid,
            newMessageUuid: REBUILT_UUID,
            wire: null,
            code: null,
          }
        : CLEAR_STORED(call),
  });
  let attempts = 0;

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        attempts += 1;
        if (attempts === 1) {
          throw new ApiRequestError(409, "stale recipients", RECIPIENTS_INCOMPLETE);
        }
        return SENT;
      },
    }),
  );

  assert.deepEqual(result, { kind: "sent", sent: SENT });
  assert.equal(log.sends.length, 2);
  assert.deepEqual(sentIds(log, 0), {
    messageUuid: MESSAGE,
    messageKeyId: MESSAGE_KEY,
    createdAt: CREATED_AT,
  });
  assert.deepEqual(sentIds(log, 1), {
    messageUuid: REBUILT_UUID,
    messageKeyId: "generated-2",
    createdAt: REBUILT_AT,
  });
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["recipientsIncomplete", "acked"],
  );
  assert.equal(log.kernel[0]?.regeneratedMessageUuid, "generated-1");
  assert.equal(log.kernel[1]?.messageUuid, REBUILT_UUID);
});

test("prekey_lease_expired rebuilds the composition the same way", async () => {
  const log = install({
    retry: (call) =>
      call.outcome === "recipientsIncomplete"
        ? {
            action: "rebuild",
            messageUuid: call.messageUuid,
            newMessageUuid: REBUILT_UUID,
            wire: null,
            code: null,
          }
        : CLEAR_STORED(call),
  });
  let attempts = 0;

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        attempts += 1;
        if (attempts === 1) {
          throw new ApiRequestError(400, "lease expired", PREKEY_LEASE_EXPIRED);
        }
        return SENT;
      },
    }),
  );

  assert.deepEqual(result, { kind: "sent", sent: SENT });
  assert.equal(sentIds(log, 1).messageUuid, REBUILT_UUID);
  assert.equal(sentIds(log, 1).messageKeyId, "generated-2");
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["recipientsIncomplete", "acked"],
  );
});

test("an exhausted rebuild budget rejects with the server verdict", async () => {
  const log = install({
    retry: (call) => ({
      action: "rebuild",
      messageUuid: call.messageUuid,
      newMessageUuid: `rebuilt-${call.regeneratedMessageUuid}`,
      wire: null,
      code: null,
    }),
  });

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        throw new ApiRequestError(409, "stale recipients", RECIPIENTS_INCOMPLETE);
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: RECIPIENTS_INCOMPLETE,
    status: 409,
    message: "stale recipients",
  });
  assert.equal(log.sends.length, SEND_V2_MAX_REBUILDS + 1);
  assert.equal(log.kernel.length, SEND_V2_MAX_REBUILDS + 1);
  assert.ok(log.kernel.every((call) => call.outcome === "recipientsIncomplete"));
});

// ── other server verdicts ───────────────────────────────────────────────────

test("message_uuid_conflict reports the conflict outcome and rejects", async () => {
  const log = install({
    retry: (call) => ({
      action: "fail",
      messageUuid: call.messageUuid,
      newMessageUuid: null,
      wire: null,
      code: "message_uuid_conflict",
    }),
  });

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        throw new ApiRequestError(409, "stored with other bytes", MESSAGE_UUID_CONFLICT);
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: MESSAGE_UUID_CONFLICT,
    status: 409,
    message: "stored with other bytes",
  });
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["messageUuidConflict"],
  );
  assert.equal(log.sends.length, 1);
});

test("an unsupported suite clears the stored wire before the caller falls back", async () => {
  const log = install({
    retry: (call) => CLEAR_STORED(call),
  });

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        throw new ApiRequestError(400, "v1 only", UNSUPPORTED_SUITE);
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: UNSUPPORTED_SUITE,
    status: 400,
    message: "v1 only",
  });
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["acked"],
    "a record that can never be retried as v2 must not survive the fallback",
  );
  assert.equal(log.sends.length, 1);
});

test("any other API rejection reports the rejected outcome and keeps the server code", async () => {
  const log = install({
    retry: (call) => ({
      action: "fail",
      messageUuid: call.messageUuid,
      newMessageUuid: null,
      wire: null,
      code: "envelope_rejected",
    }),
  });

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        throw new ApiRequestError(400, "bad envelope", "messaging.e2e.wire.malformed_envelope");
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: "messaging.e2e.wire.malformed_envelope",
    status: 400,
    message: "bad envelope",
  });
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["rejected"],
  );
});

test("a server rejection without a code falls back to the rejected code", async () => {
  const log = install({
    retry: (call) => ({
      action: "fail",
      messageUuid: call.messageUuid,
      newMessageUuid: null,
      wire: null,
      code: "envelope_rejected",
    }),
  });

  const result: SendV2DmFlowResult = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      sendWire: async () => {
        throw new ApiRequestError(503, "unavailable");
      },
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: "rejected",
    status: 503,
    message: "unavailable",
  });
});

// ── composition failures ────────────────────────────────────────────────────

test("a facade bundle failure rejects as fscp.v2.bundle without touching the transport", async () => {
  const log = install({
    deviceBundle: () => ({ deviceUuid: OWNER_DEVICE, keyEpochId: OWNER_EPOCH }),
  });
  const wires: string[] = [];

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, { sendWire: recordingTransport(wires) }),
  );

  assert.equal(result.kind, "rejected");
  if (result.kind === "rejected") {
    assert.equal(result.code, "fscp.v2.bundle");
    assert.equal(result.status, 0);
    assert.match(result.message, /deviceKeyId/);
  }
  assert.deepEqual(wires, []);
  assert.deepEqual(log.kernel, []);
  assert.equal(log.sends.length, 0);
  assert.deepEqual(log.deviceLists, []);
});

test("a stale recipient set during composition rebuilds without a kernel call", async () => {
  const log = install({ retry: CLEAR_STORED });
  let peerReads = 0;

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      fetchImpl: makeApi(
        {
          peer: () => {
            peerReads += 1;
            if (peerReads === 1) {
              throw new ApiRequestError(409, "stale recipients", RECIPIENTS_INCOMPLETE);
            }
            return PEER_DEVICES;
          },
        },
        log,
      ),
    }),
  );

  assert.deepEqual(result, { kind: "sent", sent: SENT });
  assert.equal(log.sends.length, 1);
  assert.deepEqual(sentIds(log, 0), {
    messageUuid: "generated-1",
    messageKeyId: "generated-2",
    createdAt: REBUILT_AT,
  });
  assert.equal(
    log.deviceLists.filter((userUuid) => userUuid === PEER).length,
    2,
    "the stale composition re-read the peer devices",
  );
  assert.deepEqual(
    log.kernel.map((call) => call.outcome),
    ["acked"],
  );
});

test("an API failure during composition rejects with the server code and no kernel call", async () => {
  const log = install();

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      fetchImpl: makeApi(
        {
          own: () => {
            throw new ApiRequestError(500, "owner read failed", "internal");
          },
        },
        log,
      ),
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: "internal",
    status: 500,
    message: "owner read failed",
  });
  assert.deepEqual(log.kernel, []);
  assert.equal(log.sends.length, 0);
});

test("an unclassified composition failure rejects as unknown", async () => {
  const log = install();

  const result = await sendV2DmWithRetry(
    dmParams(),
    flowDeps(log, {
      fetchImpl: makeApi(
        {
          own: () => {
            throw new Error("boom");
          },
        },
        log,
      ),
    }),
  );

  assert.deepEqual(result, {
    kind: "rejected",
    code: "unknown",
    status: 0,
    message: "boom",
  });
  assert.deepEqual(log.kernel, []);
});

test("a facade send failure reverses onto the fscp.v2 namespace without a kernel call", async () => {
  const log = install({
    sendDm: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.send;
    },
  });

  const result = await sendV2DmWithRetry(dmParams(), flowDeps(log));

  assert.equal(result.kind, "rejected");
  if (result.kind === "rejected") {
    assert.equal(result.code, "fscp.v2.send");
    assert.equal(result.status, 0);
    assert.ok(result.message.length > 0);
  }
  assert.deepEqual(log.kernel, []);
  assert.equal(log.persists, 0);
  assert.equal(log.sends.length, 1);
});
