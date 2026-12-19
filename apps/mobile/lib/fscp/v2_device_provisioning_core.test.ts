import { describe, expect, it, vi } from "vitest";

import type {
  FscpV2ApplyD2dEnvelopeRequest,
  FscpV2BackupOutcomeDto,
  FscpV2D2dAppliedDto,
  FscpV2DeviceBundlesDto,
  FscpV2MaterialEnsureRequest,
  FscpV2MaterialStateDto,
  FscpV2RestoreKeyBackupRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import { FSCP_V2_ACTIVATION_CODES } from "../../modules/flora_client_ffi/src/v2_activation";
import { FSCP_V2_ENROLLMENT_CODES } from "../../modules/flora_client_ffi/src/v2_enrollment";
import type { FscpV2Host } from "../../modules/flora_client_ffi/src/v2_host";
import type { V2DeviceBootstrapResult } from "./v2_device_bootstrap";
import {
  createV2DeviceProvisioning,
  type V2DeviceProvisioningDeps,
} from "./v2_device_provisioning_core";
import { V2_DEVICE_RECOVERY_CODES } from "./v2_device_recovery";

const OWNER_USER_UUID = "owner-1";
const DEVICE_UUID = "device-new";
const DEVICE_KEY_ID = "device-key-new";
const KEY_EPOCH_ID = "epoch-1";
const SOURCE_DEVICE_UUID = "device-approver";
const RECOVERY_REQUEST_ID = "recovery-request-1";
const CREATED_AT = "2026-12-06T10:20:29.999Z";
const EXPIRES_AT = "2026-12-06T10:20:30.999Z";
const EXPIRES_AT_UNIX_SECONDS = Date.UTC(2026, 11, 6, 10, 20, 30) / 1000;

const DEVICES_PATH = `/api/messaging/e2e/users/${OWNER_USER_UUID}/devices`;
const DEVICE_STATUS_PATH = `/api/messaging/e2e/epochs/${KEY_EPOCH_ID}/devices/${DEVICE_UUID}`;
const BUNDLE_PATH = `${DEVICE_STATUS_PATH}/bundle`;
const RECOVER_KEY_PATH = `${DEVICE_STATUS_PATH}/recover-key`;
const SOURCE_BUNDLE_PATH = `/api/messaging/e2e/epochs/${KEY_EPOCH_ID}/devices/${SOURCE_DEVICE_UUID}`;
const APPROVAL_PATH = `/api/messaging/devices/${DEVICE_UUID}/approve`;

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

const ENVELOPE: Record<string, unknown> = {
  version: 2,
  recoveryRequestId: RECOVERY_REQUEST_ID,
  userUuid: OWNER_USER_UUID,
  targetDeviceUuid: DEVICE_UUID,
  sourceDeviceUuid: SOURCE_DEVICE_UUID,
};

const ENVELOPE_BODY: Record<string, unknown> = {
  envelope: ENVELOPE,
  sourceDeviceUuid: SOURCE_DEVICE_UUID,
  recoveryRequestId: RECOVERY_REQUEST_ID,
  createdAt: CREATED_AT,
  expiresAt: EXPIRES_AT,
};

const SOURCE_BUNDLE: Record<string, unknown> = {
  bundleRevision: 2,
  deviceKeyId: "source-device-key",
  deviceUuid: SOURCE_DEVICE_UUID,
  keyEpochId: KEY_EPOCH_ID,
  userUuid: OWNER_USER_UUID,
  version: 2,
};

const APPROVAL_RESPONSE_BODY: Record<string, unknown> = {
  approvingDeviceUuid: SOURCE_DEVICE_UUID,
  newDeviceKeyId: DEVICE_KEY_ID,
  newDeviceSigningEd25519PublicKeyBase64Url: "signing-ed25519",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "signing-ml-dsa65",
  approvalSignatureBase64Url: "approval-ed25519",
  approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
  approvedAt: "2026-12-07T00:00:00.000Z",
};

type HttpFailure = Readonly<{ status: number; code?: string }>;

type RecordedHttpCall = Readonly<{
  method: string;
  path: string;
  contentType: string | null;
  body: Record<string, unknown> | null;
}>;

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function noContentResponse(): Response {
  return new Response(null, { status: 204 });
}

function failureResponse(failure: HttpFailure): Response {
  return failure.code === undefined
    ? new Response(null, { status: failure.status })
    : jsonResponse({ code: failure.code }, failure.status);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function parseJsonObject(raw: string): Record<string, unknown> {
  const parsed: unknown = JSON.parse(raw);
  if (!isRecord(parsed)) throw new Error("the request body is not a JSON object");
  return parsed;
}

/** One route-based HTTP fake covering every endpoint the provisioning flow may reach. */
class FakeProvisioningServer {
  primaryKeyEpochId: string | null = KEY_EPOCH_ID;
  devicesListFailure: HttpFailure | null = null;
  deviceRead: "missing" | "pending" | "active" | "revoked" = "missing";
  deviceReadFailure: HttpFailure | null = null;
  recoveryEnvelopePresent = false;
  sourceBundle: "missing" | "pending" | "active" | "revoked" = "active";
  approvalPresent = true;
  approvalFailure: HttpFailure | null = null;
  putPendingFailure: HttpFailure | null = null;
  putActiveFailure: HttpFailure | null = null;
  readonly calls: RecordedHttpCall[] = [];

  readonly fetchImpl: (path: string, init?: RequestInit) => Promise<Response> = async (
    path,
    init,
  ) => {
    const method = init?.method ?? "GET";
    const rawBody = typeof init?.body === "string" ? init.body : null;
    const body = rawBody === null ? null : parseJsonObject(rawBody);
    const contentType = new Headers(init?.headers).get("Content-Type");
    this.calls.push({ method, path, contentType, body });

    if (method === "GET" && path === DEVICES_PATH) {
      if (this.devicesListFailure !== null) return failureResponse(this.devicesListFailure);
      return jsonResponse({ primaryKeyEpochId: this.primaryKeyEpochId, devices: [] });
    }
    if (method === "GET" && path === RECOVER_KEY_PATH) {
      if (!this.recoveryEnvelopePresent) return new Response(null, { status: 404 });
      return jsonResponse(ENVELOPE_BODY);
    }
    if (method === "GET" && path === SOURCE_BUNDLE_PATH) {
      if (this.sourceBundle === "missing") return new Response(null, { status: 404 });
      return jsonResponse({ status: this.sourceBundle, bundle: SOURCE_BUNDLE });
    }
    if (method === "GET" && path === DEVICE_STATUS_PATH) {
      if (this.deviceReadFailure !== null) return failureResponse(this.deviceReadFailure);
      if (this.deviceRead === "missing") return new Response(null, { status: 404 });
      return jsonResponse({ status: this.deviceRead, bundle: PENDING_BUNDLE });
    }
    if (method === "GET" && path === APPROVAL_PATH) {
      if (this.approvalFailure !== null) return failureResponse(this.approvalFailure);
      if (!this.approvalPresent) {
        return failureResponse({
          status: 404,
          code: FSCP_V2_ACTIVATION_CODES.approvalNotFound,
        });
      }
      return jsonResponse(APPROVAL_RESPONSE_BODY);
    }
    if (method === "PUT" && path === BUNDLE_PATH) {
      const isActive =
        body !== null && Object.prototype.hasOwnProperty.call(body, "accountIdentity");
      const failure = isActive ? this.putActiveFailure : this.putPendingFailure;
      if (failure !== null) return failureResponse(failure);
      return noContentResponse();
    }
    throw new Error(`unexpected request ${method} ${path}`);
  };
}

/** Fake host with configurable initial probe failure and apply command failure. */
class FakeProvisioningHost implements FscpV2Host {
  readonly calls: string[] = [];
  readonly ensureMaterialRequests: FscpV2MaterialEnsureRequest[] = [];
  readonly deviceBundlesOwners: string[] = [];
  readonly applyRequests: FscpV2ApplyD2dEnvelopeRequest[] = [];
  readonly restoreRequests: FscpV2RestoreKeyBackupRequest[] = [];
  restoreOutcome: FscpV2BackupOutcomeDto = {
    requestId: 505,
    ownerUserUuid: OWNER_USER_UUID,
    status: "restored",
    epochsApplied: 1,
    backupRevision: null,
    code: null,
  };
  restoreThrows = false;
  material: FscpV2MaterialStateDto = {
    deviceKeyId: DEVICE_KEY_ID,
    deviceUuid: DEVICE_UUID,
    hasMaterial: true,
    keyEpochId: KEY_EPOCH_ID,
    ownerUserUuid: OWNER_USER_UUID,
    requestId: 101,
  };
  pendingBundle: Record<string, unknown> = PENDING_BUNDLE;
  activeBundle: Record<string, unknown> = ACTIVE_BUNDLE;
  failDeviceBundlesCount = 0;
  applyD2dFailure: Error | null = null;

  async ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto> {
    this.calls.push("ensureMaterial");
    this.ensureMaterialRequests.push(request);
    return this.material;
  }

  async deviceBundles(ownerUserUuid: string): Promise<FscpV2DeviceBundlesDto> {
    this.calls.push("deviceBundles");
    this.deviceBundlesOwners.push(ownerUserUuid);
    if (this.failDeviceBundlesCount > 0) {
      this.failDeviceBundlesCount -= 1;
      throw new Error("native material is not available");
    }
    return {
      requestId: 303,
      pendingBundle: this.pendingBundle,
      activeBundle: this.activeBundle,
    };
  }

  async applyD2dEnvelope(
    request: FscpV2ApplyD2dEnvelopeRequest,
  ): Promise<FscpV2D2dAppliedDto> {
    this.calls.push("applyD2dEnvelope");
    this.applyRequests.push(request);
    if (this.applyD2dFailure !== null) throw this.applyD2dFailure;
    return {
      requestId: 404,
      recoveryRequestId: request.recoveryRequestId,
      epochsApplied: 2,
    };
  }

  async signDeviceApproval(): Promise<never> {
    this.calls.push("signDeviceApproval");
    throw new Error("signDeviceApproval is not expected in provisioning");
  }

  signDeviceProof(): Promise<never> {
    return Promise.reject(new Error("signDeviceProof is not expected in provisioning"));
  }

  async restoreKeyBackup(
    request: FscpV2RestoreKeyBackupRequest,
  ): Promise<FscpV2BackupOutcomeDto> {
    this.calls.push("restoreKeyBackup");
    this.restoreRequests.push(request);
    if (this.restoreThrows) throw new Error("native restore failed");
    return this.restoreOutcome;
  }

  rotateKeyBackupPassphrase(): Promise<never> {
    return Promise.reject(new Error("rotateKeyBackupPassphrase is not expected in provisioning"));
  }

  sendText(): Promise<never> {
    return Promise.reject(new Error("sendText is not expected in provisioning"));
  }

  receiveDm(): Promise<never> {
    return Promise.reject(new Error("receiveDm is not expected in provisioning"));
  }

  receiveDmPreview(): Promise<never> {
    return Promise.reject(new Error("receiveDmPreview is not expected in provisioning"));
  }

  safetyNumber(): Promise<never> {
    return Promise.reject(new Error("safetyNumber is not expected in provisioning"));
  }

  sendRetry(): Promise<never> {
    return Promise.reject(new Error("sendRetry is not expected in provisioning"));
  }

  forgetSessions(): void {}
}

function provisioningFor(
  host: () => FscpV2Host | null,
  server: FakeProvisioningServer,
  overrides: Partial<
    Pick<V2DeviceProvisioningDeps, "deviceUuid" | "getRequireNewDeviceApproval" | "getAccountPassword">
  > = {},
) {
  return createV2DeviceProvisioning({
    host,
    deviceUuid: () => DEVICE_UUID,
    fetchImpl: server.fetchImpl,
    ...overrides,
  });
}

function httpSequence(server: FakeProvisioningServer): string[] {
  return server.calls.map((call) => `${call.method} ${call.path}`);
}

describe("createV2DeviceProvisioning", () => {
  it("fails params on a blank owner without touching the host or HTTP", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    let hostCalls = 0;
    const provisioning = createV2DeviceProvisioning({
      host: () => {
        hostCalls += 1;
        return host;
      },
      deviceUuid: () => DEVICE_UUID,
      fetchImpl: server.fetchImpl,
    });

    await expect(provisioning.provision("   ")).resolves.toEqual({
      kind: "failed",
      stage: "params",
      code: null,
    });

    expect(hostCalls).toBe(0);
    expect(host.calls).toEqual([]);
    expect(server.calls).toEqual([]);
  });

  it("fails params on a blank device UUID before any HTTP", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => "  ",
      fetchImpl: server.fetchImpl,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "params",
      code: null,
    });

    expect(host.calls).toEqual([]);
    expect(server.calls).toEqual([]);
  });

  it("reports unavailable when the host is null", async () => {
    const server = new FakeProvisioningServer();
    let deviceUuidCalls = 0;
    const provisioning = createV2DeviceProvisioning({
      host: () => null,
      deviceUuid: () => {
        deviceUuidCalls += 1;
        return DEVICE_UUID;
      },
      fetchImpl: server.fetchImpl,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "unavailable",
    });

    expect(deviceUuidCalls).toBe(0);
    expect(server.calls).toEqual([]);
  });

  it("reports already-active when the server already holds this device as active", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "active";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "already-active",
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
    ]);
    expect(host.calls).toEqual(["deviceBundles"]);
    expect(host.ensureMaterialRequests).toEqual([]);
    expect(host.applyRequests).toEqual([]);
  });

  it("trims the owner before host and HTTP calls", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "active";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(`  ${OWNER_USER_UUID}  `)).resolves.toEqual({
      kind: "already-active",
    });

    expect(host.deviceBundlesOwners).toEqual([OWNER_USER_UUID]);
    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
    ]);
  });

  it("enrolls a pending bundle and stays pending while the recovery envelope is absent", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "pending",
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${DEVICES_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
    ]);

    const pendingPut = server.calls.find((call) => call.method === "PUT");
    expect(pendingPut?.method).toBe("PUT");
    expect(pendingPut?.contentType).toBe("application/json");
    expect(pendingPut?.body).toEqual(PENDING_BUNDLE);

    expect(host.ensureMaterialRequests).toHaveLength(1);
    expect(host.ensureMaterialRequests[0]).toMatchObject({
      ownerUserUuid: OWNER_USER_UUID,
      deviceUuid: DEVICE_UUID,
      keyEpochId: KEY_EPOCH_ID,
    });
    expect(host.ensureMaterialRequests[0]?.oneTimePreKeyIds).toHaveLength(16);
    expect(host.applyRequests).toEqual([]);
  });

  it("recovers and activates a pending devices in exact order", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "pending";
    server.recoveryEnvelopePresent = true;
    server.sourceBundle = "active";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "active",
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
      `GET ${SOURCE_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `PUT ${BUNDLE_PATH}`,
    ]);

    const activePut = server.calls[server.calls.length - 1];
    expect(activePut?.method).toBe("PUT");
    expect(activePut?.contentType).toBe("application/json");
    expect(activePut?.body).toEqual(ACTIVE_BUNDLE);

    expect(host.applyRequests).toEqual([
      {
        ownerUserUuid: OWNER_USER_UUID,
        recoveryRequestId: RECOVERY_REQUEST_ID,
        sourceDeviceUuid: SOURCE_DEVICE_UUID,
        expiresAtUnixSeconds: EXPIRES_AT_UNIX_SECONDS,
        envelope: ENVELOPE,
        sourceBundle: SOURCE_BUNDLE,
      },
    ]);
    expect(host.ensureMaterialRequests).toEqual([]);
    expect(host.calls).toEqual(["deviceBundles", "applyD2dEnvelope", "deviceBundles"]);
  });

  it("enrolls when the initial material probe fails and then recovers and activates", async () => {
    const host = new FakeProvisioningHost();
    host.failDeviceBundlesCount = 1;
    const server = new FakeProvisioningServer();
    server.recoveryEnvelopePresent = true;
    server.sourceBundle = "active";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "active",
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
      `GET ${SOURCE_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `PUT ${BUNDLE_PATH}`,
    ]);
    expect(server.calls[1]?.body).toEqual(PENDING_BUNDLE);
    expect(server.calls[5]?.body).toEqual(ACTIVE_BUNDLE);
    expect(host.calls).toEqual([
      "deviceBundles",
      "ensureMaterial",
      "deviceBundles",
      "deviceBundles",
      "applyD2dEnvelope",
      "deviceBundles",
    ]);
    expect(host.ensureMaterialRequests).toHaveLength(1);
    expect(host.applyRequests).toHaveLength(1);
  });

  it("reports needs-bootstrap when the account has no primary epoch beside local material", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "needs-bootstrap",
    });

    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
    expect(host.calls).toEqual(["deviceBundles"]);
  });

  it("reports needs-bootstrap when enrollment finds no primary epoch", async () => {
    const host = new FakeProvisioningHost();
    host.failDeviceBundlesCount = 1;
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "needs-bootstrap",
    });

    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
    expect(host.calls).toEqual(["deviceBundles"]);
    expect(host.ensureMaterialRequests).toEqual([]);
  });

  it("bootstraps the first epoch beside local material and reports active without recovery or activation", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const bootstrapEpoch = vi.fn(
      async (): Promise<V2DeviceBootstrapResult> => ({
        kind: "bootstrapped",
        newKeyEpochId: KEY_EPOCH_ID,
      }),
    );
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => DEVICE_UUID,
      fetchImpl: server.fetchImpl,
      bootstrapEpoch,
    });

    await expect(provisioning.provision(`  ${OWNER_USER_UUID}  `)).resolves.toEqual({
      kind: "active",
    });

    expect(bootstrapEpoch).toHaveBeenCalledTimes(1);
    expect(bootstrapEpoch).toHaveBeenCalledWith(OWNER_USER_UUID, DEVICE_UUID);
    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
    expect(host.calls).toEqual(["deviceBundles"]);
    expect(host.ensureMaterialRequests).toEqual([]);
    expect(host.applyRequests).toEqual([]);
  });

  it("bootstraps the first epoch from the enrollment needs-bootstrap branch and reports active", async () => {
    const host = new FakeProvisioningHost();
    host.failDeviceBundlesCount = 1;
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const bootstrapEpoch = vi.fn(
      async (): Promise<V2DeviceBootstrapResult> => ({
        kind: "bootstrapped",
        newKeyEpochId: KEY_EPOCH_ID,
      }),
    );
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => DEVICE_UUID,
      fetchImpl: server.fetchImpl,
      bootstrapEpoch,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({ kind: "active" });

    expect(bootstrapEpoch).toHaveBeenCalledTimes(1);
    expect(bootstrapEpoch).toHaveBeenCalledWith(OWNER_USER_UUID, DEVICE_UUID);
    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
    expect(host.calls).toEqual(["deviceBundles"]);
    expect(host.ensureMaterialRequests).toEqual([]);
    expect(host.applyRequests).toEqual([]);
  });

  it("fails the bootstrap stage with the rejection code", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const bootstrapEpoch = vi.fn(
      async (): Promise<V2DeviceBootstrapResult> => ({
        kind: "rejected",
        code: "stepUpRequired",
      }),
    );
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => DEVICE_UUID,
      fetchImpl: server.fetchImpl,
      bootstrapEpoch,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "bootstrap",
      code: "stepUpRequired",
    });

    expect(bootstrapEpoch).toHaveBeenCalledTimes(1);
    expect(host.calls).toEqual(["deviceBundles"]);
    expect(host.applyRequests).toEqual([]);
  });

  it("fails the bootstrap stage with the failure code", async () => {
    const host = new FakeProvisioningHost();
    host.failDeviceBundlesCount = 1;
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const bootstrapEpoch = vi.fn(
      async (): Promise<V2DeviceBootstrapResult> => ({ kind: "failed", code: "params" }),
    );
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => DEVICE_UUID,
      fetchImpl: server.fetchImpl,
      bootstrapEpoch,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "bootstrap",
      code: "params",
    });
  });

  it("maps a throwing bootstrap to failed bootstrap with a null code", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.primaryKeyEpochId = null;
    const bootstrapEpoch = vi.fn(async (): Promise<V2DeviceBootstrapResult> => {
      throw new Error("bootstrap failed");
    });
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => DEVICE_UUID,
      fetchImpl: server.fetchImpl,
      bootstrapEpoch,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "bootstrap",
      code: null,
    });
  });

  it("fails the epoch stage when the primary epoch read is refused", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.devicesListFailure = { status: 503, code: "messaging.e2e.unavailable" };
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "epoch",
      code: "messaging.e2e.unavailable",
    });

    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
    expect(host.calls).toEqual(["deviceBundles"]);
  });

  it("fails material with rekey-required when the pending bundle is for another epoch", async () => {
    const host = new FakeProvisioningHost();
    host.pendingBundle = { ...PENDING_BUNDLE, keyEpochId: "epoch-old" };
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "material",
      code: "rekey-required",
    });

    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
    expect(host.ensureMaterialRequests).toEqual([]);
  });

  it("fails material with rekey-required when the pending bundle is for another device", async () => {
    const host = new FakeProvisioningHost();
    host.pendingBundle = { ...PENDING_BUNDLE, deviceUuid: "device-other" };
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "material",
      code: "rekey-required",
    });

    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
  });

  it("fails material with malformed when the pending bundle epoch is not a string", async () => {
    const host = new FakeProvisioningHost();
    host.pendingBundle = { ...PENDING_BUNDLE, keyEpochId: 7 };
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "material",
      code: "malformed",
    });

    expect(httpSequence(server)).toEqual([`GET ${DEVICES_PATH}`]);
  });

  it("fails material with revoked when the server marks this device revoked", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "revoked";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "material",
      code: "revoked",
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
    ]);
    expect(host.ensureMaterialRequests).toEqual([]);
    expect(host.applyRequests).toEqual([]);
  });

  it("fails the enroll stage when the server device-bundle read is refused", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceReadFailure = { status: 403, code: "messaging.e2e.forbidden" };
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "enroll",
      code: "messaging.e2e.forbidden",
    });

    expect(host.ensureMaterialRequests).toEqual([]);
  });

  it("fails the enroll stage with the server conflict code", async () => {
    const host = new FakeProvisioningHost();
    host.failDeviceBundlesCount = 1;
    const server = new FakeProvisioningServer();
    server.putPendingFailure = {
      status: 409,
      code: FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict,
    };
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "enroll",
      code: FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict,
    });

    expect(host.applyRequests).toEqual([]);
  });

  it("fails recovery with source_not_active when the source device is not active", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "pending";
    server.recoveryEnvelopePresent = true;
    server.sourceBundle = "pending";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "recovery",
      code: V2_DEVICE_RECOVERY_CODES.sourceNotActive,
    });

    expect(V2_DEVICE_RECOVERY_CODES.sourceNotActive).toBe("source_not_active");
    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
      `GET ${SOURCE_BUNDLE_PATH}`,
    ]);
    expect(host.applyRequests).toEqual([]);
  });

  it("fails activation with not-approved when the approval record is absent", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "pending";
    server.recoveryEnvelopePresent = true;
    server.sourceBundle = "active";
    server.approvalPresent = false;
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "activate",
      code: "not-approved",
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
      `GET ${SOURCE_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
    ]);
    expect(host.applyRequests).toHaveLength(1);
  });

  it("fails activation with the conflict code when the active bundle upload conflicts", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.deviceRead = "pending";
    server.recoveryEnvelopePresent = true;
    server.sourceBundle = "active";
    server.putActiveFailure = {
      status: 409,
      code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
    };
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "activate",
      code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
      `GET ${SOURCE_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `GET ${DEVICES_PATH}`,
    ]);
  });

  it("fails unexpected when applyD2dEnvelope throws instead of rejecting the caller", async () => {
    const host = new FakeProvisioningHost();
    host.applyD2dFailure = new Error("native apply failed");
    const server = new FakeProvisioningServer();
    server.deviceRead = "pending";
    server.recoveryEnvelopePresent = true;
    server.sourceBundle = "active";
    const provisioning = provisioningFor(() => host, server);

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "unexpected",
      code: null,
    });

    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${RECOVER_KEY_PATH}`,
      `GET ${SOURCE_BUNDLE_PATH}`,
    ]);
    expect(server.calls.some((call) => call.path === APPROVAL_PATH)).toBe(false);
  });

  it("fails unexpected when a transport failure escapes a default adapter", async () => {
    const host = new FakeProvisioningHost();
    const fetchImpl: V2DeviceProvisioningDeps["fetchImpl"] = async () => {
      throw new TypeError("network down");
    };
    const provisioning = createV2DeviceProvisioning({
      host: () => host,
      deviceUuid: () => DEVICE_UUID,
      fetchImpl,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "unexpected",
      code: null,
    });
  });

  it("restores the password backup and publishes the active bundle when approval is off", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    const password = "  account password with spaces  ";
    const provisioning = provisioningFor(() => host, server, {
      getRequireNewDeviceApproval: async () => false,
      getAccountPassword: () => password,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({ kind: "active" });

    expect(host.restoreRequests).toEqual([
      {
        ownerUserUuid: OWNER_USER_UUID,
        password,
        primaryKeyEpochId: KEY_EPOCH_ID,
      },
    ]);
    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${DEVICES_PATH}`,
      `PUT ${BUNDLE_PATH}`,
      `PUT ${BUNDLE_PATH}`,
    ]);
    expect(server.calls[3]?.body).toEqual(PENDING_BUNDLE);
    expect(server.calls[4]?.body).toEqual(ACTIVE_BUNDLE);
    expect(host.applyRequests).toEqual([]);
    expect(server.calls.some((call) => call.path === RECOVER_KEY_PATH)).toBe(false);
    expect(server.calls.some((call) => call.path === APPROVAL_PATH)).toBe(false);
  });

  it("asks for the password without calling restore when approval is off", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server, {
      getRequireNewDeviceApproval: async () => false,
      getAccountPassword: () => null,
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "password-required",
      purpose: "restore",
    });

    expect(host.restoreRequests).toEqual([]);
    expect(httpSequence(server)).toEqual([
      `GET ${DEVICES_PATH}`,
      `GET ${DEVICE_STATUS_PATH}`,
      `GET ${DEVICES_PATH}`,
      `PUT ${BUNDLE_PATH}`,
    ]);
  });

  it("fails backup with missing when the server holds no key backup", async () => {
    const host = new FakeProvisioningHost();
    host.restoreOutcome = {
      requestId: 505,
      ownerUserUuid: OWNER_USER_UUID,
      status: "missing",
      epochsApplied: null,
      backupRevision: null,
      code: null,
    };
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server, {
      getRequireNewDeviceApproval: async () => false,
      getAccountPassword: () => "account-password",
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "backup",
      code: "missing",
    });
    expect(server.calls.filter((call) => call.method === "PUT")).toHaveLength(1);
  });

  it("fails backup with the refusal code when restore is rejected", async () => {
    const host = new FakeProvisioningHost();
    host.restoreOutcome = {
      requestId: 505,
      ownerUserUuid: OWNER_USER_UUID,
      status: "rejected",
      epochsApplied: null,
      backupRevision: null,
      code: "epochMismatch",
    };
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server, {
      getRequireNewDeviceApproval: async () => false,
      getAccountPassword: () => "account-password",
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "backup",
      code: "epochMismatch",
    });
  });

  it("fails backup with a null code when restore throws", async () => {
    const host = new FakeProvisioningHost();
    host.restoreThrows = true;
    const server = new FakeProvisioningServer();
    const provisioning = provisioningFor(() => host, server, {
      getRequireNewDeviceApproval: async () => false,
      getAccountPassword: () => "account-password",
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "backup",
      code: null,
    });
  });

  it("fails activation when the restored active bundle upload is refused", async () => {
    const host = new FakeProvisioningHost();
    const server = new FakeProvisioningServer();
    server.putActiveFailure = {
      status: 409,
      code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
    };
    const provisioning = provisioningFor(() => host, server, {
      getRequireNewDeviceApproval: async () => false,
      getAccountPassword: () => "account-password",
    });

    await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
      kind: "failed",
      stage: "activate",
      code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
    });
  });

  it("keeps the approval flow when the setting is on or unreadable even with a password", async () => {
    for (const getRequireNewDeviceApproval of [
      async () => true,
      async (): Promise<boolean> => {
        throw new Error("security status unavailable");
      },
    ]) {
      const host = new FakeProvisioningHost();
      const server = new FakeProvisioningServer();
      const provisioning = provisioningFor(() => host, server, {
        getRequireNewDeviceApproval,
        getAccountPassword: () => "account-password",
      });

      await expect(provisioning.provision(OWNER_USER_UUID)).resolves.toEqual({
        kind: "pending",
      });
      expect(host.restoreRequests).toEqual([]);
    }
  });
});
