import { describe, expect, it } from "vitest";

import type { FscpV2DeviceBundlesDto } from "../../modules/flora_client_ffi/src/bridge";
import type {
  FscpV2HostSendTextParams,
  FscpV2HostSent,
} from "../../modules/flora_client_ffi/src/v2_host";
import {
  createV2TextSend,
  type V2TextSendHost,
  type V2TextSendOutcome,
  type V2TextSendParams,
} from "./v2_send_text";

const OWNER = "owner-1";
const LOCAL_DEVICE = "device-local";
const LOCAL_DEVICE_KEY = "device-key-local";
const OTHER_DEVICE = "device-other";
const OTHER_DEVICE_KEY = "device-key-other";
const PEER = "peer-1";
const PEER_DEVICE_A = "peer-device-a";
const PEER_DEVICE_A_KEY = "peer-key-a";
const PEER_DEVICE_B = "peer-device-b";
const PEER_DEVICE_B_KEY = "peer-key-b";
const OWN_EPOCH = "epoch-own";
const PEER_EPOCH = "epoch-peer";
const CONVERSATION = "conversation-1";
const MESSAGE = "message-1";
const MESSAGE_KEY = "message-key-1";
const CLIENT_CREATED_AT = "2026-12-07T10:00:00.000Z";
const LEASE_EXPIRES_AT = "2026-12-07T23:59:59.000Z";
const NOW = Date.parse("2026-12-07T12:00:00.000Z");

const LOCAL_DEVICE_REF = { deviceKeyId: LOCAL_DEVICE_KEY, deviceUuid: LOCAL_DEVICE };
const OTHER_DEVICE_REF = { deviceKeyId: OTHER_DEVICE_KEY, deviceUuid: OTHER_DEVICE };
const PEER_DEVICE_A_REF = { deviceKeyId: PEER_DEVICE_A_KEY, deviceUuid: PEER_DEVICE_A };
const PEER_DEVICE_B_REF = { deviceKeyId: PEER_DEVICE_B_KEY, deviceUuid: PEER_DEVICE_B };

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

const REPLY_TO = {
  authorDisplayName: "Alice",
  messageUuid: "message-0",
  preview: "earlier",
};

const BASE_PARAMS: V2TextSendParams = {
  clientCreatedAt: CLIENT_CREATED_AT,
  conversationUuid: CONVERSATION,
  messageKeyId: MESSAGE_KEY,
  messageUuid: MESSAGE,
  ownerUserUuid: OWNER,
  recipientUserUuid: PEER,
  replyTo: REPLY_TO,
  senderDeviceUuid: LOCAL_DEVICE,
  text: "hello",
};

type DeviceList = Readonly<{
  primaryKeyEpochId: string | null;
  devices: readonly Readonly<{ deviceUuid: string; deviceKeyId: string }>[];
}>;

type Failure = Readonly<{ status: number; code: string | null }>;

type RecordedHttpCall = Readonly<{
  method: string;
  path: string;
  body: Record<string, unknown> | null;
}>;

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

class FakeTextSendHost implements V2TextSendHost {
  readonly bundleOwners: string[] = [];
  readonly sends: FscpV2HostSendTextParams[] = [];
  activeBundle: Record<string, unknown> = { ...ACTIVE_BUNDLE };
  sendError: Error | null = null;

  deviceBundles(ownerUserUuid: string): Promise<FscpV2DeviceBundlesDto> {
    this.bundleOwners.push(ownerUserUuid);
    return Promise.resolve({
      activeBundle: this.activeBundle,
      pendingBundle: {},
      requestId: 1,
    });
  }

  sendText(params: FscpV2HostSendTextParams): Promise<FscpV2HostSent> {
    this.sends.push(params);
    if (this.sendError !== null) {
      return Promise.reject(this.sendError);
    }
    return Promise.resolve({ messageUuid: params.messageUuid, wire: "fscp2:test-wire" });
  }
}

