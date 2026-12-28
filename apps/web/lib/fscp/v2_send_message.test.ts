import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2DeviceRef,
} from "@flora/client-core/fscp/v2";
import type { FscpWasmGlue, FscpWasmV2Handle } from "@flora/client-core/fscp/wasm";
import type { E2eV2Fetch, UserDevicesV2 } from "../messaging_e2e_v2_api.js";
import { FSCP_V2_PROFILE_ID, setFscpV2FacadeHarnessForTests } from "./v2_facade.js";
import { forgetV2SendSessions } from "./v2_send.js";
import { sendV2Dm, type SendV2DmParams } from "./v2_send_message.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const OWNER_DEVICE = "22222222-2222-4222-8222-222222222222";
const OWNER_DEVICE_KEY = "22222222-2222-4222-8222-222222222221";
const OWNER_OTHER_DEVICE = "33333333-3333-4333-8333-333333333333";
const OWNER_OTHER_DEVICE_KEY = "33333333-3333-4333-8333-333333333331";
const OWNER_EPOCH = "44444444-4444-4444-8444-444444444444";
const PEER = "55555555-5555-4555-8555-555555555555";
const PEER_DEVICE = "66666666-6666-4666-8666-666666666666";
const PEER_DEVICE_KEY = "66666666-6666-4666-8666-666666666661";
const PEER_EPOCH = "77777777-7777-4777-8777-777777777777";
/** A peer device whose UUID sorts before every owner device, so the user-major sort is observable. */
const PEER_LOW_DEVICE = "00000000-0000-4000-8000-000000000000";
const PEER_LOW_DEVICE_KEY = "00000000-0000-4000-8000-000000000001";

const CONVERSATION = "88888888-8888-4888-8888-888888888888";
const MESSAGE = "99999999-9999-4999-8999-999999999999";
const MESSAGE_KEY = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const CREATED_AT = "2026-01-02T03:04:05.000Z";
const FUTURE = "2999-01-01T00:00:00.000Z";

const OWNER_REF: FscpV2DeviceRef = {
  userUuid: OWNER,
  deviceUuid: OWNER_DEVICE,
  deviceKeyId: OWNER_DEVICE_KEY,
};
const OWNER_OTHER_REF: FscpV2DeviceRef = {
  userUuid: OWNER,
  deviceUuid: OWNER_OTHER_DEVICE,
  deviceKeyId: OWNER_OTHER_DEVICE_KEY,
};
const PEER_REF: FscpV2DeviceRef = {
  userUuid: PEER,
  deviceUuid: PEER_DEVICE,
  deviceKeyId: PEER_DEVICE_KEY,
};
const PEER_LOW_REF: FscpV2DeviceRef = {
  userUuid: PEER,
  deviceUuid: PEER_LOW_DEVICE,
  deviceKeyId: PEER_LOW_DEVICE_KEY,
};

/** The §3.3 envelope copy the fake facade hands out as `senderDeviceKeyBundle`. */
const ENVELOPE_BUNDLE: Record<string, unknown> = {
  userUuid: OWNER,
  deviceUuid: OWNER_DEVICE,
  deviceKeyId: OWNER_DEVICE_KEY,
  keyEpochId: OWNER_EPOCH,
  oneTimePreKeys: [],
};

const OWN_DEVICE_ENTRY = { deviceUuid: OWNER_DEVICE, deviceKeyId: OWNER_DEVICE_KEY };
const OWN_OTHER_ENTRY = { deviceUuid: OWNER_OTHER_DEVICE, deviceKeyId: OWNER_OTHER_DEVICE_KEY };

const OWN_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: OWNER_EPOCH,
  devices: [OWN_DEVICE_ENTRY],
};
const OWN_TWO_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: OWNER_EPOCH,
  devices: [OWN_DEVICE_ENTRY, OWN_OTHER_ENTRY],
};
const PEER_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: PEER_EPOCH,
  devices: [{ deviceUuid: PEER_DEVICE, deviceKeyId: PEER_DEVICE_KEY }],
};
const PEER_TWO_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: PEER_EPOCH,
  devices: [
    { deviceUuid: PEER_DEVICE, deviceKeyId: PEER_DEVICE_KEY },
    { deviceUuid: PEER_LOW_DEVICE, deviceKeyId: PEER_LOW_DEVICE_KEY },
  ],
};

