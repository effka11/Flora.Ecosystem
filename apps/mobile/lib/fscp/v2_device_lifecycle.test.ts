/**
 * End-to-end integration test of the v2 device lifecycle through the real host composition.
 *
 * `createV2DeviceHost` runs with the default HTTP adapters over one stateful fake fetch and with
 * fake FFI commands, so the portable enrollment, approval and activation choreographers execute
 * against a server that keeps the pending and active bundles, the approval record and the active
 * device list. Only the network and the native bridge are fake; production code is untouched.
 */

import { describe, expect, it } from "vitest";

import type {
  FscpV2DeviceApprovalDto,
  FscpV2DeviceBundlesDto,
  FscpV2DeviceBundlesRequest,
  FscpV2MaterialEnsureRequest,
  FscpV2MaterialStateDto,
  FscpV2SignDeviceApprovalRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import { createV2DeviceHost, type V2DeviceHostCommands } from "./v2_device_host";

const OWNER = "7f0c2a54-6a8e-4c1d-9b3f-2d5e8a1b4c60";
const NEW_DEVICE = "c1d2e3f4-a5b6-4c7d-8e9f-0a1b2c3d4e5f";
const APPROVER_DEVICE = "a9b8c7d6-e5f4-4a3b-9c2d-1e0f9a8b7c6d";
const APPROVER_KEY_ID = "1b2c3d4e-5f6a-4b7c-8d9e-0f1a2b3c4d5e";
const KEY_EPOCH = "epoch-2026-12";
const DEVICE_KEY_ID = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";
const SIGNED_PRE_KEY = "f0e1d2c3-b4a5-4968-8776-655443322110";
/** Sixteen unique UUIDv4-shaped one-time pre-key ids, one per enrolled device. */
const OPK = Array.from(
  { length: 16 },
  (_, index) => `00000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
);
const APPROVAL_SIGNATURE_ED25519 = "approval-ed25519";
const APPROVAL_SIGNATURE_ML_DSA65 = "approval-ml-dsa65";
const APPROVAL_TOKEN = "approval-token";
const APPROVAL_TOKEN_EXPIRES_AT = "2026-12-07T12:00:00.000Z";
const APPROVED_AT = "2026-12-07T00:00:00.000Z";

const DEVICES_PATH = `/api/messaging/e2e/users/${OWNER}/devices`;
const BUNDLE_PATH = `/api/messaging/e2e/epochs/${KEY_EPOCH}/devices/${NEW_DEVICE}/bundle`;
const APPROVE_PATH = `/api/messaging/e2e/epochs/${KEY_EPOCH}/devices/${NEW_DEVICE}/approve`;
const APPROVAL_PATH = `/api/messaging/devices/${NEW_DEVICE}/approve`;

const ACTIVATION_PARAMS = {
  ownerUserUuid: OWNER,
  deviceUuid: NEW_DEVICE,
  keyEpochId: KEY_EPOCH,
};

/** The §3.2 pending bundle the native layer preserves for an unapproved device. */
const PENDING_BUNDLE: Record<string, unknown> = {
  version: 2,
  bundleRevision: 1,
  deviceKeyId: DEVICE_KEY_ID,
  userUuid: OWNER,
  deviceUuid: NEW_DEVICE,
  keyEpochId: KEY_EPOCH,
  oneTimePreKeys: [
    { preKeyId: OPK[0], dhPublicKeyBase64Url: "dh", mlKemPublicKeyBase64Url: "kem" },
  ],
  previewKey: null,
  signedPreKeyId: SIGNED_PRE_KEY,
  signedPreKeyDhPublicKeyBase64Url: "spk-dh",
  signedPreKeyMlKemPublicKeyBase64Url: "spk-kem",
  identityDhPublicKeyBase64Url: "id-dh",
  signingEd25519PublicKeyBase64Url: "sign-ed",
  signingMlDsa65PublicKeyBase64Url: "sign-ml",
  deviceSignature: { ed25519Base64Url: "sig-ed", mlDsa65Base64Url: "sig-ml" },
};

/** The §3.2 active bundle: the same block plus the account identity and its signatures. */
const ACTIVE_BUNDLE: Record<string, unknown> = {
  ...PENDING_BUNDLE,
  accountIdentity: {
    ed25519PublicKeyBase64Url: "acct-ed",
    mlDsa65PublicKeyBase64Url: "acct-ml",
    signature: {
      ed25519Base64Url: "acct-sig-ed",
      mlDsa65Base64Url: "acct-sig-ml",
    },
  },
};

/** The six fields of `ApproveDeviceV2RequestDto` (§3.4). */
const APPROVAL_BODY: Record<string, unknown> = {
  approvingDeviceUuid: APPROVER_DEVICE,
  approvalSignatureBase64Url: APPROVAL_SIGNATURE_ED25519,
  approvalMlDsa65SignatureBase64Url: APPROVAL_SIGNATURE_ML_DSA65,
  newDeviceKeyId: DEVICE_KEY_ID,
  newDeviceSigningEd25519PublicKeyBase64Url: "sign-ed",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "sign-ml",
};

type ActiveDevice = Readonly<{ deviceUuid: string; deviceKeyId: string }>;

type HttpCall = Readonly<{
  method: string;
  path: string;
  body: unknown;
  status: number;
}>;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function hasAccountIdentity(body: unknown): boolean {
  return isRecord(body) && Object.prototype.hasOwnProperty.call(body, "accountIdentity");
}

function parseJsonBody(raw: BodyInit | null | undefined): unknown {
  if (raw === undefined || raw === null) return null;
  const parsed: unknown = JSON.parse(String(raw));
  return parsed;
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function noContentResponse(): Response {
  return new Response(null, { status: 204 });
}

/** UUID-like ids compare case-insensitively, matching the native canonicalization. */
function matchesId(value: string | undefined, expected: string): boolean {
  return value !== undefined && value.trim().toLowerCase() === expected.trim().toLowerCase();
}

function isDevicesPath(segments: readonly string[]): boolean {
  return (
    segments.length === 6 &&
    segments[0] === "api" &&
    segments[1] === "messaging" &&
    segments[2] === "e2e" &&
    segments[3] === "users" &&
    matchesId(segments[4], OWNER) &&
    segments[5] === "devices"
  );
}

function isBundlePath(segments: readonly string[]): boolean {
  return (
    segments.length === 8 &&
    segments[0] === "api" &&
    segments[1] === "messaging" &&
    segments[2] === "e2e" &&
    segments[3] === "epochs" &&
    matchesId(segments[4], KEY_EPOCH) &&
    segments[5] === "devices" &&
    matchesId(segments[6], NEW_DEVICE) &&
    segments[7] === "bundle"
  );
}

function isApprovePostPath(segments: readonly string[]): boolean {
  return (
    segments.length === 8 &&
    segments[0] === "api" &&
    segments[1] === "messaging" &&
    segments[2] === "e2e" &&
    segments[3] === "epochs" &&
    matchesId(segments[4], KEY_EPOCH) &&
    segments[5] === "devices" &&
    matchesId(segments[6], NEW_DEVICE) &&
    segments[7] === "approve"
  );
}

function isApprovalGetPath(segments: readonly string[]): boolean {
  return (
    segments.length === 5 &&
    segments[0] === "api" &&
    segments[1] === "messaging" &&
    segments[2] === "devices" &&
    matchesId(segments[3], NEW_DEVICE) &&
    segments[4] === "approve"
  );
}

/**
 * One stateful fake of the v2 device endpoints. Every route mutates the server state the way the
 * real handlers do, and any request outside the frozen lifecycle throws so the test fails loudly.
 */
class FakeV2Server {
  pendingBundle: Record<string, unknown> | null = null;
  activeBundle: Record<string, unknown> | null = null;
  approval: Record<string, unknown> | null = null;
  activeDevices: ActiveDevice[] = [
    { deviceUuid: APPROVER_DEVICE, deviceKeyId: APPROVER_KEY_ID },
  ];
  primaryKeyEpochId: string | null = KEY_EPOCH;
  readonly calls: HttpCall[] = [];

  readonly fetch = async (path: string, init?: RequestInit): Promise<Response> => {
    const method = init?.method ?? "GET";
    const body = parseJsonBody(init?.body);
    const response = this.route(method, path, body);
    this.calls.push({ method, path, body, status: response.status });
    return response;
  };

  private route(method: string, path: string, body: unknown): Response {
    const segments = path.split("/").filter((segment) => segment.length > 0);

    if (method === "GET" && isDevicesPath(segments)) {
      return jsonResponse({
        primaryKeyEpochId: this.primaryKeyEpochId,
        devices: this.activeDevices,
      });
    }
    if (method === "PUT" && isBundlePath(segments)) {
      return this.putBundle(body);
    }
    if (method === "POST" && isApprovePostPath(segments)) {
      return this.postApproval(body);
    }
    if (method === "GET" && isApprovalGetPath(segments)) {
      return this.getApproval();
    }
    throw new Error(`unexpected request ${method} ${path}`);
  }

  private putBundle(body: unknown): Response {
    if (!isRecord(body)) {
      throw new Error("the bundle PUT body must be a JSON object");
    }
    if (!hasAccountIdentity(body)) {
      this.pendingBundle = body;
      return noContentResponse();
    }
    if (this.approval === null) {
      return jsonResponse({}, 400);
    }
    if (this.activeBundle !== null) {
      return jsonResponse({ code: "messaging.e2e.devices.bundle_revision_conflict" }, 409);
    }
    this.activeBundle = body;
    const alreadyListed = this.activeDevices.some((device) => matchesId(device.deviceUuid, NEW_DEVICE));
    if (!alreadyListed) {
      this.activeDevices.push({ deviceUuid: NEW_DEVICE, deviceKeyId: DEVICE_KEY_ID });
    }
    return noContentResponse();
  }

  private postApproval(body: unknown): Response {
    if (!isRecord(body)) {
      throw new Error("the approve POST body must be a JSON object");
    }
    this.approval = body;
    return jsonResponse({
      deviceUuid: NEW_DEVICE,
      trustedDeviceApprovalToken: APPROVAL_TOKEN,
      trustedDeviceApprovalTokenExpiresAt: APPROVAL_TOKEN_EXPIRES_AT,
    });
  }

  private getApproval(): Response {
    if (this.approval === null) {
      return jsonResponse({ code: "messaging.e2e.devices.approval_not_found" }, 404);
    }
    const approval = this.approval;
    return jsonResponse({
      approvingDeviceUuid: approval.approvingDeviceUuid,
      newDeviceKeyId: approval.newDeviceKeyId,
      newDeviceSigningEd25519PublicKeyBase64Url:
        approval.newDeviceSigningEd25519PublicKeyBase64Url,
      newDeviceSigningMlDsa65PublicKeyBase64Url:
        approval.newDeviceSigningMlDsa65PublicKeyBase64Url,
      approvalSignatureBase64Url: approval.approvalSignatureBase64Url,
      approvalMlDsa65SignatureBase64Url: approval.approvalMlDsa65SignatureBase64Url,
      approvedAt: APPROVED_AT,
    });
  }
}

type RecordedCommand =
  | Readonly<{ name: "ensureMaterial"; request: FscpV2MaterialEnsureRequest }>
  | Readonly<{ name: "deviceBundles"; request: FscpV2DeviceBundlesRequest }>
  | Readonly<{ name: "signDeviceApproval"; request: FscpV2SignDeviceApprovalRequest }>;

/** Fake native bridge: material for the requested epoch, the frozen bundles and an approval. */
class FakeV2Commands implements V2DeviceHostCommands {
  readonly calls: RecordedCommand[] = [];

  ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto> {
    this.calls.push({ name: "ensureMaterial", request });
    return Promise.resolve({
      requestId: 1,
      ownerUserUuid: request.ownerUserUuid,
      deviceUuid: request.deviceUuid,
      keyEpochId: request.keyEpochId,
      deviceKeyId: DEVICE_KEY_ID,
      hasMaterial: true,
    });
  }

  deviceBundles(request: FscpV2DeviceBundlesRequest): Promise<FscpV2DeviceBundlesDto> {
    this.calls.push({ name: "deviceBundles", request });
    return Promise.resolve({
      requestId: 1,
      pendingBundle: PENDING_BUNDLE,
      activeBundle: ACTIVE_BUNDLE,
    });
  }

  signDeviceApproval(
    request: FscpV2SignDeviceApprovalRequest,
  ): Promise<FscpV2DeviceApprovalDto> {
    this.calls.push({ name: "signDeviceApproval", request });
    return Promise.resolve({
      requestId: 1,
      approvingDeviceUuid: request.approvingDeviceUuid,
      approvalSignatureBase64Url: APPROVAL_SIGNATURE_ED25519,
      approvalMlDsa65SignatureBase64Url: APPROVAL_SIGNATURE_ML_DSA65,
    });
  }
}

const server = new FakeV2Server();
const commands = new FakeV2Commands();
const host = createV2DeviceHost(commands, { fetchImpl: server.fetch });

describe("v2 device lifecycle through the host composition", () => {
  it("enrolls the new device and stores only its pending bundle", async () => {
    const outcome = await host.enrollDevice({
      ownerUserUuid: OWNER,
      deviceUuid: NEW_DEVICE,
      signedPreKeyId: SIGNED_PRE_KEY,
      oneTimePreKeyIds: OPK,
    });

    expect(outcome).toEqual({ kind: "pending" });
    expect(server.pendingBundle).toEqual(PENDING_BUNDLE);
    expect(server.calls.map(({ method, path }) => [method, path])).toEqual([
      ["GET", DEVICES_PATH],
      ["PUT", BUNDLE_PATH],
    ]);
    expect(hasAccountIdentity(server.calls[1].body)).toBe(false);
    expect(server.calls[1].body).toEqual(PENDING_BUNDLE);

    expect(commands.calls).toContainEqual({
      name: "ensureMaterial",
      request: {
        ownerUserUuid: OWNER,
        deviceUuid: NEW_DEVICE,
        keyEpochId: KEY_EPOCH,
        signedPreKeyId: SIGNED_PRE_KEY,
        oneTimePreKeyIds: OPK,
      },
    });
  });

  it("reports not-approved before the approval exists and uploads nothing", async () => {
    const callsBefore = server.calls.length;

    const outcome = await host.activateDevice(ACTIVATION_PARAMS);

    expect(outcome).toEqual({ kind: "not-approved" });
    expect(server.activeBundle).toBeNull();
    expect(server.calls.slice(callsBefore).map(({ method, path, status }) => [
      method,
      path,
      status,
    ])).toEqual([["GET", APPROVAL_PATH, 404]]);
  });

  it("approves the new device with the six-field body signed as an active device", async () => {
    const callsBefore = server.calls.length;

    const outcome = await host.approveDevice({
      ownerUserUuid: OWNER,
      approvingDeviceUuid: APPROVER_DEVICE,
      keyEpochId: KEY_EPOCH,
      newDeviceUuid: NEW_DEVICE,
      newDeviceKeyId: DEVICE_KEY_ID,
      newDeviceSigningEd25519PublicKeyBase64Url: "sign-ed",
      newDeviceSigningMlDsa65PublicKeyBase64Url: "sign-ml",
    });

    expect(outcome).toEqual({
      kind: "approved",
      deviceUuid: NEW_DEVICE,
      approvalToken: APPROVAL_TOKEN,
      approvalTokenExpiresAt: APPROVAL_TOKEN_EXPIRES_AT,
    });
    expect(server.calls.slice(callsBefore).map(({ method, path, status }) => [
      method,
      path,
      status,
    ])).toEqual([
      ["GET", DEVICES_PATH, 200],
      ["POST", APPROVE_PATH, 200],
    ]);

    const approvePost = server.calls[server.calls.length - 1];
    expect(approvePost.body).toEqual(APPROVAL_BODY);
    if (!isRecord(approvePost.body)) {
      throw new Error("the approve POST body must be a JSON object");
    }
    expect(Object.keys(approvePost.body)).toHaveLength(6);
    expect(server.approval).toEqual(APPROVAL_BODY);

    expect(commands.calls).toContainEqual({
      name: "signDeviceApproval",
      request: {
        ownerUserUuid: OWNER,
        approvingDeviceUuid: APPROVER_DEVICE,
        approvingDeviceStatus: "active",
        keyEpochId: KEY_EPOCH,
        newDeviceUuid: NEW_DEVICE,
        newDeviceKeyId: DEVICE_KEY_ID,
        newDeviceSigningEd25519PublicKeyBase64Url: "sign-ed",
        newDeviceSigningMlDsa65PublicKeyBase64Url: "sign-ml",
      },
    });
  });

  it("activates the approved device and uploads the active bundle verbatim", async () => {
    const callsBefore = server.calls.length;

    const outcome = await host.activateDevice(ACTIVATION_PARAMS);

    expect(outcome).toEqual({ kind: "active" });
    expect(server.calls.slice(callsBefore).map(({ method, path, status }) => [
      method,
      path,
      status,
    ])).toEqual([
      ["GET", APPROVAL_PATH, 200],
      ["PUT", BUNDLE_PATH, 204],
    ]);

    const activePut = server.calls[server.calls.length - 1];
    expect(activePut.body).toEqual(ACTIVE_BUNDLE);
    expect(hasAccountIdentity(activePut.body)).toBe(true);
    expect(server.activeBundle).toEqual(ACTIVE_BUNDLE);
    expect(server.activeDevices).toContainEqual({
      deviceUuid: NEW_DEVICE,
      deviceKeyId: DEVICE_KEY_ID,
    });
  });

  it("resolves the repeated activation conflict through one active-device read", async () => {
    const callsBefore = server.calls.length;

    const outcome = await host.activateDevice(ACTIVATION_PARAMS);

    expect(outcome).toEqual({ kind: "active" });
    expect(server.calls.slice(callsBefore).map(({ method, path, status }) => [
      method,
      path,
      status,
    ])).toEqual([
      ["GET", APPROVAL_PATH, 200],
      ["PUT", BUNDLE_PATH, 409],
      ["GET", DEVICES_PATH, 200],
    ]);

    const newDeviceEntries = server.activeDevices.filter((device) =>
      matchesId(device.deviceUuid, NEW_DEVICE),
    );
    expect(newDeviceEntries).toHaveLength(1);
  });

  it("keeps one exact call sequence and no pending PUT after activation", () => {
    expect(server.calls.map(({ method, path }) => `${method} ${path}`)).toEqual([
      `GET ${DEVICES_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `GET ${DEVICES_PATH}`,
      `POST ${APPROVE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `GET ${DEVICES_PATH}`,
    ]);

    const putHasAccountIdentity = server.calls
      .filter(({ method }) => method === "PUT")
      .map(({ body }) => hasAccountIdentity(body));
    expect(putHasAccountIdentity).toEqual([false, true, true]);
    expect(server.pendingBundle).toEqual(PENDING_BUNDLE);
    expect(server.activeBundle).toEqual(ACTIVE_BUNDLE);

    expect(commands.calls.map(({ name }) => name)).toEqual([
      "ensureMaterial",
      "deviceBundles",
      "signDeviceApproval",
      "deviceBundles",
      "deviceBundles",
    ]);
  });
});