/**
 * Stateful fake of the two device-list reads and the pre-key lease: it derives each leased
 * bundle from the request body and the recipient's epoch, and records every call.
 */
class FakeV2Server {
  readonly calls: RecordedHttpCall[] = [];
  readonly leaseBodies: Record<string, unknown>[] = [];

  ownDevices: DeviceList = {
    devices: [LOCAL_DEVICE_REF, OTHER_DEVICE_REF],
    primaryKeyEpochId: OWN_EPOCH,
  };
  peerDevices: DeviceList = {
    devices: [PEER_DEVICE_A_REF, PEER_DEVICE_B_REF],
    primaryKeyEpochId: PEER_EPOCH,
  };
  ownDevicesFailure: Failure | null = null;
  peerDevicesFailure: Failure | null = null;
  leaseFailure: Failure | null = null;
  leaseReservedByDeviceUuid: string | null = null;

  private leaseCount = 0;

  readonly fetch = async (path: string, init?: RequestInit): Promise<Response> => {
    const method = init?.method ?? "GET";
    const body = this.parseBody(init);
    this.calls.push({ body, method, path });

    const devicesMatch = DEVICES_PATH.exec(path);
    if (devicesMatch !== null && method === "GET") {
      return this.respondDevices(decodeURIComponent(devicesMatch[1]));
    }

    const leaseMatch = LEASE_PATH.exec(path);
    if (leaseMatch !== null && method === "POST") {
      return this.respondLease(body, decodeURIComponent(leaseMatch[2]));
    }

    return jsonResponse({ code: "unexpected_request" }, 500);
  };

  devicesReads(userUuid: string): number {
    const path = `/api/messaging/e2e/users/${userUuid}/devices`;
    return this.calls.filter((call) => call.method === "GET" && call.path === path).length;
  }

  private deviceList(userUuid: string): DeviceList | null {
    if (normalizeId(userUuid) === OWNER) return this.ownDevices;
    if (normalizeId(userUuid) === PEER) return this.peerDevices;
    return null;
  }

  private respondDevices(userUuid: string): Response {
    if (normalizeId(userUuid) === OWNER && this.ownDevicesFailure !== null) {
      return jsonResponse({ code: this.ownDevicesFailure.code }, this.ownDevicesFailure.status);
    }
    if (normalizeId(userUuid) === PEER && this.peerDevicesFailure !== null) {
      return jsonResponse({ code: this.peerDevicesFailure.code }, this.peerDevicesFailure.status);
    }
    const list = this.deviceList(userUuid);
    if (list === null) {
      return jsonResponse({ code: "messaging.e2e.users.unknown" }, 404);
    }
    return jsonResponse(list);
  }

  private respondLease(
    body: Record<string, unknown> | null,
    senderDeviceUuid: string,
  ): Response {
    if (this.leaseFailure !== null) {
      return jsonResponse({ code: this.leaseFailure.code }, this.leaseFailure.status);
    }
    if (body === null) {
      return jsonResponse({ code: "malformed_lease_body" }, 400);
    }
    const { recipientDeviceKeyId, recipientDeviceUuid, recipientUserUuid } = body;
    if (
      typeof recipientUserUuid !== "string" ||
      typeof recipientDeviceUuid !== "string" ||
      typeof recipientDeviceKeyId !== "string"
    ) {
      return jsonResponse({ code: "malformed_lease_body" }, 400);
    }
    const list = this.deviceList(recipientUserUuid);
    if (list === null || list.primaryKeyEpochId === null) {
      return jsonResponse({ code: "messaging.e2e.prekey.unknown_target" }, 404);
    }

    this.leaseCount += 1;
    this.leaseBodies.push(body);
    return jsonResponse({
      deviceKeyBundle: {
        bundleRevision: 1,
        deviceKeyId: recipientDeviceKeyId,
        deviceUuid: recipientDeviceUuid,
        keyEpochId: list.primaryKeyEpochId,
        previewKey: { ed25519PublicKeyBase64Url: "preview-key" },
        userUuid: recipientUserUuid,
        version: 2,
      },
      lease: {
        expiresAt: LEASE_EXPIRES_AT,
        leaseId: `lease-${this.leaseCount}`,
        preKeyId: `opk-${this.leaseCount}`,
        reservedByDeviceUuid: this.leaseReservedByDeviceUuid ?? senderDeviceUuid,
      },
    });
  }