function dmParams(overrides: Partial<SendV2DmParams> = {}): SendV2DmParams {
  return {
    ownerUserUuid: OWNER,
    conversationUuid: CONVERSATION,
    messageUuid: MESSAGE,
    messageKeyId: MESSAGE_KEY,
    createdAt: CREATED_AT,
    // The chat builders still emit the v1 root; the v2 boundary upgrades it to §6.2.
    plaintext: {
      type: "blocks",
      version: 1,
      blocks: [{ kind: "text", body: "hello" }],
      clientCreatedAt: CREATED_AT,
    },
    recipientUserUuid: PEER,
    frankTagBase64Url: null,
    ...overrides,
  };
}

/** Everything the fake API was asked for, so the request path and body can be asserted. */
type ApiLog = {
  deviceLists: string[];
  leases: Array<Readonly<{ path: string; body: Record<string, unknown> }>>;
  bundleReads?: string[];
};

const USER_DEVICES_RE = /^\/api\/messaging\/e2e\/users\/([^/]+)\/devices$/;
const PUBLISHED_BUNDLE_RE =
  /^\/api\/messaging\/e2e\/users\/([^/]+)\/devices\/([^/]+)\/bundle$/;
const PRE_KEY_RE = /^\/api\/messaging\/e2e\/epochs\/([^/]+)\/devices\/([^/]+)\/pre-key$/;

function jsonResponse(body: unknown): Response {
  return Response.json(body, { status: 200 });
}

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
 * A fake HTTP seam answering the three v2 routes: the owner/peer device lists and the pre-key
 * lease. The recipient epoch is remembered from its device list, and the lease response echoes the
 * requested recipient and reserves the requesting device, as a faithful server would, so
 * `prepareV2SendRecipients` sees a consistent issuance.
 */
function makeApi(
  config: Readonly<{
    own: UserDevicesV2 | (() => Promise<UserDevicesV2>);
    peer: UserDevicesV2;
    /**
     * Optional lease failure: returning an error makes the fake answer throw it, so a test can
     * abort the self-copy prepare after the peer prepare already leased.
     */
    leaseError?: (body: Record<string, unknown>) => Error | null;
    /** Optional answer of the published-bundle fallback route; an `Error` is thrown. */
    publishedBundle?: (params: {
      userUuid: string;
      deviceUuid: string;
    }) => Record<string, unknown> | Error;
  }>,
  log: ApiLog,
): E2eV2Fetch {
  const primaryEpochs = new Map<string, string | null>();
  return async (urlOrPath, init) => {
    const path = urlOrPath;

    if (USER_DEVICES_RE.test(path)) {
      const userUuid = group(matchOrThrow(USER_DEVICES_RE, path), 1);
      log.deviceLists.push(userUuid);
      let answer: UserDevicesV2;
      if (userUuid === OWNER) {
        answer = typeof config.own === "function" ? await config.own() : config.own;
      } else {
        answer = config.peer;
      }
      const primary = answer.primaryKeyEpochId;
      primaryEpochs.set(userUuid, primary === null ? null : primary.trim().toLowerCase());
      return jsonResponse(answer);
    }

    if (PUBLISHED_BUNDLE_RE.test(path)) {
      const bundleMatch = matchOrThrow(PUBLISHED_BUNDLE_RE, path);
      const userUuid = group(bundleMatch, 1);
      const deviceUuid = group(bundleMatch, 2);
      log.bundleReads?.push(`${userUuid}/${deviceUuid}`);
      const answer = config.publishedBundle?.({ userUuid, deviceUuid });
      if (answer === undefined) {
        throw new Error(`test API: no published bundle for ${deviceUuid}`);
      }
      if (answer instanceof Error) throw answer;
      return jsonResponse(answer);
    }

    const preKey = matchOrThrow(PRE_KEY_RE, path);
    const body = JSON.parse(String(init?.body ?? "")) as Record<string, unknown>;
    log.leases.push({ path, body });
    const failure = config.leaseError?.(body) ?? null;
    if (failure !== null) throw failure;
    return jsonResponse({
      deviceKeyBundle: {
        userUuid: body.recipientUserUuid,
        deviceUuid: body.recipientDeviceUuid,
        deviceKeyId: body.recipientDeviceKeyId,
        keyEpochId: primaryEpochs.get(String(body.recipientUserUuid)) ?? PEER_EPOCH,
      },
      lease: {
        leaseId: `lease-${String(body.recipientDeviceUuid)}`,
        reservedByDeviceUuid: group(preKey, 2),
        expiresAt: FUTURE,
        preKeyId: `otpk-${String(body.recipientDeviceUuid)}`,
      },
    });
  };
}

