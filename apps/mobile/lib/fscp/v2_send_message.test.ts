import { describe, expect, it } from "vitest";

import { ApiRequestError } from "@flora/client-core/api";
import type { MsgSentMessageDto } from "@flora/client-core/contracts";

import type {
  FscpV2DeviceBundlesDto,
  FscpV2SendRetryDto,
  FscpV2SendRetryRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import type {
  FscpV2HostSendTextParams,
  FscpV2HostSent,
} from "../../modules/flora_client_ffi/src/v2_host";
import type { V2TextSendFlowResult } from "./v2_send_flow";
import { createV2TextSendMessage, type V2TextSendMessageHost } from "./v2_send_message";
import type { V2MessageUploadPost } from "./v2_send_upload";
import type { V2TextSendParams } from "./v2_send_text";

const OWNER = "owner-1";
const LOCAL_DEVICE = "device-local";
const LOCAL_DEVICE_KEY = "device-key-local";
const PEER = "peer-1";
const PEER_DEVICE = "peer-device-a";
const PEER_DEVICE_KEY = "peer-key-a";
const OWN_EPOCH = "epoch-own";
const PEER_EPOCH = "epoch-peer";
const CONVERSATION = "conversation-1";
const SECOND_CONVERSATION = "conversation-2";
const MESSAGE = "message-1";
const MESSAGE_KEY = "message-key-1";
const SECOND_MESSAGE = "message-2";
const SECOND_MESSAGE_KEY = "message-key-2";
const REBUILT_MESSAGE = "message-rebuilt";
const TEXT = "hello";
const CLIENT_CREATED_AT = "2026-12-09T10:00:00.000Z";
const REBUILT_AT = "2026-12-09T10:05:00.000Z";
const LEASE_EXPIRES_AT = "2026-12-09T23:59:59.000Z";
const NOW = Date.parse("2026-12-09T12:00:00.000Z");
const PERSISTED_WIRE = "fscp2:persisted-wire";

const RECIPIENTS_INCOMPLETE = "messaging.e2e.wire.recipients_incomplete";

const RESPONSE_CREATED_AT = "2026-12-09T10:00:01.000Z";

const SEND_PATH = `/api/messaging/conversations/${CONVERSATION}/messages`;
const SECOND_SEND_PATH = `/api/messaging/conversations/${SECOND_CONVERSATION}/messages`;

const UPLOAD_BODY_KEYS = [
  "encryptedForReceiver",
  "encryptedForSender",
  "imageAssetUuids",
  "videoAssetUuids",
  "voiceAssetUuids",
] as const;

const LOCAL_DEVICE_REF = { deviceKeyId: LOCAL_DEVICE_KEY, deviceUuid: LOCAL_DEVICE };
const PEER_DEVICE_REF = { deviceKeyId: PEER_DEVICE_KEY, deviceUuid: PEER_DEVICE };

const ACTIVE_BUNDLE: Record<string, unknown> = {
  bundleRevision: 4,
  deviceKeyId: LOCAL_DEVICE_KEY,
  deviceUuid: LOCAL_DEVICE,
  keyEpochId: OWN_EPOCH,
  oneTimePreKeys: [],
  previewKey: { ed25519PublicKeyBase64Url: "preview-key" },
  userUuid: OWNER,
  version: 2,
};

function wireForMessage(messageUuid: string): string {
  return `fscp2:wire:${messageUuid}`;
}

const SENT: MsgSentMessageDto = {
  createdAt: RESPONSE_CREATED_AT,
  encryptedForMe: wireForMessage(MESSAGE),
  messageUuid: MESSAGE,
};

const SECOND_SENT: MsgSentMessageDto = {
  createdAt: RESPONSE_CREATED_AT,
  encryptedForMe: wireForMessage(SECOND_MESSAGE),
  messageUuid: SECOND_MESSAGE,
};

const REBUILT_SENT: MsgSentMessageDto = {
  createdAt: RESPONSE_CREATED_AT,
  encryptedForMe: wireForMessage(REBUILT_MESSAGE),
  messageUuid: REBUILT_MESSAGE,
};

const BASE_PARAMS: V2TextSendParams = {
  clientCreatedAt: CLIENT_CREATED_AT,
  conversationUuid: CONVERSATION,
  messageKeyId: MESSAGE_KEY,
  messageUuid: MESSAGE,
  ownerUserUuid: OWNER,
  recipientUserUuid: PEER,
  senderDeviceUuid: LOCAL_DEVICE,
  text: TEXT,
};

type DeviceList = Readonly<{
  primaryKeyEpochId: string | null;
  devices: readonly Readonly<{ deviceUuid: string; deviceKeyId: string }>[];
}>;

type RecordedUpload = Readonly<{ path: string; body: Record<string, unknown> }>;

type Harness = Readonly<{
  events: string[];
  host: FakeSendMessageHost;
  sleeps: number[];
  issuedUuids: string[];
  uploadCalls: RecordedUpload[];
  sendMessage(params: V2TextSendParams): Promise<V2TextSendFlowResult<MsgSentMessageDto>>;
}>;

const OWN_DEVICES: DeviceList = {
  devices: [LOCAL_DEVICE_REF],
  primaryKeyEpochId: OWN_EPOCH,
};

const PEER_DEVICES: DeviceList = {
  devices: [PEER_DEVICE_REF],
  primaryKeyEpochId: PEER_EPOCH,
};

const DEVICES_PATH = /^\/api\/messaging\/e2e\/users\/([^/]+)\/devices$/;
const LEASE_PATH = /^\/api\/messaging\/e2e\/epochs\/([^/]+)\/devices\/([^/]+)\/pre-key$/;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function normalizeId(value: string): string {
  return value.trim().toLowerCase();
}

function decision(overrides: Partial<FscpV2SendRetryDto> = {}): FscpV2SendRetryDto {
  return {
    action: "clearStored",
    code: null,
    messageUuid: MESSAGE,
    newMessageUuid: null,
    requestId: 1,
    wire: null,
    ...overrides,
  };
}

class FakeSendMessageHost implements V2TextSendMessageHost {
  readonly bundleOwners: string[] = [];
  readonly sends: FscpV2HostSendTextParams[] = [];
  readonly retries: FscpV2SendRetryRequest[] = [];
  activeBundle: Record<string, unknown> = { ...ACTIVE_BUNDLE };
  private readonly events: string[];
  private readonly decisions: FscpV2SendRetryDto[];

  constructor(events: string[], decisions: readonly FscpV2SendRetryDto[]) {
    this.events = events;
    this.decisions = [...decisions];
  }

  deviceBundles(ownerUserUuid: string): Promise<FscpV2DeviceBundlesDto> {
    this.bundleOwners.push(ownerUserUuid);
    this.events.push("deviceBundles");
    return Promise.resolve({
      activeBundle: this.activeBundle,
      pendingBundle: {},
      requestId: 1,
    });
  }

  sendText(params: FscpV2HostSendTextParams): Promise<FscpV2HostSent> {
    this.sends.push(params);
    this.events.push(`sendText ${params.messageUuid}`);
    return Promise.resolve({
      messageUuid: params.messageUuid,
      wire: wireForMessage(params.messageUuid),
    });
  }

  sendRetry(request: FscpV2SendRetryRequest): Promise<FscpV2SendRetryDto> {
    this.retries.push(request);
    this.events.push(`sendRetry ${request.outcome}`);
    const next = this.decisions.shift();
    if (next === undefined) {
      return Promise.reject(new Error("unexpected sendRetry call"));
    }
    return Promise.resolve(next);
  }
}

/**
 * Stateful fake of the two device-list reads and the pre-key lease: it derives the leased bundle
 * from the request body and the recipient epoch, and records every call into the shared log.
 */
class FakeComposeServer {
  private readonly events: string[];
  private leaseCount = 0;

  constructor(events: string[]) {
    this.events = events;
  }

  readonly fetch = async (path: string, init?: RequestInit): Promise<Response> => {
    const method = init?.method ?? "GET";
    this.events.push(`${method} ${path}`);

    const devicesMatch = DEVICES_PATH.exec(path);
    if (devicesMatch !== null && method === "GET") {
      return this.respondDevices(decodeURIComponent(devicesMatch[1]));
    }

    const leaseMatch = LEASE_PATH.exec(path);
    if (leaseMatch !== null && method === "POST") {
      return this.respondLease(init, decodeURIComponent(leaseMatch[2]));
    }

    return jsonResponse({ code: "unexpected_request" }, 500);
  };

  private respondDevices(userUuid: string): Response {
    if (normalizeId(userUuid) === OWNER) return jsonResponse(OWN_DEVICES);
    if (normalizeId(userUuid) === PEER) return jsonResponse(PEER_DEVICES);
    return jsonResponse({ code: "messaging.e2e.users.unknown" }, 404);
  }

  private respondLease(init: RequestInit | undefined, senderDeviceUuid: string): Response {
    if (init?.body === undefined) {
      return jsonResponse({ code: "malformed_lease_body" }, 400);
    }
    const parsed: unknown = JSON.parse(String(init.body));
    if (!isRecord(parsed)) {
      return jsonResponse({ code: "malformed_lease_body" }, 400);
    }
    const { recipientUserUuid, recipientDeviceUuid, recipientDeviceKeyId } = parsed;
    if (
      typeof recipientUserUuid !== "string" ||
      typeof recipientDeviceUuid !== "string" ||
      typeof recipientDeviceKeyId !== "string"
    ) {
      return jsonResponse({ code: "malformed_lease_body" }, 400);
    }
    if (normalizeId(recipientUserUuid) !== PEER) {
      return jsonResponse({ code: "messaging.e2e.prekey.unknown_target" }, 404);
    }

    this.leaseCount += 1;
    return jsonResponse({
      deviceKeyBundle: {
        bundleRevision: 1,
        deviceKeyId: recipientDeviceKeyId,
        deviceUuid: recipientDeviceUuid,
        keyEpochId: PEER_EPOCH,
        previewKey: { ed25519PublicKeyBase64Url: "preview-key" },
        userUuid: recipientUserUuid,
        version: 2,
      },
      lease: {
        expiresAt: LEASE_EXPIRES_AT,
        leaseId: `lease-${this.leaseCount}`,
        preKeyId: `opk-${this.leaseCount}`,
        reservedByDeviceUuid: senderDeviceUuid,
      },
    });
  }
}

/** Upload seam double: records the call, then resolves or rejects with the next queued step. */
class FakeUpload {
  readonly calls: RecordedUpload[] = [];
  private readonly events: string[];
  private readonly steps: unknown[];

  constructor(events: string[], steps: readonly unknown[]) {
    this.events = events;
    this.steps = [...steps];
  }

  readonly postJson: V2MessageUploadPost = (path, body) => {
    this.calls.push({ body, path });
    this.events.push(`upload ${path}`);
    const next = this.steps.shift();
    if (next === undefined) {
      return Promise.reject(new Error("unexpected upload call"));
    }
    return next instanceof Error ? Promise.reject(next) : Promise.resolve(next);
  };
}

function createHarness(
  options: Readonly<{
    decisions: readonly FscpV2SendRetryDto[];
    uploadSteps: readonly unknown[];
    activeBundle?: Record<string, unknown>;
  }>,
): Harness {
  const events: string[] = [];
  const host = new FakeSendMessageHost(events, options.decisions);
  if (options.activeBundle !== undefined) host.activeBundle = options.activeBundle;
  const server = new FakeComposeServer(events);
  const upload = new FakeUpload(events, options.uploadSteps);
  const sleeps: number[] = [];
  const issuedUuids: string[] = [];
  let sequence = 0;
  let idempotency = 0;

  const composed = createV2TextSendMessage(host, {
    fetchImpl: server.fetch,
    newIdempotencyKey: () => {
      idempotency += 1;
      return `idempotency-${idempotency}`;
    },
    now: () => NOW,
    postJson: upload.postJson,
    sleep: (ms) => {
      sleeps.push(ms);
      return Promise.resolve();
    },
    nowIso: () => REBUILT_AT,
    newUuid: () => {
      sequence += 1;
      const uuid = `uuid-${sequence}`;
      issuedUuids.push(uuid);
      return uuid;
    },
  });

  return {
    events,
    host,
    sleeps,
    issuedUuids,
    uploadCalls: upload.calls,
    sendMessage: composed.sendMessage,
  };
}

/** Every report carries an id the injected generator issued, and no id is reused. */
function expectFreshReports(h: Harness): void {
  const seen = new Set<string>();
  for (const request of h.host.retries) {
    expect(h.issuedUuids).toContain(request.regeneratedMessageUuid);
    expect(seen.has(request.regeneratedMessageUuid)).toBe(false);
    seen.add(request.regeneratedMessageUuid);
  }
}

describe("createV2TextSendMessage", () => {
  it("composes, uploads and acks a v2 text DM through one call", async () => {
    const h = createHarness({
      decisions: [decision({ action: "clearStored" })],
      uploadSteps: [SENT],
    });

    const result = await h.sendMessage(BASE_PARAMS);

    expect(result).toEqual({ kind: "sent", sent: SENT, messageUuid: MESSAGE });

    expect(h.host.bundleOwners).toEqual([OWNER]);
    expect(h.host.sends).toHaveLength(1);
    const sent = h.host.sends[0];
    expect(sent.ownerUserUuid).toBe(OWNER);
    expect(sent.conversationUuid).toBe(CONVERSATION);
    expect(sent.keyEpochId).toBe(OWN_EPOCH);
    expect(sent.senderDeviceUuid).toBe(LOCAL_DEVICE);
    expect(sent.senderDevices).toEqual([
      { deviceKeyId: LOCAL_DEVICE_KEY, deviceUuid: LOCAL_DEVICE, userUuid: OWNER },
    ]);
    expect(sent.receiverDevices).toEqual([
      { deviceKeyId: PEER_DEVICE_KEY, deviceUuid: PEER_DEVICE, userUuid: PEER },
    ]);
    expect(sent.recipients).toHaveLength(1);
    expect(sent.recipients[0]).toMatchObject({
      deviceKeyId: PEER_DEVICE_KEY,
      deviceUuid: PEER_DEVICE,
      oneTimePreKeyId: "opk-1",
      userUuid: PEER,
    });
    expect(sent.text).toBe(TEXT);
    expect(sent.messageUuid).toBe(MESSAGE);
    expect(sent.messageKeyId).toBe(MESSAGE_KEY);
    expect(sent.clientCreatedAt).toBe(CLIENT_CREATED_AT);

    expect(h.uploadCalls).toHaveLength(1);
    expect(h.uploadCalls[0].path).toBe(SEND_PATH);
    const body = h.uploadCalls[0].body;
    expect(Object.keys(body).sort()).toEqual([...UPLOAD_BODY_KEYS]);
    expect(body).toEqual({
      encryptedForReceiver: wireForMessage(MESSAGE),
      encryptedForSender: wireForMessage(MESSAGE),
      imageAssetUuids: [],
      videoAssetUuids: [],
      voiceAssetUuids: [],
    });

    expect(h.host.retries).toHaveLength(1);
    expect(h.host.retries[0]).toMatchObject({
      messageUuid: MESSAGE,
      outcome: "acked",
      ownerUserUuid: OWNER,
    });
    expect(h.host.retries[0].regeneratedMessageUuid).toBe("uuid-1");
    expectFreshReports(h);

    expect(h.events).toEqual([
      "deviceBundles",
      `GET /api/messaging/e2e/users/${OWNER}/devices`,
      `GET /api/messaging/e2e/users/${PEER}/devices`,
      `POST /api/messaging/e2e/epochs/${OWN_EPOCH}/devices/${LOCAL_DEVICE}/pre-key`,
      `sendText ${MESSAGE}`,
      `upload ${SEND_PATH}`,
      "sendRetry acked",
    ]);
  });

  it("resends the exact kernel-persisted wire after a network failure", async () => {
    const h = createHarness({
      decisions: [
        decision({ action: "retryPersistedWire", messageUuid: MESSAGE, wire: PERSISTED_WIRE }),
        decision({ action: "clearStored" }),
      ],
      uploadSteps: [new TypeError("Network request failed"), SENT],
    });

    const result = await h.sendMessage(BASE_PARAMS);

    expect(result).toEqual({ kind: "sent", sent: SENT, messageUuid: MESSAGE });
    expect(h.host.sends).toHaveLength(1);
    expect(h.uploadCalls).toHaveLength(2);
    expect(h.uploadCalls[0].path).toBe(SEND_PATH);
    expect(h.uploadCalls[1].path).toBe(SEND_PATH);
    expect(h.uploadCalls[0].body.encryptedForReceiver).toBe(wireForMessage(MESSAGE));
    expect(h.uploadCalls[1].body.encryptedForReceiver).toBe(PERSISTED_WIRE);
    expect(h.uploadCalls[1].body.encryptedForSender).toBe(PERSISTED_WIRE);
    expect(h.sleeps).toEqual([300]);
    expect(h.host.retries.map((request) => request.outcome)).toEqual([
      "transportFailure",
      "acked",
    ]);
    expect(h.host.retries[0].messageUuid).toBe(MESSAGE);
    expectFreshReports(h);
  });

  it("rebuilds under the kernel message id when the recipient set is stale", async () => {
    const h = createHarness({
      decisions: [
        decision({ action: "rebuild", messageUuid: MESSAGE, newMessageUuid: REBUILT_MESSAGE }),
        decision({ action: "clearStored", messageUuid: REBUILT_MESSAGE }),
      ],
      uploadSteps: [
        new ApiRequestError(409, "recipients incomplete", RECIPIENTS_INCOMPLETE),
        REBUILT_SENT,
      ],
    });

    const result = await h.sendMessage(BASE_PARAMS);

    expect(result).toEqual({ kind: "sent", sent: REBUILT_SENT, messageUuid: REBUILT_MESSAGE });
    expect(h.host.sends).toHaveLength(2);
    expect(h.host.sends[0].messageUuid).toBe(MESSAGE);
    const rebuilt = h.host.sends[1];
    expect(rebuilt.messageUuid).toBe(REBUILT_MESSAGE);
    expect(rebuilt.messageUuid).not.toBe(MESSAGE);
    expect(rebuilt.messageKeyId).not.toBe(MESSAGE_KEY);
    expect(h.issuedUuids).toContain(rebuilt.messageKeyId);
    expect(rebuilt.clientCreatedAt).toBe(REBUILT_AT);

    expect(h.uploadCalls).toHaveLength(2);
    expect(h.uploadCalls[0].body.encryptedForReceiver).toBe(wireForMessage(MESSAGE));
    expect(h.uploadCalls[1].body.encryptedForReceiver).toBe(wireForMessage(REBUILT_MESSAGE));
    expect(h.host.retries.map((request) => request.outcome)).toEqual([
      "recipientsIncomplete",
      "acked",
    ]);
    expect(h.host.retries[0].messageUuid).toBe(MESSAGE);
    expect(h.host.retries[1].messageUuid).toBe(REBUILT_MESSAGE);
    expectFreshReports(h);
  });

  it("refuses a missing active bundle before any upload", async () => {
    const h = createHarness({ activeBundle: {}, decisions: [], uploadSteps: [] });

    const result = await h.sendMessage(BASE_PARAMS);

    expect(result).toEqual({
      kind: "rejected",
      code: "fscp.v2.bundle",
      status: 0,
      message: "own-bundle",
    });
    expect(h.host.sends).toEqual([]);
    expect(h.host.retries).toEqual([]);
    expect(h.uploadCalls).toEqual([]);
    expect(h.events).toEqual(["deviceBundles"]);
  });

  it("refuses a blank conversation before composing or uploading", async () => {
    const h = createHarness({ decisions: [], uploadSteps: [] });

    const result = await h.sendMessage({ ...BASE_PARAMS, conversationUuid: "   " });

    expect(result).toEqual({
      kind: "rejected",
      code: "fscp.v2.bundle",
      status: 0,
      message: "params",
    });
    expect(h.host.sends).toEqual([]);
    expect(h.uploadCalls).toEqual([]);
    expect(h.events).toEqual([]);
  });

  it("rejects a malformed upload answer as unknown without a kernel report", async () => {
    const h = createHarness({ decisions: [], uploadSteps: [{}] });

    const result = await h.sendMessage(BASE_PARAMS);

    expect(result).toMatchObject({ code: "unknown", kind: "rejected", status: 0 });
    if (result.kind !== "rejected") {
      throw new Error(`expected a rejected result, got ${result.kind}`);
    }
    expect(result.message.length).toBeGreaterThan(0);
    expect(h.uploadCalls).toHaveLength(1);
    expect(h.host.retries).toEqual([]);
  });

  it("gives every call its own flow and uploader for its own conversation", async () => {
    const h = createHarness({
      decisions: [
        decision({ action: "clearStored" }),
        decision({ action: "clearStored", messageUuid: SECOND_MESSAGE }),
      ],
      uploadSteps: [SENT, SECOND_SENT],
    });

    const first = await h.sendMessage(BASE_PARAMS);
    const second = await h.sendMessage({
      ...BASE_PARAMS,
      conversationUuid: SECOND_CONVERSATION,
      messageKeyId: SECOND_MESSAGE_KEY,
      messageUuid: SECOND_MESSAGE,
    });

    expect(first).toEqual({ kind: "sent", sent: SENT, messageUuid: MESSAGE });
    expect(second).toEqual({ kind: "sent", sent: SECOND_SENT, messageUuid: SECOND_MESSAGE });
    expect(h.uploadCalls.map((call) => call.path)).toEqual([SEND_PATH, SECOND_SEND_PATH]);
    expect(h.uploadCalls[0].body.encryptedForReceiver).toBe(wireForMessage(MESSAGE));
    expect(h.uploadCalls[1].body.encryptedForReceiver).toBe(wireForMessage(SECOND_MESSAGE));
    expect(h.host.sends.map((params) => params.conversationUuid)).toEqual([
      CONVERSATION,
      SECOND_CONVERSATION,
    ]);
    expect(h.host.retries.map((request) => request.messageUuid)).toEqual([
      MESSAGE,
      SECOND_MESSAGE,
    ]);
    expectFreshReports(h);
  });
});
