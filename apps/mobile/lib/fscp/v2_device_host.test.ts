import { describe, expect, it } from "vitest";

import type {
  FscpV2DeviceApprovalDto,
  FscpV2DeviceBundlesDto,
  FscpV2DeviceBundlesRequest,
  FscpV2MaterialEnsureRequest,
  FscpV2MaterialStateDto,
  FscpV2SignDeviceApprovalRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import type { FscpV2ApproveApi } from "../../modules/flora_client_ffi/src/v2_approve";
import type { FscpV2ActivationApi } from "../../modules/flora_client_ffi/src/v2_activation";
import {
  createV2DeviceHost,
  FscpV2HostError,
  type FscpV2ActivationParams,
  type FscpV2ApproveParams,
  type FscpV2EnrollmentParams,
  type V2DeviceHost,
  type V2DeviceHostCommands,
  type V2EnrollmentFetch,
} from "./v2_device_host";

const OWNER_USER_UUID = "owner-1";
const DEVICE_UUID = "device-new";
const DEVICE_KEY_ID = "device-key-new";
const KEY_EPOCH_ID = "epoch-1";
const APPROVING_DEVICE_UUID = "device-approver";
const APPROVING_DEVICE_KEY_ID = "device-key-approver";
const SIGNED_PRE_KEY_ID = "spk-1";
const ONE_TIME_PRE_KEY_IDS = Array.from({ length: 16 }, (_, index) => `opk-${index + 1}`);
const ED25519_SIGNING_KEY = "signing-ed25519";
const ML_DSA65_SIGNING_KEY = "signing-ml-dsa65";

const ENROLL_PARAMS: FscpV2EnrollmentParams = {
  ownerUserUuid: OWNER_USER_UUID,
  deviceUuid: DEVICE_UUID,
  signedPreKeyId: SIGNED_PRE_KEY_ID,
  oneTimePreKeyIds: ONE_TIME_PRE_KEY_IDS,
};

const APPROVE_PARAMS: FscpV2ApproveParams = {
  ownerUserUuid: OWNER_USER_UUID,
  approvingDeviceUuid: APPROVING_DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
  newDeviceUuid: DEVICE_UUID,
  newDeviceKeyId: DEVICE_KEY_ID,
  newDeviceSigningEd25519PublicKeyBase64Url: ED25519_SIGNING_KEY,
  newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA65_SIGNING_KEY,
};

const ACTIVE_MATERIAL: FscpV2MaterialStateDto = {
  deviceKeyId: DEVICE_KEY_ID,
  deviceUuid: DEVICE_UUID,
  hasMaterial: true,
  keyEpochId: KEY_EPOCH_ID,
  ownerUserUuid: OWNER_USER_UUID,
  requestId: 101,
};

const PENDING_BUNDLE: Record<string, unknown> = {
  bundleRevision: 1,
  deviceKeyId: DEVICE_KEY_ID,
  deviceUuid: DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
  oneTimePreKeys: [{ preKeyId: "opk-1" }],
  previewKey: null,
  userUuid: OWNER_USER_UUID,
  version: 2,
};

const ACTIVE_BUNDLE: Record<string, unknown> = {
  bundleRevision: 2,
  deviceKeyId: DEVICE_KEY_ID,
  deviceUuid: DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
  userUuid: OWNER_USER_UUID,
  version: 2,
};

const ACTIVATION_PARAMS: FscpV2ActivationParams = {
  ownerUserUuid: OWNER_USER_UUID,
  deviceUuid: DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
};

/** The §3.2 active bundle the native layer returns for an approved device. */
const ACTIVATION_BUNDLE: Record<string, unknown> = {
  bundleRevision: 1,
  deviceKeyId: DEVICE_KEY_ID,
  deviceUuid: DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
  userUuid: OWNER_USER_UUID,
  version: 2,
  accountIdentity: {
    ed25519PublicKeyBase64Url: "account-ed25519",
    mlDsa65PublicKeyBase64Url: "account-ml-dsa65",
    signature: {
      ed25519Base64Url: "account-signature-ed25519",
      mlDsa65Base64Url: "account-signature-ml-dsa65",
    },
  },
};

/** All seven non-blank fields of `DeviceApprovalV2ResponseDto` (§3.4). */
const APPROVAL_RESPONSE_BODY: Record<string, unknown> = {
  approvingDeviceUuid: APPROVING_DEVICE_UUID,
  newDeviceKeyId: DEVICE_KEY_ID,
  newDeviceSigningEd25519PublicKeyBase64Url: ED25519_SIGNING_KEY,
  newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA65_SIGNING_KEY,
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  approvedAt: "2026-12-07T00:00:00.000Z",
};

const APPROVAL_PATH = `/api/messaging/devices/${DEVICE_UUID}/approve`;
const BUNDLE_PATH = `/api/messaging/e2e/epochs/${KEY_EPOCH_ID}/devices/${DEVICE_UUID}/bundle`;
const DEVICES_PATH = `/api/messaging/e2e/users/${OWNER_USER_UUID}/devices`;

const APPROVAL_SIGNATURE: FscpV2DeviceApprovalDto = {
  approvingDeviceUuid: APPROVING_DEVICE_UUID,
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  requestId: 202,
};

const APPROVER_DEVICE = {
  deviceUuid: APPROVING_DEVICE_UUID,
  deviceKeyId: APPROVING_DEVICE_KEY_ID,
};

type RecordedHttpCall = Readonly<{ path: string; init?: RequestInit }>;

type RecordedDeviceCommand =
  | Readonly<{ name: "ensureMaterial"; request: FscpV2MaterialEnsureRequest }>
  | Readonly<{ name: "deviceBundles"; request: FscpV2DeviceBundlesRequest }>
  | Readonly<{ name: "signDeviceApproval"; request: FscpV2SignDeviceApprovalRequest }>;

class FakeDeviceCommands implements V2DeviceHostCommands {
  readonly calls: RecordedDeviceCommand[] = [];
  material: FscpV2MaterialStateDto = ACTIVE_MATERIAL;
  pendingBundle: Record<string, unknown> = PENDING_BUNDLE;
  activeBundle: Record<string, unknown> = ACTIVE_BUNDLE;
  approval: FscpV2DeviceApprovalDto = APPROVAL_SIGNATURE;

  ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto> {
    this.calls.push({ name: "ensureMaterial", request });
    return Promise.resolve(this.material);
  }

  deviceBundles(request: FscpV2DeviceBundlesRequest): Promise<FscpV2DeviceBundlesDto> {
    this.calls.push({ name: "deviceBundles", request });
    return Promise.resolve({
      activeBundle: this.activeBundle,
      pendingBundle: this.pendingBundle,
      requestId: 303,
    });
  }

  signDeviceApproval(
    request: FscpV2SignDeviceApprovalRequest,
  ): Promise<FscpV2DeviceApprovalDto> {
    this.calls.push({ name: "signDeviceApproval", request });
    return Promise.resolve(this.approval);
  }
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function recordingFetch(
  respond: (path: string, init?: RequestInit) => Response | Promise<Response>,
): { fetchImpl: V2EnrollmentFetch; calls: RecordedHttpCall[] } {
  const calls: RecordedHttpCall[] = [];
  const fetchImpl: V2EnrollmentFetch = async (path, init) => {
    calls.push({ path, init });
    return respond(path, init);
  };
  return { fetchImpl, calls };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseJsonObject(raw: unknown): Record<string, unknown> {
  const parsed: unknown = JSON.parse(String(raw));
  if (!isRecord(parsed)) throw new Error("the request body is not a JSON object");
  return parsed;
}

/** Enrollment host whose default adapters answer one primary-epoch read with the given material. */
function createEnrollHost(material: FscpV2MaterialStateDto): {
  host: V2DeviceHost;
  commands: FakeDeviceCommands;
  calls: RecordedHttpCall[];
} {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ primaryKeyEpochId: KEY_EPOCH_ID, devices: [] }),
  );
  const commands = new FakeDeviceCommands();
  commands.material = material;
  return { host: createV2DeviceHost(commands, { fetchImpl }), commands, calls };
}