/** Calls the fake handle records, asserted per test. */
type FakeCalls = {
  opened: Array<readonly [profileId: string, ownerUserUuid: string]>;
  establishes: string[];
  sends: string[];
  persists: number;
  order: string[];
};

type FakeOptions = Readonly<{
  deviceBundle?: () => string;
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
 * involved. `device_bundle` answers the fake envelope copy unless the test overrides it.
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
      throw new Error("ensure_material must not be called by sendV2Dm");
    }

    device_bundle(): string {
      calls.order.push("bundle");
      return options.deviceBundle ? options.deviceBundle() : JSON.stringify(ENVELOPE_BUNDLE);
    }

    pending_device_bundle(): string {
      throw new Error("pending_device_bundle must not be called by sendV2Dm");
    }

    active_device_bundle(): string {
      throw new Error("active_device_bundle must not be called by sendV2Dm");
    }

    apply_d2d_envelope(): string {
      throw new Error("apply_d2d_envelope must not be called by sendV2Dm");
    }

    async establish_outbound(
      bundleJson: string,
      oneTimePreKeyId?: string | null,
    ): Promise<string> {
      const leaseId = oneTimePreKeyId ?? null;
      calls.establishes.push(bundleJson);
      calls.order.push("establish");
      return establishedAnswer(bundleJson, leaseId);
    }

    async establish_inbound(_requestJson: string): Promise<string> {
      throw new Error("establish_inbound must not be called by sendV2Dm");
    }

    async send_dm(requestJson: string): Promise<string> {
      calls.sends.push(requestJson);
      calls.order.push("send");
      return "fscp2:test-wire";
    }

    async receive_dm(_requestJson: string): Promise<string> {
      throw new Error("receive_dm must not be called by sendV2Dm");
    }

    async receive_dm_checked(requestJson: string): Promise<string> {
      return this.receive_dm(requestJson);
    }

    async receive_dm_preview(requestJson: string): Promise<string> {
      return this.receive_dm(requestJson);
    }

    async retry_pending_send(): Promise<string> {
      throw new Error("retry_pending_send must not be called by sendV2Dm");
    }

    async bootstrap_epoch(_requestJson: string): Promise<string> {
      throw new Error("bootstrap_epoch must not be called by sendV2Dm");
    }

    async bootstrap_discard(): Promise<void> {
      throw new Error("bootstrap_discard must not be called by sendV2Dm");
    }

    async restore_key_backup(_requestJson: string): Promise<string> {
      throw new Error("restore_key_backup must not be called by sendV2Dm");
    }

    async rotate_key_backup_passphrase(_requestJson: string): Promise<string> {
      throw new Error("rotate_key_backup_passphrase must not be called by sendV2Dm");
    }

    async own_plaintext(): Promise<string | null> {
      throw new Error("own_plaintext must not be called by sendV2Dm");
    }

    async own_plaintext_for_wire(): Promise<string | null> {
      throw new Error("own_plaintext_for_wire must not be called by sendV2Dm");
    }

    approve_device(): string {
      throw new Error("approve_device must not be called by sendV2Dm");
    }

    sign_device_proof(): string {
      throw new Error("sign_device_proof must not be called by sendV2Dm");
    }

    async prepare_d2d_target(): Promise<string> {
      throw new Error("prepare_d2d_target must not be called by sendV2Dm");
    }

    async send_d2d_recovery(): Promise<string> {
      throw new Error("send_d2d_recovery must not be called by sendV2Dm");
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

function isBundleError(error: unknown): boolean {
  assert.ok(error instanceof FscpV2FacadeError);
  assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.bundle);
  return true;
}

// ── success ──────────────────────────────────────────────────────────────────