  private parseBody(init: RequestInit | undefined): Record<string, unknown> | null {
    if (init?.body === undefined) return null;
    const parsed: unknown = JSON.parse(String(init.body));
    if (!isRecord(parsed)) throw new Error("the request body is not a JSON object");
    return parsed;
  }
}

function createSut(
  server: FakeV2Server,
  options: Readonly<{ activeBundle?: Record<string, unknown>; sendError?: Error }> = {},
): {
  host: FakeTextSendHost;
  send: (params: V2TextSendParams) => Promise<V2TextSendOutcome>;
} {
  const host = new FakeTextSendHost();
  if (options.activeBundle !== undefined) host.activeBundle = options.activeBundle;
  if (options.sendError !== undefined) host.sendError = options.sendError;
  let issued = 0;
  const send = createV2TextSend(host, {
    fetchImpl: server.fetch,
    newIdempotencyKey: () => {
      issued += 1;
      return `idempotency-${issued}`;
    },
    now: () => NOW,
  }).send;
  return { host, send };
}

describe("createV2TextSend", () => {
  it("composes a non-self send from peer devices and other own devices", async () => {
    const server = new FakeV2Server();
    const { host, send } = createSut(server);

    const outcome = await send(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "sent",
      messageUuid: MESSAGE,
      wire: "fscp2:test-wire",
    });
    expect(host.bundleOwners).toEqual([OWNER]);

    expect(server.leaseBodies).toEqual([
      {
        idempotencyKey: "idempotency-1",
        recipientDeviceKeyId: PEER_DEVICE_A_KEY,
        recipientDeviceUuid: PEER_DEVICE_A,
        recipientUserUuid: PEER,
      },
      {
        idempotencyKey: "idempotency-2",
        recipientDeviceKeyId: PEER_DEVICE_B_KEY,
        recipientDeviceUuid: PEER_DEVICE_B,
        recipientUserUuid: PEER,
      },
      {
        idempotencyKey: "idempotency-3",
        recipientDeviceKeyId: OTHER_DEVICE_KEY,
        recipientDeviceUuid: OTHER_DEVICE,
        recipientUserUuid: OWNER,
      },
    ]);
    expect(new Set(server.leaseBodies.map((body) => body.idempotencyKey)).size).toBe(3);
    expect(server.calls.map((call) => `${call.method} ${call.path}`)).toEqual([
      `GET /api/messaging/e2e/users/${OWNER}/devices`,
      `GET /api/messaging/e2e/users/${PEER}/devices`,
      `POST /api/messaging/e2e/epochs/${OWN_EPOCH}/devices/${LOCAL_DEVICE}/pre-key`,
      `POST /api/messaging/e2e/epochs/${OWN_EPOCH}/devices/${LOCAL_DEVICE}/pre-key`,
      `POST /api/messaging/e2e/epochs/${OWN_EPOCH}/devices/${LOCAL_DEVICE}/pre-key`,
    ]);

    expect(host.sends).toHaveLength(1);
    const sent = host.sends[0];
    expect(sent.ownerUserUuid).toBe(OWNER);
    expect(sent.conversationUuid).toBe(CONVERSATION);
    expect(sent.keyEpochId).toBe(OWN_EPOCH);
    expect(sent.senderDeviceUuid).toBe(LOCAL_DEVICE);
    expect(sent.senderDevices).toEqual([
      { deviceKeyId: LOCAL_DEVICE_KEY, deviceUuid: LOCAL_DEVICE, userUuid: OWNER },
      { deviceKeyId: OTHER_DEVICE_KEY, deviceUuid: OTHER_DEVICE, userUuid: OWNER },
    ]);
    expect(sent.receiverDevices).toEqual([
      { deviceKeyId: PEER_DEVICE_A_KEY, deviceUuid: PEER_DEVICE_A, userUuid: PEER },
      { deviceKeyId: PEER_DEVICE_B_KEY, deviceUuid: PEER_DEVICE_B, userUuid: PEER },
    ]);
    expect(sent.recipients.map((plan) => [plan.userUuid, plan.deviceUuid])).toEqual([
      [PEER, PEER_DEVICE_A],
      [PEER, PEER_DEVICE_B],
      [OWNER, OTHER_DEVICE],
    ]);
    expect(sent.recipients.map((plan) => plan.oneTimePreKeyId)).toEqual([
      "opk-1",
      "opk-2",
      "opk-3",
    ]);
    expect(sent.recipients.some((plan) => plan.deviceUuid === LOCAL_DEVICE)).toBe(false);
    expect(sent.text).toBe("hello");
    expect(sent.messageUuid).toBe(MESSAGE);
    expect(sent.messageKeyId).toBe(MESSAGE_KEY);
    expect(sent.clientCreatedAt).toBe(CLIENT_CREATED_AT);
    expect(sent.replyTo).toEqual(REPLY_TO);
  });

  it("prepares every own device once for a self-DM", async () => {
    const server = new FakeV2Server();
    const { host, send } = createSut(server);

    const outcome = await send({ ...BASE_PARAMS, recipientUserUuid: OWNER });

    expect(outcome).toEqual({
      kind: "sent",
      messageUuid: MESSAGE,
      wire: "fscp2:test-wire",
    });
    expect(server.devicesReads(OWNER)).toBe(1);
    expect(server.leaseBodies.map((body) => body.recipientUserUuid)).toEqual([OWNER, OWNER]);
    expect(server.leaseBodies.map((body) => body.recipientDeviceUuid)).toEqual([
      LOCAL_DEVICE,
      OTHER_DEVICE,
    ]);

    expect(host.sends).toHaveLength(1);
    const sent = host.sends[0];
    expect(sent.receiverDevices).toEqual([
      { deviceKeyId: LOCAL_DEVICE_KEY, deviceUuid: LOCAL_DEVICE, userUuid: OWNER },
      { deviceKeyId: OTHER_DEVICE_KEY, deviceUuid: OTHER_DEVICE, userUuid: OWNER },
    ]);
    expect(sent.recipients.map((plan) => plan.deviceUuid)).toEqual([LOCAL_DEVICE, OTHER_DEVICE]);
    expect(sent.senderDevices).toEqual(sent.receiverDevices);
  });

  it("refuses when the owner has no primary epoch", async () => {
    const server = new FakeV2Server();
    server.ownDevices = {
      devices: [LOCAL_DEVICE_REF, OTHER_DEVICE_REF],
      primaryKeyEpochId: null,
    };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "bundle",
      reason: "own-devices",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
    expect(server.calls.map((call) => `${call.method} ${call.path}`)).toEqual([
      `GET /api/messaging/e2e/users/${OWNER}/devices`,
    ]);
  });

  it("refuses when the owner has no active devices", async () => {
    const server = new FakeV2Server();
    server.ownDevices = { devices: [], primaryKeyEpochId: OWN_EPOCH };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "bundle",
      reason: "own-devices",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
  });

  it("refuses when the local device is absent from the owner's list", async () => {
    const server = new FakeV2Server();
    server.ownDevices = {
      devices: [OTHER_DEVICE_REF],
      primaryKeyEpochId: OWN_EPOCH,
    };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "bundle",
      reason: "own-device",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
  });

  it("refuses when the server primary epoch differs from the bundle epoch", async () => {
    const server = new FakeV2Server();
    server.ownDevices = {
      devices: [LOCAL_DEVICE_REF, OTHER_DEVICE_REF],
      primaryKeyEpochId: "epoch-other",
    };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "bundle",
      reason: "own-epoch",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
  });

  it("maps an own-device list failure to rejected own-devices", async () => {
    const server = new FakeV2Server();
    server.ownDevicesFailure = {
      code: "messaging.e2e.devices.unavailable",
      status: 503,
    };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "rejected",
      stage: "own-devices",
      status: 503,
      code: "messaging.e2e.devices.unavailable",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
  });

  it("maps a peer-device list failure to rejected recipient-devices", async () => {
    const server = new FakeV2Server();
    server.peerDevicesFailure = {
      code: "messaging.e2e.users.not_found",
      status: 404,
    };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "rejected",
      stage: "recipient-devices",
      status: 404,
      code: "messaging.e2e.users.not_found",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
    expect(server.calls.map((call) => `${call.method} ${call.path}`)).toEqual([
      `GET /api/messaging/e2e/users/${OWNER}/devices`,
      `GET /api/messaging/e2e/users/${PEER}/devices`,
    ]);
  });

  it("maps a lease failure to rejected recipient-lease", async () => {
    const server = new FakeV2Server();
    server.leaseFailure = {
      code: "messaging.e2e.pre_keys.exhausted",
      status: 409,
    };
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "rejected",
      stage: "recipient-lease",
      status: 409,
      code: "messaging.e2e.pre_keys.exhausted",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toEqual([]);
    expect(server.calls.filter((call) => call.method === "POST")).toHaveLength(1);
  });

  it("refuses an active bundle that names another device without HTTP", async () => {
    const server = new FakeV2Server();
    const { host, send } = createSut(server, {
      activeBundle: { ...ACTIVE_BUNDLE, deviceUuid: "device-intruder" },
    });

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "bundle",
      reason: "own-bundle",
    });

    expect(host.bundleOwners).toEqual([OWNER]);
    expect(host.sends).toEqual([]);
    expect(server.calls).toEqual([]);
  });

  it("passes a lease-owner bundle refusal through without sending", async () => {
    const server = new FakeV2Server();
    server.leaseReservedByDeviceUuid = "device-intruder";
    const { host, send } = createSut(server);

    await expect(send(BASE_PARAMS)).resolves.toEqual({
      kind: "bundle",
      reason: "lease-owner",
    });

    expect(host.sends).toEqual([]);
    expect(server.leaseBodies).toHaveLength(1);
  });

  it("propagates a host send failure unchanged", async () => {
    const sendError = new TypeError("host unavailable");
    const { send } = createSut(new FakeV2Server(), { sendError });

    await expect(send(BASE_PARAMS)).rejects.toBe(sendError);
  });

  it("refuses blank params before any host or HTTP call", async () => {
    const server = new FakeV2Server();
    const { host, send } = createSut(server);
    const invalidParams: V2TextSendParams[] = [
      { ...BASE_PARAMS, ownerUserUuid: "   " },
      { ...BASE_PARAMS, conversationUuid: "" },
      { ...BASE_PARAMS, recipientUserUuid: " " },
      { ...BASE_PARAMS, senderDeviceUuid: "" },
      { ...BASE_PARAMS, messageUuid: " " },
      { ...BASE_PARAMS, messageKeyId: "" },
      { ...BASE_PARAMS, clientCreatedAt: " " },
      {
        ...BASE_PARAMS,
        replyTo: { authorDisplayName: " ", messageUuid: MESSAGE, preview: "earlier" },
      },
    ];

    for (const params of invalidParams) {
      await expect(send(params)).resolves.toEqual({ kind: "bundle", reason: "params" });
    }

    expect(host.bundleOwners).toEqual([]);
    expect(host.sends).toEqual([]);
    expect(server.calls).toEqual([]);
  });
});