describe("createV2DeviceHost", () => {
  describe("enrollDevice", () => {
    it("stores the validated pending bundle through the default adapters", async () => {
      const { fetchImpl, calls } = recordingFetch((_path, init) =>
        init?.method === "GET"
          ? jsonResponse({ primaryKeyEpochId: KEY_EPOCH_ID, devices: [] })
          : new Response(null, { status: 204 }),
      );
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({ kind: "pending" });

      expect(calls.map((call) => `${call.init?.method} ${call.path}`)).toEqual([
        `GET /api/messaging/e2e/users/${OWNER_USER_UUID}/devices`,
        `PUT /api/messaging/e2e/epochs/${KEY_EPOCH_ID}/devices/${DEVICE_UUID}/bundle`,
      ]);
      expect(new Headers(calls[1]?.init?.headers).get("Content-Type")).toBe("application/json");
      expect(parseJsonObject(calls[1]?.init?.body)).toEqual(PENDING_BUNDLE);

      expect(commands.calls).toEqual([
        {
          name: "ensureMaterial",
          request: {
            ownerUserUuid: OWNER_USER_UUID,
            deviceUuid: DEVICE_UUID,
            keyEpochId: KEY_EPOCH_ID,
            signedPreKeyId: SIGNED_PRE_KEY_ID,
            oneTimePreKeyIds: ONE_TIME_PRE_KEY_IDS,
          },
        },
        { name: "deviceBundles", request: { ownerUserUuid: OWNER_USER_UUID } },
      ]);
    });

    it("reports needs-bootstrap without an FFI command or a PUT", async () => {
      const { fetchImpl, calls } = recordingFetch(() =>
        jsonResponse({ primaryKeyEpochId: null, devices: [] }),
      );
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({
        kind: "needs-bootstrap",
      });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET"]);
      expect(commands.calls).toEqual([]);
    });

    it("reports rekey-required when the material is absent and PUTs nothing", async () => {
      const { host, commands, calls } = createEnrollHost({
        ...ACTIVE_MATERIAL,
        hasMaterial: false,
        keyEpochId: "",
      });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({
        kind: "rekey-required",
        serverEpoch: KEY_EPOCH_ID,
        localEpoch: "",
      });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET"]);
      expect(commands.calls.map((call) => call.name)).toEqual(["ensureMaterial"]);
    });

    it("reports rekey-required when the material belongs to another epoch and PUTs nothing", async () => {
      const { host, commands, calls } = createEnrollHost({
        ...ACTIVE_MATERIAL,
        keyEpochId: "epoch-old",
      });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({
        kind: "rekey-required",
        serverEpoch: KEY_EPOCH_ID,
        localEpoch: "epoch-old",
      });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET"]);
      expect(commands.calls.map((call) => call.name)).toEqual(["ensureMaterial"]);
    });

    it("reports rekey-required when the material belongs to another device and PUTs nothing", async () => {
      const { host, commands, calls } = createEnrollHost({
        ...ACTIVE_MATERIAL,
        deviceUuid: "device-other",
      });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({
        kind: "rekey-required",
        serverEpoch: KEY_EPOCH_ID,
        localEpoch: KEY_EPOCH_ID,
      });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET"]);
      expect(commands.calls.map((call) => call.name)).toEqual(["ensureMaterial"]);
    });
  });

  describe("approveDevice", () => {
    it("posts the six-field approval through the default adapters", async () => {
      const { fetchImpl, calls } = recordingFetch((_path, init) =>
        init?.method === "GET"
          ? jsonResponse({ primaryKeyEpochId: KEY_EPOCH_ID, devices: [APPROVER_DEVICE] })
          : jsonResponse({
              deviceUuid: DEVICE_UUID,
              trustedDeviceApprovalToken: "approval-token",
              trustedDeviceApprovalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
            }),
      );
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.approveDevice(APPROVE_PARAMS)).resolves.toEqual({
        kind: "approved",
        deviceUuid: DEVICE_UUID,
        approvalToken: "approval-token",
        approvalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
      });

      expect(calls.map((call) => `${call.init?.method} ${call.path}`)).toEqual([
        `GET /api/messaging/e2e/users/${OWNER_USER_UUID}/devices`,
        `POST /api/messaging/e2e/epochs/${KEY_EPOCH_ID}/devices/${DEVICE_UUID}/approve`,
      ]);
      expect(new Headers(calls[1]?.init?.headers).get("Content-Type")).toBe("application/json");

      const body = parseJsonObject(calls[1]?.init?.body);
      expect(body).toEqual({
        approvingDeviceUuid: APPROVING_DEVICE_UUID,
        approvalSignatureBase64Url: "approval-ed25519",
        approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
        newDeviceKeyId: DEVICE_KEY_ID,
        newDeviceSigningEd25519PublicKeyBase64Url: ED25519_SIGNING_KEY,
        newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA65_SIGNING_KEY,
      });
      expect(Object.keys(body).sort()).toEqual([
        "approvalMlDsa65SignatureBase64Url",
        "approvalSignatureBase64Url",
        "approvingDeviceUuid",
        "newDeviceKeyId",
        "newDeviceSigningEd25519PublicKeyBase64Url",
        "newDeviceSigningMlDsa65PublicKeyBase64Url",
      ]);

      expect(commands.calls).toEqual([
        {
          name: "signDeviceApproval",
          request: {
            ownerUserUuid: OWNER_USER_UUID,
            approvingDeviceUuid: APPROVING_DEVICE_UUID,
            approvingDeviceStatus: "active",
            keyEpochId: KEY_EPOCH_ID,
            newDeviceUuid: DEVICE_UUID,
            newDeviceKeyId: DEVICE_KEY_ID,
            newDeviceSigningEd25519PublicKeyBase64Url: ED25519_SIGNING_KEY,
            newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA65_SIGNING_KEY,
          },
        },
      ]);
    });

    it("reports not-active without signing or posting", async () => {
      const { fetchImpl, calls } = recordingFetch(() =>
        jsonResponse({
          primaryKeyEpochId: KEY_EPOCH_ID,
          devices: [{ deviceUuid: "device-other", deviceKeyId: "device-key-other" }],
        }),
      );
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.approveDevice(APPROVE_PARAMS)).resolves.toEqual({ kind: "not-active" });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET"]);
      expect(commands.calls).toEqual([]);
    });

    it("maps the server signature rejection", async () => {
      const code = "messaging.e2e.devices.approval_signature_invalid";
      const { fetchImpl, calls } = recordingFetch((_path, init) =>
        init?.method === "GET"
          ? jsonResponse({ primaryKeyEpochId: KEY_EPOCH_ID, devices: [APPROVER_DEVICE] })
          : jsonResponse({ code }, 400),
      );
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.approveDevice(APPROVE_PARAMS)).resolves.toEqual({
        kind: "signature-invalid",
        code,
      });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET", "POST"]);
      expect(commands.calls.map((call) => call.name)).toEqual(["signDeviceApproval"]);
    });
  });

  describe("activateDevice", () => {
    it("activates the approved device through the default adapters", async () => {
      const { fetchImpl, calls } = recordingFetch((path, init) => {
        if (init?.method === "GET" && path === APPROVAL_PATH) {
          return jsonResponse(APPROVAL_RESPONSE_BODY);
        }
        if (init?.method === "PUT" && path === BUNDLE_PATH) {
          return new Response(null, { status: 204 });
        }
        throw new Error(`unexpected request: ${init?.method} ${path}`);
      });
      const commands = new FakeDeviceCommands();
      commands.activeBundle = ACTIVATION_BUNDLE;
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.activateDevice(ACTIVATION_PARAMS)).resolves.toEqual({ kind: "active" });

      expect(calls.map((call) => `${call.init?.method} ${call.path}`)).toEqual([
        `GET ${APPROVAL_PATH}`,
        `PUT ${BUNDLE_PATH}`,
      ]);
      expect(new Headers(calls[1]?.init?.headers).get("Content-Type")).toBe("application/json");
      expect(parseJsonObject(calls[1]?.init?.body)).toEqual(ACTIVATION_BUNDLE);

      expect(commands.calls).toEqual([
        { name: "deviceBundles", request: { ownerUserUuid: OWNER_USER_UUID } },
      ]);
    });

    it("reports not-approved without reading or uploading a bundle", async () => {
      const { fetchImpl, calls } = recordingFetch(() =>
        jsonResponse({ code: "messaging.e2e.devices.approval_not_found" }, 404),
      );
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.activateDevice(ACTIVATION_PARAMS)).resolves.toEqual({
        kind: "not-approved",
      });

      expect(calls.map((call) => `${call.init?.method} ${call.path}`)).toEqual([
        `GET ${APPROVAL_PATH}`,
      ]);
      expect(commands.calls).toEqual([]);
    });

    it("reports an invalid bundle without uploading it", async () => {
      const { fetchImpl, calls } = recordingFetch((path, init) => {
        if (init?.method === "GET" && path === APPROVAL_PATH) {
          return jsonResponse(APPROVAL_RESPONSE_BODY);
        }
        throw new Error(`unexpected request: ${init?.method} ${path}`);
      });
      const commands = new FakeDeviceCommands();
      commands.activeBundle = { ...ACTIVATION_BUNDLE, bundleRevision: 2 };
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.activateDevice(ACTIVATION_PARAMS)).resolves.toEqual({
        kind: "invalid-bundle",
        reason: "revision",
      });

      expect(calls.map((call) => call.init?.method)).toEqual(["GET"]);
      expect(commands.calls.map((call) => call.name)).toEqual(["deviceBundles"]);
    });

    it("resolves a revision conflict through the active device list", async () => {
      const { fetchImpl, calls } = recordingFetch((path, init) => {
        if (init?.method === "GET" && path === APPROVAL_PATH) {
          return jsonResponse(APPROVAL_RESPONSE_BODY);
        }
        if (init?.method === "PUT" && path === BUNDLE_PATH) {
          return jsonResponse(
            { code: "messaging.e2e.devices.bundle_revision_conflict" },
            409,
          );
        }
        if (init?.method === "GET" && path === DEVICES_PATH) {
          return jsonResponse({
            primaryKeyEpochId: KEY_EPOCH_ID,
            devices: [{ deviceUuid: DEVICE_UUID.toUpperCase(), deviceKeyId: DEVICE_KEY_ID }],
          });
        }
        throw new Error(`unexpected request: ${init?.method} ${path}`);
      });
      const commands = new FakeDeviceCommands();
      commands.activeBundle = ACTIVATION_BUNDLE;
      const host = createV2DeviceHost(commands, { fetchImpl });

      await expect(host.activateDevice(ACTIVATION_PARAMS)).resolves.toEqual({ kind: "active" });

      expect(calls.map((call) => `${call.init?.method} ${call.path}`)).toEqual([
        `GET ${APPROVAL_PATH}`,
        `PUT ${BUNDLE_PATH}`,
        `GET ${DEVICES_PATH}`,
      ]);
      expect(calls.filter((call) => call.path === DEVICES_PATH)).toHaveLength(1);
    });

    it("uses an injected activation API and never reaches the fetch adapters", async () => {
      let fetchCalls = 0;
      const fetchImpl: V2EnrollmentFetch = async () => {
        fetchCalls += 1;
        throw new Error("the default adapters must not be called");
      };
      const commands = new FakeDeviceCommands();
      commands.activeBundle = ACTIVATION_BUNDLE;
      const activationApi: FscpV2ActivationApi = {
        getApproval: (deviceUuid) => {
          expect(deviceUuid).toBe(DEVICE_UUID);
          return Promise.resolve({ ok: true as const });
        },
        getActiveDevices: () =>
          Promise.resolve({ ok: true as const, primaryKeyEpochId: KEY_EPOCH_ID, devices: [] }),
        putActiveBundle: (params) => {
          expect(params).toEqual({
            keyEpochId: KEY_EPOCH_ID,
            deviceUuid: DEVICE_UUID,
            bundle: ACTIVATION_BUNDLE,
          });
          return Promise.resolve({ ok: true as const });
        },
      };
      const host = createV2DeviceHost(commands, { fetchImpl, activationApi });

      await expect(host.activateDevice(ACTIVATION_PARAMS)).resolves.toEqual({ kind: "active" });

      expect(fetchCalls).toBe(0);
    });

    it("rejects the caller with the unchanged transport error", async () => {
      const transportError = new TypeError("network down");
      const fetchImpl: V2EnrollmentFetch = async () => {
        throw transportError;
      };
      const host = createV2DeviceHost(new FakeDeviceCommands(), { fetchImpl });

      await expect(host.activateDevice(ACTIVATION_PARAMS)).rejects.toBe(transportError);
    });
  });

  describe("wiring", () => {
    it("uses injected APIs and never reaches the fetch adapters", async () => {
      let fetchCalls = 0;
      const fetchImpl: V2EnrollmentFetch = async () => {
        fetchCalls += 1;
        throw new Error("the default adapters must not be called");
      };
      const enrollmentApi = {
        getPrimaryEpoch: (ownerUserUuid: string) => {
          expect(ownerUserUuid).toBe(OWNER_USER_UUID);
          return Promise.resolve({ ok: true as const, primaryKeyEpochId: KEY_EPOCH_ID });
        },
        putPendingBundle: (params: {
          keyEpochId: string;
          deviceUuid: string;
          bundle: Record<string, unknown>;
        }) => {
          expect(params.keyEpochId).toBe(KEY_EPOCH_ID);
          expect(params.deviceUuid).toBe(DEVICE_UUID);
          expect(params.bundle).toEqual(PENDING_BUNDLE);
          return Promise.resolve({ ok: true as const });
        },
      };
      const approvalApi: FscpV2ApproveApi = {
        getActiveDevices: (ownerUserUuid) => {
          expect(ownerUserUuid).toBe(OWNER_USER_UUID);
          return Promise.resolve({
            ok: true,
            primaryKeyEpochId: KEY_EPOCH_ID,
            devices: [APPROVER_DEVICE],
          });
        },
        postApproval: (params) => {
          expect(params.approvalSignatureBase64Url).toBe("approval-ed25519");
          expect(params.approvalMlDsa65SignatureBase64Url).toBe("approval-ml-dsa65");
          return Promise.resolve({
            ok: true,
            deviceUuid: params.deviceUuid,
            trustedDeviceApprovalToken: "injected-token",
            trustedDeviceApprovalTokenExpiresAt: null,
          });
        },
      };
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl, enrollmentApi, approvalApi });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({ kind: "pending" });
      await expect(host.approveDevice(APPROVE_PARAMS)).resolves.toEqual({
        kind: "approved",
        deviceUuid: DEVICE_UUID,
        approvalToken: "injected-token",
        approvalTokenExpiresAt: null,
      });

      expect(fetchCalls).toBe(0);
    });

    it("keeps the default enrollment adapter when only the approval API is injected", async () => {
      const { fetchImpl, calls } = recordingFetch((_path, init) =>
        init?.method === "GET"
          ? jsonResponse({ primaryKeyEpochId: KEY_EPOCH_ID, devices: [] })
          : new Response(null, { status: 204 }),
      );
      const approvalApi: FscpV2ApproveApi = {
        getActiveDevices: () =>
          Promise.resolve({
            ok: true,
            primaryKeyEpochId: KEY_EPOCH_ID,
            devices: [APPROVER_DEVICE],
          }),
        postApproval: (params) =>
          Promise.resolve({
            ok: true,
            deviceUuid: params.deviceUuid,
            trustedDeviceApprovalToken: "injected-token",
            trustedDeviceApprovalTokenExpiresAt: null,
          }),
      };
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl, approvalApi });

      await expect(host.enrollDevice(ENROLL_PARAMS)).resolves.toEqual({ kind: "pending" });
      await expect(host.approveDevice(APPROVE_PARAMS)).resolves.toEqual({
        kind: "approved",
        deviceUuid: DEVICE_UUID,
        approvalToken: "injected-token",
        approvalTokenExpiresAt: null,
      });

      expect(calls.map((call) => `${call.init?.method} ${call.path}`)).toEqual([
        `GET /api/messaging/e2e/users/${OWNER_USER_UUID}/devices`,
        `PUT /api/messaging/e2e/epochs/${KEY_EPOCH_ID}/devices/${DEVICE_UUID}/bundle`,
      ]);
    });

    it("rejects the caller with the unchanged transport error", async () => {
      const transportError = new TypeError("network down");
      const fetchImpl: V2EnrollmentFetch = async () => {
        throw transportError;
      };
      const host = createV2DeviceHost(new FakeDeviceCommands(), { fetchImpl });

      await expect(host.enrollDevice(ENROLL_PARAMS)).rejects.toBe(transportError);
      await expect(host.approveDevice(APPROVE_PARAMS)).rejects.toBe(transportError);
    });
  });

  describe("pre-call validation", () => {
    it("rejects a fifteen-entry pre-key pool before any fetch", async () => {
      const { fetchImpl, calls } = recordingFetch(() => {
        throw new Error("fetch must not be called");
      });
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      const rejection = host.enrollDevice({
        ...ENROLL_PARAMS,
        oneTimePreKeyIds: Array.from({ length: 15 }, (_, index) => `opk-${index + 1}`),
      });

      await expect(rejection).rejects.toBeInstanceOf(FscpV2HostError);
      await expect(rejection).rejects.toThrow("exactly 16 one-time pre-key ids");
      expect(calls).toEqual([]);
      expect(commands.calls).toEqual([]);
    });

    it("rejects a blank new-device signing key before any fetch", async () => {
      const { fetchImpl, calls } = recordingFetch(() => {
        throw new Error("fetch must not be called");
      });
      const commands = new FakeDeviceCommands();
      const host = createV2DeviceHost(commands, { fetchImpl });

      const rejection = host.approveDevice({
        ...APPROVE_PARAMS,
        newDeviceSigningMlDsa65PublicKeyBase64Url: "   ",
      });

      await expect(rejection).rejects.toBeInstanceOf(FscpV2HostError);
      await expect(rejection).rejects.toThrow("newDeviceSigningMlDsa65PublicKeyBase64Url");
      expect(calls).toEqual([]);
      expect(commands.calls).toEqual([]);
    });
  });
});