test("one call leases, establishes, signs and persists exactly one peer send", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  const wire = await sendV2Dm(dmParams(), {
    fetchImpl: makeApi({ own: OWN_DEVICES, peer: PEER_DEVICES }, log),
  });

  assert.equal(wire, "fscp2:test-wire");
  assert.deepEqual(log.deviceLists, [OWNER, PEER]);
  assert.equal(log.leases.length, 1);
  assert.equal(calls.establishes.length, 1);
  assert.equal(calls.sends.length, 1);
  assert.equal(calls.persists, 1);
  assert.deepEqual(calls.opened, [[FSCP_V2_PROFILE_ID, OWNER]]);

  const lease = log.leases[0];
  assert.ok(lease);
  assert.equal(
    lease.path,
    `/api/messaging/e2e/epochs/${OWNER_EPOCH}/devices/${OWNER_DEVICE}/pre-key`,
  );
  assert.deepEqual(
    { ...lease.body, idempotencyKey: "idem" },
    {
      recipientUserUuid: PEER,
      recipientDeviceUuid: PEER_DEVICE,
      recipientDeviceKeyId: PEER_DEVICE_KEY,
      idempotencyKey: "idem",
    },
  );
  assert.ok(String(lease.body.idempotencyKey).length > 0);

  const sent = sentRequest(calls, 0);
  assert.equal(sent.conversationUuid, CONVERSATION);
  assert.equal(sent.keyEpochId, OWNER_EPOCH);
  assert.equal(sent.senderUserUuid, OWNER);
  assert.equal(sent.senderDeviceUuid, OWNER_DEVICE);
  assert.equal(sent.messageUuid, MESSAGE);
  assert.equal(sent.messageKeyId, MESSAGE_KEY);
  assert.equal(sent.createdAt, CREATED_AT);
  assert.deepEqual(sent.plaintext, {
    type: "blocks",
    version: 2,
    blocks: [{ kind: "text", body: "hello" }],
    clientCreatedAt: CREATED_AT,
    frankingKeyBase64Url: null,
  });
  assert.equal(sent.recipients.length, 1);
  assert.equal(sent.recipients[0]?.userUuid, PEER);
  assert.equal(sent.recipients[0]?.deviceUuid, PEER_DEVICE);
  assert.equal(sent.recipients[0]?.recipientDeviceKeyId, PEER_DEVICE_KEY);
  assert.notEqual(sent.recipients[0]?.handshake, null);
  assert.deepEqual(sent.senderDeviceKeyBundle, ENVELOPE_BUNDLE);
  assert.equal(sent.frankTagBase64Url, null);
  assert.deepEqual(sent.senderDevices, [OWNER_REF]);
  assert.deepEqual(sent.receiverDevices, [PEER_REF]);
  assert.deepEqual(sent.senderOtherEpochDevices, []);

  assert.deepEqual(calls.order, ["open", "bundle", "establish", "send", "persist"]);
});

test("a peer with no other own device keeps the single-recipient request", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  await sendV2Dm(dmParams(), {
    fetchImpl: makeApi({ own: OWN_DEVICES, peer: PEER_DEVICES }, log),
  });

  assert.deepEqual(log.deviceLists, [OWNER, PEER]);
  assert.equal(log.leases.length, 1);
  assert.equal(calls.establishes.length, 1);
  const sent = sentRequest(calls, 0);
  assert.deepEqual(
    sent.recipients.map((recipient) => [recipient.userUuid, recipient.deviceUuid]),
    [[PEER, PEER_DEVICE]],
  );
  assert.deepEqual(sent.senderDevices, [OWNER_REF]);
  assert.deepEqual(sent.receiverDevices, [PEER_REF]);
});

test("a repeat send reuses the session and drops both the handshake and the bundle", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };
  const fetchImpl = makeApi({ own: OWN_DEVICES, peer: PEER_DEVICES }, log);

  await sendV2Dm(dmParams(), { fetchImpl });
  await sendV2Dm(dmParams(), { fetchImpl });

  assert.equal(log.leases.length, 1, "a cached session must not lease another OPK");
  assert.equal(calls.establishes.length, 1);
  assert.equal(calls.sends.length, 2);
  const second = sentRequest(calls, 1);
  assert.equal(second.recipients[0]?.handshake, null);
  assert.equal(second.senderDeviceKeyBundle, null);
  assert.equal(second.senderDeviceUuid, OWNER_DEVICE);
  assert.equal(calls.persists, 2);
});

test("falls back to the published bundle when the pre-key lease is denied", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [], bundleReads: [] };
  const fallbackBundle: Record<string, unknown> = {
    userUuid: PEER,
    deviceUuid: PEER_DEVICE,
    deviceKeyId: PEER_DEVICE_KEY,
    keyEpochId: PEER_EPOCH,
    signedPreKeyId: "00000000-0000-4000-8000-000000000004",
    oneTimePreKeys: [],
  };
  const fetchImpl = makeApi(
    {
      own: OWN_DEVICES,
      peer: PEER_DEVICES,
      leaseError: () =>
        new ApiRequestError(
          400,
          "pre-key lease request: отклонён.",
          "messaging.e2e.devices.prekey_lease_request_invalid",
        ),
      publishedBundle: () => fallbackBundle,
    },
    log,
  );

  const wire = await sendV2Dm(dmParams(), { fetchImpl });

  assert.equal(wire, "fscp2:test-wire");
  assert.equal(log.leases.length, 1);
  assert.deepEqual(log.bundleReads, [`${PEER}/${PEER_DEVICE}`]);
  assert.equal(calls.establishes.length, 1);
  assert.deepEqual(JSON.parse(calls.establishes[0] ?? "{}"), fallbackBundle);
  const sent = sentRequest(calls, 0);
  assert.equal(sent.recipients[0]?.handshake?.recipientOneTimePreKeyId, null);
  assert.deepEqual(sent.senderDeviceKeyBundle, ENVELOPE_BUNDLE);
  assert.equal(calls.sends.length, 1);
  assert.equal(calls.persists, 1);
});

test("a second own device is carried in senderDevices while the request stays local", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  await sendV2Dm(dmParams(), {
    fetchImpl: makeApi({ own: OWN_TWO_DEVICES, peer: PEER_DEVICES }, log),
  });

  const sent = sentRequest(calls, 0);
  assert.equal(sent.senderDeviceUuid, OWNER_DEVICE);
  assert.deepEqual(sent.senderDevices, [OWNER_REF, OWNER_OTHER_REF]);
});

test("a peer send adds the other own device as a leased self-copy", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  await sendV2Dm(dmParams(), {
    fetchImpl: makeApi({ own: OWN_TWO_DEVICES, peer: PEER_DEVICES }, log),
  });

  assert.deepEqual(log.deviceLists, [OWNER, PEER]);
  assert.deepEqual(
    log.leases.map((lease) => lease.body.recipientDeviceUuid),
    [PEER_DEVICE, OWNER_OTHER_DEVICE],
  );
  assert.ok(
    log.leases.every((lease) => lease.body.recipientDeviceUuid !== OWNER_DEVICE),
    "the sending device must not be leased as a recipient",
  );
  assert.equal(calls.establishes.length, 2);

  const sent = sentRequest(calls, 0);
  assert.deepEqual(
    sent.recipients.map((recipient) => [recipient.userUuid, recipient.deviceUuid]),
    [
      [OWNER, OWNER_OTHER_DEVICE],
      [PEER, PEER_DEVICE],
    ],
  );
  assert.ok(
    sent.recipients.every((recipient) => recipient.handshake !== null),
    "a self-copy needs a handshake like any peer recipient",
  );
  assert.deepEqual(sent.senderDevices, [OWNER_REF, OWNER_OTHER_REF]);
  assert.deepEqual(sent.receiverDevices, [PEER_REF]);
});

test("sorts the merged peer and self-copy recipients by userUuid then deviceUuid", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  await sendV2Dm(dmParams(), {
    fetchImpl: makeApi({ own: OWN_TWO_DEVICES, peer: PEER_TWO_DEVICES }, log),
  });

  const sent = sentRequest(calls, 0);
  const keys = sent.recipients.map((recipient) => [recipient.userUuid, recipient.deviceUuid]);
  // Peer plans arrive first and hold the numerically lowest device UUID, yet the owner sorts
  // first: the primary key is the user UUID, the device UUID only breaks ties.
  assert.deepEqual(keys, [
    [OWNER, OWNER_OTHER_DEVICE],
    [PEER, PEER_LOW_DEVICE],
    [PEER, PEER_DEVICE],
  ]);
  assert.equal(new Set(keys.map((key) => key.join("/"))).size, sent.recipients.length);
  assert.equal(calls.establishes.length, 3);
  assert.deepEqual(sent.receiverDevices, [PEER_REF, PEER_LOW_REF]);
});

test("a self-DM succeeds with the owner's own devices as receiver", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  const wire = await sendV2Dm(dmParams({ recipientUserUuid: OWNER }), {
    fetchImpl: makeApi({ own: OWN_DEVICES, peer: PEER_DEVICES }, log),
  });

  assert.equal(wire, "fscp2:test-wire");
  assert.deepEqual(log.deviceLists, [OWNER, OWNER]);
  const sent = sentRequest(calls, 0);
  assert.deepEqual(sent.senderDevices, [OWNER_REF]);
  assert.deepEqual(sent.receiverDevices, [OWNER_REF]);
  assert.equal(sent.recipients[0]?.userUuid, OWNER);
  assert.equal(sent.recipients[0]?.deviceUuid, OWNER_DEVICE);
});

test("a self-DM includes every own device, the sending one too", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };

  const wire = await sendV2Dm(dmParams({ recipientUserUuid: OWNER }), {
    fetchImpl: makeApi({ own: OWN_TWO_DEVICES, peer: PEER_DEVICES }, log),
  });

  assert.equal(wire, "fscp2:test-wire");
  assert.deepEqual(log.deviceLists, [OWNER, OWNER]);
  assert.deepEqual(
    log.leases.map((lease) => lease.body.recipientDeviceUuid),
    [OWNER_DEVICE, OWNER_OTHER_DEVICE],
  );
  assert.equal(calls.establishes.length, 2);

  const sent = sentRequest(calls, 0);
  assert.deepEqual(
    sent.recipients.map((recipient) => [recipient.userUuid, recipient.deviceUuid]),
    [
      [OWNER, OWNER_DEVICE],
      [OWNER, OWNER_OTHER_DEVICE],
    ],
  );
  assert.ok(
    sent.recipients.every((recipient) => recipient.handshake !== null),
    "every self-DM receiver needs its own handshake",
  );
  assert.deepEqual(sent.senderDevices, [OWNER_REF, OWNER_OTHER_REF]);
  assert.deepEqual(sent.receiverDevices, [OWNER_REF, OWNER_OTHER_REF]);
});

// ── fail-closed local state ───────────────────────────────────────────────────

const FAIL_CLOSED: ReadonlyArray<readonly [label: string, own: UserDevicesV2]> = [
  ["the owner has no primary epoch", { primaryKeyEpochId: null, devices: [OWN_DEVICE_ENTRY] }],
  ["the owner has no active devices", { primaryKeyEpochId: OWNER_EPOCH, devices: [] }],
  [
    "the owner's list lacks the local device",
    { primaryKeyEpochId: OWNER_EPOCH, devices: [OWN_OTHER_ENTRY] },
  ],
  ["the local bundle epoch is stale", { primaryKeyEpochId: PEER_EPOCH, devices: [OWN_DEVICE_ENTRY] }],
];

for (const [label, own] of FAIL_CLOSED) {
  test(`fails closed with a bundle error when ${label}`, async () => {
    const calls = install();
    const log: ApiLog = { deviceLists: [], leases: [] };

    await assert.rejects(
      sendV2Dm(dmParams(), { fetchImpl: makeApi({ own, peer: PEER_DEVICES }, log) }),
      isBundleError,
    );

    assert.deepEqual(log.deviceLists, [OWNER]);
    assert.equal(log.leases.length, 0);
    assert.equal(calls.establishes.length, 0);
    assert.equal(calls.sends.length, 0);
    assert.equal(calls.persists, 0);
  });
}

test("a missing device material propagates and no API recipient call is made", async () => {
  const calls = install({
    deviceBundle: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial;
    },
  });
  const log: ApiLog = { deviceLists: [], leases: [] };

  await assert.rejects(
    sendV2Dm(dmParams(), { fetchImpl: makeApi({ own: OWN_DEVICES, peer: PEER_DEVICES }, log) }),
    (error: unknown) => {
      assert.ok(error instanceof FscpV2FacadeError);
      assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial);
      return true;
    },
  );

  assert.deepEqual(log.deviceLists, []);
  assert.equal(log.leases.length, 0);
  assert.equal(calls.sends.length, 0);
});

test("an own-devices API failure propagates unchanged and stops before the lease", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };
  const sentinel = new Error("own devices boom");

  await assert.rejects(
    sendV2Dm(dmParams(), {
      fetchImpl: makeApi({ own: () => Promise.reject(sentinel), peer: PEER_DEVICES }, log),
    }),
    (error: unknown) => {
      assert.equal(error, sentinel);
      return true;
    },
  );

  assert.deepEqual(log.deviceLists, [OWNER]);
  assert.equal(log.leases.length, 0);
  assert.equal(calls.establishes.length, 0);
  assert.equal(calls.sends.length, 0);
});

test("a self-copy prepare failure propagates and no send is attempted", async () => {
  const calls = install();
  const log: ApiLog = { deviceLists: [], leases: [] };
  const sentinel = new Error("owner lease boom");

  await assert.rejects(
    sendV2Dm(dmParams(), {
      fetchImpl: makeApi(
        {
          own: OWN_TWO_DEVICES,
          peer: PEER_DEVICES,
          leaseError: (body) => (body.recipientUserUuid === OWNER ? sentinel : null),
        },
        log,
      ),
    }),
    (error: unknown) => {
      assert.equal(error, sentinel);
      return true;
    },
  );

  assert.deepEqual(log.deviceLists, [OWNER, PEER]);
  assert.deepEqual(
    log.leases.map((lease) => lease.body.recipientUserUuid),
    [PEER, OWNER],
  );
  assert.equal(calls.establishes.length, 0);
  assert.equal(calls.sends.length, 0);
  assert.equal(calls.persists, 0);
});

// ── normalization and pass-through ───────────────────────────────────────────

test("normalizes ids in every request and upgrades the plaintext to the v2 root", async () => {
  const calls = install({
    deviceBundle: () =>
      JSON.stringify({
        userUuid: OWNER.toUpperCase(),
        deviceUuid: OWNER_DEVICE.toUpperCase(),
        deviceKeyId: OWNER_DEVICE_KEY.toUpperCase(),
        keyEpochId: OWNER_EPOCH.toUpperCase(),
        oneTimePreKeys: [],
      }),
  });
  const log: ApiLog = { deviceLists: [], leases: [] };
  const own: UserDevicesV2 = {
    primaryKeyEpochId: ` ${OWNER_EPOCH.toUpperCase()} `,
    devices: [
      {
        deviceUuid: ` ${OWNER_DEVICE.toUpperCase()} `,
        deviceKeyId: ` ${OWNER_DEVICE_KEY.toUpperCase()} `,
      },
    ],
  };
  const peer: UserDevicesV2 = {
    primaryKeyEpochId: ` ${PEER_EPOCH.toUpperCase()} `,
    devices: [
      {
        deviceUuid: ` ${PEER_DEVICE.toUpperCase()} `,
        deviceKeyId: ` ${PEER_DEVICE_KEY.toUpperCase()} `,
      },
    ],
  };
  const plaintext = {
    type: "blocks",
    blocks: [{ kind: "text", body: "hi" }],
    clientCreatedAt: CREATED_AT,
  };

  const wire = await sendV2Dm(
    dmParams({
      ownerUserUuid: ` ${OWNER.toUpperCase()} `,
      recipientUserUuid: ` ${PEER.toUpperCase()} `,
      plaintext,
    }),
    { fetchImpl: makeApi({ own, peer }, log) },
  );

  assert.equal(wire, "fscp2:test-wire");
  assert.deepEqual(calls.opened, [[FSCP_V2_PROFILE_ID, OWNER]]);
  assert.deepEqual(log.deviceLists, [OWNER, PEER]);

  const sent = sentRequest(calls, 0);
  assert.equal(sent.senderUserUuid, OWNER);
  assert.equal(sent.senderDeviceUuid, OWNER_DEVICE);
  assert.equal(sent.keyEpochId, OWNER_EPOCH);
  assert.deepEqual(sent.senderDevices, [OWNER_REF]);
  assert.deepEqual(sent.receiverDevices, [PEER_REF]);
  assert.deepEqual(sent.plaintext, {
    type: "blocks",
    version: 2,
    blocks: [{ kind: "text", body: "hi" }],
    clientCreatedAt: CREATED_AT,
    frankingKeyBase64Url: null,
  });
  assert.equal(sent.recipients[0]?.userUuid, PEER);
  assert.equal(sent.recipients[0]?.deviceUuid, PEER_DEVICE);
  assert.equal(sent.recipients[0]?.recipientDeviceKeyId, PEER_DEVICE_KEY);
});
