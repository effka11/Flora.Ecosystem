import { beforeEach, describe, expect, it, vi } from "vitest";

import type {
  FscpV2D2dEnvelopeBuiltDto,
  FscpV2D2dTargetPreparedDto,
  FscpV2DeviceApprovalDto,
  FscpV2PrepareD2dTargetRequest,
  FscpV2SendD2dRecoveryRequest,
  FscpV2SignDeviceApprovalRequest,
} from "../../modules/flora_client_ffi/src/bridge";
import {
  autoApprovePendingV2DevicesForOwner,
  V2_AUTO_APPROVE_INTERVAL_MS,
  V2_AUTO_APPROVE_SOURCE_FAILURE_CODES,
  type V2AutoApproveSourceDeps,
} from "./v2_auto_approve_source";
import type { V2D2dSourceFetch } from "./v2_d2d_source_api";

const mocks = vi.hoisted(() => ({
  createFscpV2Commands: vi.fn(),
  storedDeviceUuid: vi.fn(),
}));

vi.mock("flora-client-ffi", () => ({
  createFscpV2Commands: mocks.createFscpV2Commands,
  floraClientFfi: {},
}));

vi.mock("./v2_device_identity", () => ({
  getOrCreateStoredV2DeviceUuid: mocks.storedDeviceUuid,
}));

const OWNER = "0190aaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
const EPOCH = "11111111-2222-4333-8444-555555555555";
const OWN_DEVICE = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
const OWN_KEY_ID = "own-key";
const TARGET_A = "bbbbbbbb-cccc-4ddd-8eee-ffffffffffff";
const TARGET_A_KEY = "target-a-key";
const TARGET_B = "cccccccc-dddd-4eee-8fff-000000000000";
const TARGET_B_KEY = "target-b-key";
const FINGERPRINT = "a".repeat(64);
const TIMESTAMP = "2026-12-17T10:00:00.000Z";
const APPROVE_TOKEN = "trusted-approval-token";
const RECOVERY_REQUEST_ID = "22222222-3333-4444-8555-666666666666";
const UUID_V4_PATTERN = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;

const OWN_BUNDLE: Record<string, unknown> = {
  bundleRevision: 3,
  deviceKeyId: OWN_KEY_ID,
  deviceUuid: OWN_DEVICE,
  keyEpochId: EPOCH,
  userUuid: OWNER,
  version: 2,
};

function targetBundle(
  deviceUuid: string,
  deviceKeyId: string,
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  return {
    bundleRevision: 1,
    deviceKeyId,
    deviceUuid,
    keyEpochId: EPOCH,
    signingEd25519PublicKeyBase64Url: `signing-ed25519-${deviceKeyId}`,
    signingMlDsa65PublicKeyBase64Url: `signing-ml-dsa65-${deviceKeyId}`,
    userUuid: OWNER,
    version: 2,
    ...overrides,
  };
}

function approvalRecord(deviceKeyId: string): Record<string, unknown> {
  return {
    approvingDeviceUuid: OWN_DEVICE,
    newDeviceKeyId: deviceKeyId,
    newDeviceSigningEd25519PublicKeyBase64Url: `signing-ed25519-${deviceKeyId}`,
    newDeviceSigningMlDsa65PublicKeyBase64Url: `signing-ml-dsa65-${deviceKeyId}`,
    approvalSignatureBase64Url: "approval-ed25519",
    approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
    approvedAt: TIMESTAMP,
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function parseBody(init: RequestInit | undefined): Record<string, unknown> | undefined {
  if (typeof init?.body !== "string") return undefined;
  const parsed: unknown = JSON.parse(init.body);
  return isRecord(parsed) ? parsed : undefined;
}

type BundleEntry = {
  status: "pending" | "active" | "revoked";
  bundle: Record<string, unknown>;
};

type RecordedHttpCall = Readonly<{
  method: string;
  path: string;
  body?: Record<string, unknown>;
}>;

type BackendConfig = Readonly<{
  userDevices?: () => Response;
  pending?: () => Response;
  bundle?: (deviceUuid: string) => Response | undefined;
  approval?: (deviceUuid: string) => Response | undefined;
  approvePost?: (deviceUuid: string, body: Record<string, unknown>) => Response;
  recoverPost?: (deviceUuid: string, body: Record<string, unknown>) => Response;
}>;

type Backend = {
  fetchImpl: V2D2dSourceFetch;
  calls: RecordedHttpCall[];
  events: string[];
  bundles: Record<string, BundleEntry>;
  approvals: Record<string, Record<string, unknown>>;
};

function createBackend(config: BackendConfig = {}): Backend {
  const calls: RecordedHttpCall[] = [];
  const events: string[] = [];
  const bundles: Record<string, BundleEntry> = {
    [OWN_DEVICE]: { status: "active", bundle: OWN_BUNDLE },
    [TARGET_A]: { status: "pending", bundle: targetBundle(TARGET_A, TARGET_A_KEY) },
  };
  const approvals: Record<string, Record<string, unknown>> = {};
  const userDevicesPath = `/api/messaging/e2e/users/${OWNER}/devices`;
  const pendingPath = `/api/messaging/e2e/epochs/${EPOCH}/pending-devices`;
  const epochDevicesPrefix = `/api/messaging/e2e/epochs/${EPOCH}/devices/`;
  const devicesApprovalPrefix = "/api/messaging/devices/";

  const fetchImpl: V2D2dSourceFetch = async (path, init) => {
    const method = (init?.method ?? "GET").toUpperCase();
    const body = parseBody(init);
    calls.push(body === undefined ? { method, path } : { method, path, body });

    if (method === "GET" && path === userDevicesPath) {
      events.push("get:user-devices");
      if (config.userDevices !== undefined) return config.userDevices();
      return jsonResponse({
        primaryKeyEpochId: EPOCH,
        devices: [{ deviceUuid: OWN_DEVICE, deviceKeyId: OWN_KEY_ID }],
      });
    }
    if (method === "GET" && path === pendingPath) {
      events.push("get:pending-devices");
      if (config.pending !== undefined) return config.pending();
      return jsonResponse({
        devices: [{ deviceUuid: TARGET_A, deviceKeyId: TARGET_A_KEY }],
        autoApproveDeviceUuids: [TARGET_A],
      });
    }
    if (
      method === "GET" &&
      path.startsWith(epochDevicesPrefix) &&
      !path.slice(epochDevicesPrefix.length).includes("/")
    ) {
      const deviceUuid = decodeURIComponent(path.slice(epochDevicesPrefix.length));
      events.push(`get:bundle:${deviceUuid}`);
      const custom = config.bundle?.(deviceUuid);
      if (custom !== undefined) return custom;
      const entry = bundles[deviceUuid];
      if (entry === undefined) return new Response(null, { status: 404 });
      return jsonResponse({ status: entry.status, bundle: entry.bundle });
    }
    if (method === "GET" && path.startsWith(devicesApprovalPrefix) && path.endsWith("/approve")) {
      const deviceUuid = decodeURIComponent(
        path.slice(devicesApprovalPrefix.length, -"/approve".length),
      );
      events.push(`get:approval:${deviceUuid}`);
      const custom = config.approval?.(deviceUuid);
      if (custom !== undefined) return custom;
      const record = approvals[deviceUuid];
      if (record === undefined) return new Response(null, { status: 404 });
      return jsonResponse(record);
    }
    if (method === "POST" && path.startsWith(epochDevicesPrefix) && path.endsWith("/approve")) {
      const deviceUuid = decodeURIComponent(
        path.slice(epochDevicesPrefix.length, -"/approve".length),
      );
      events.push(`post:approve:${deviceUuid}`);
      if (config.approvePost !== undefined) return config.approvePost(deviceUuid, body ?? {});
      const newDeviceKeyId = typeof body?.newDeviceKeyId === "string" ? body.newDeviceKeyId : "";
      approvals[deviceUuid] = approvalRecord(newDeviceKeyId);
      return jsonResponse({
        deviceUuid,
        trustedDeviceApprovalToken: APPROVE_TOKEN,
        trustedDeviceApprovalTokenExpiresAt: TIMESTAMP,
      });
    }
    if (method === "POST" && path.startsWith(epochDevicesPrefix) && path.endsWith("/recover-key")) {
      const deviceUuid = decodeURIComponent(
        path.slice(epochDevicesPrefix.length, -"/recover-key".length),
      );
      events.push(`post:recover-key:${deviceUuid}`);
      if (config.recoverPost !== undefined) return config.recoverPost(deviceUuid, body ?? {});
      return jsonResponse({ recoveryRequestId: RECOVERY_REQUEST_ID, expiresAt: TIMESTAMP });
    }
    throw new Error(`unexpected request: ${method} ${path}`);
  };

  return { fetchImpl, calls, events, bundles, approvals };
}

type Commands = NonNullable<V2AutoApproveSourceDeps["commands"]>;

function createCommands(events: string[] = []) {
  const signDeviceApproval = vi.fn(
    async (request: FscpV2SignDeviceApprovalRequest): Promise<FscpV2DeviceApprovalDto> => {
      events.push("sign");
      return {
        requestId: 1,
        approvingDeviceUuid: request.approvingDeviceUuid,
        approvalSignatureBase64Url: "approval-ed25519",
        approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
      };
    },
  );
  const prepareD2dTarget = vi.fn(
    async (request: FscpV2PrepareD2dTargetRequest): Promise<FscpV2D2dTargetPreparedDto> => {
      events.push("prepare");
      return {
        requestId: 2,
        deviceUuid: request.targetDeviceUuid,
        deviceKeyId: request.targetDeviceKeyId,
        fingerprintHex: FINGERPRINT,
      };
    },
  );
  const sendD2dRecovery = vi.fn(
    async (request: FscpV2SendD2dRecoveryRequest): Promise<FscpV2D2dEnvelopeBuiltDto> => {
      events.push("send");
      return {
        requestId: 3,
        recoveryRequestId: request.recoveryRequestId,
        envelope: { version: 2, recoveryRequestId: request.recoveryRequestId },
      };
    },
  );
  const commands: Commands = { signDeviceApproval, prepareD2dTarget, sendD2dRecovery };
  return { commands, signDeviceApproval, prepareD2dTarget, sendD2dRecovery };
}

function baseDeps(
  backend: Backend,
  commands: ReturnType<typeof createCommands>,
): V2AutoApproveSourceDeps {
  return {
    fetchImpl: backend.fetchImpl,
    commands: commands.commands,
    getOwnDeviceUuid: () => OWN_DEVICE,
    newRecoveryRequestId: () => RECOVERY_REQUEST_ID,
  };
}

beforeEach(() => {
  mocks.createFscpV2Commands.mockReset();
  mocks.storedDeviceUuid.mockReset();
  mocks.storedDeviceUuid.mockReturnValue(OWN_DEVICE);
});

describe("autoApprovePendingV2DevicesForOwner", () => {
  it("uses the 20 second background cadence", () => {
    expect(V2_AUTO_APPROVE_INTERVAL_MS).toBe(20_000);
  });

  it("returns empty for a blank owner without any request", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner("   ", baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(0);
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
    expect(commands.sendD2dRecovery).not.toHaveBeenCalled();
  });

  it("returns empty when the owner has no primary epoch", async () => {
    const backend = createBackend({
      userDevices: () => jsonResponse({ primaryKeyEpochId: null, devices: [] }),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(1);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("returns empty when the owner devices read fails", async () => {
    const backend = createBackend({
      userDevices: () => jsonResponse({ code: "internal" }, 500),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(1);
  });

  it("returns empty when the owner devices read throws", async () => {
    const backend = createBackend({
      userDevices: () => {
        throw new TypeError("network down");
      },
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(1);
  });

  it("returns empty when this device is not active in the owner device list", async () => {
    const backend = createBackend({
      userDevices: () =>
        jsonResponse({
          primaryKeyEpochId: EPOCH,
          devices: [{ deviceUuid: TARGET_A, deviceKeyId: TARGET_A_KEY }],
        }),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(1);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("returns empty when the own device id cannot be read", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, {
      ...baseDeps(backend, commands),
      getOwnDeviceUuid: () => {
        throw new Error("storage blocked");
      },
    });

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(1);
  });

  it("returns empty when the pending devices read fails", async () => {
    const backend = createBackend({
      pending: () => jsonResponse({ code: "messaging.e2e.epochs.forbidden" }, 403),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.calls).toHaveLength(2);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("returns empty without bundle reads when no eligible device exists", async () => {
    const backend = createBackend({
      pending: () => jsonResponse({ devices: [], autoApproveDeviceUuids: [] }),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.events).toEqual(["get:user-devices", "get:pending-devices"]);
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
    expect(commands.sendD2dRecovery).not.toHaveBeenCalled();
  });

  it("excludes the own device from the eligible list", async () => {
    const backend = createBackend({
      pending: () =>
        jsonResponse({
          devices: [],
          autoApproveDeviceUuids: [` ${OWN_DEVICE.toUpperCase()} `],
        }),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [], failed: [] });
    expect(backend.events).toEqual(["get:user-devices", "get:pending-devices"]);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("approves a pending target without an approve record in the exact order", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [TARGET_A], failed: [] });
    expect(backend.events).toEqual([
      "get:user-devices",
      "get:pending-devices",
      `get:bundle:${TARGET_A}`,
      `get:approval:${TARGET_A}`,
      "sign",
      `post:approve:${TARGET_A}`,
      `get:approval:${TARGET_A}`,
      `get:bundle:${OWN_DEVICE}`,
      "prepare",
      "send",
      `post:recover-key:${TARGET_A}`,
    ]);

    expect(commands.signDeviceApproval).toHaveBeenCalledWith({
      ownerUserUuid: OWNER,
      approvingDeviceUuid: OWN_DEVICE,
      approvingDeviceStatus: "active",
      keyEpochId: EPOCH,
      newDeviceUuid: TARGET_A,
      newDeviceKeyId: TARGET_A_KEY,
      newDeviceSigningEd25519PublicKeyBase64Url: `signing-ed25519-${TARGET_A_KEY}`,
      newDeviceSigningMlDsa65PublicKeyBase64Url: `signing-ml-dsa65-${TARGET_A_KEY}`,
    });

    const approvePost = backend.calls.find(
      (call) => call.method === "POST" && call.path.endsWith("/approve"),
    );
    expect(approvePost?.path).toBe(
      `/api/messaging/e2e/epochs/${EPOCH}/devices/${TARGET_A}/approve`,
    );
    expect(approvePost?.body).toEqual({
      approvingDeviceUuid: OWN_DEVICE,
      approvalSignatureBase64Url: "approval-ed25519",
      approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
      newDeviceKeyId: TARGET_A_KEY,
      newDeviceSigningEd25519PublicKeyBase64Url: `signing-ed25519-${TARGET_A_KEY}`,
      newDeviceSigningMlDsa65PublicKeyBase64Url: `signing-ml-dsa65-${TARGET_A_KEY}`,
    });

    const expectedTargetRequest = {
      userUuid: OWNER,
      keyEpochId: EPOCH,
      targetDeviceUuid: TARGET_A,
      targetDeviceKeyId: TARGET_A_KEY,
      targetBundle: targetBundle(TARGET_A, TARGET_A_KEY),
      targetStatus: "pending",
      approveRecord: approvalRecord(TARGET_A_KEY),
      approverBundle: OWN_BUNDLE,
      approverStatus: "active",
    };
    expect(commands.prepareD2dTarget).toHaveBeenCalledWith(expectedTargetRequest);
    expect(commands.sendD2dRecovery).toHaveBeenCalledWith({
      ...expectedTargetRequest,
      ownerUserUuid: OWNER,
      recoveryRequestId: RECOVERY_REQUEST_ID,
      confirmationHex: FINGERPRINT,
    });

    const recoverPost = backend.calls.find(
      (call) => call.method === "POST" && call.path.endsWith("/recover-key"),
    );
    expect(recoverPost?.path).toBe(
      `/api/messaging/e2e/epochs/${EPOCH}/devices/${TARGET_A}/recover-key`,
    );
    expect(recoverPost?.body).toEqual({
      envelope: { version: 2, recoveryRequestId: RECOVERY_REQUEST_ID },
      trustedDeviceApprovalToken: APPROVE_TOKEN,
    });
  });

  it("skips signing and posting approve when an approve record already exists", async () => {
    const backend = createBackend();
    backend.approvals[TARGET_A] = approvalRecord(TARGET_A_KEY);
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [TARGET_A], failed: [] });
    expect(backend.events).toEqual([
      "get:user-devices",
      "get:pending-devices",
      `get:bundle:${TARGET_A}`,
      `get:approval:${TARGET_A}`,
      `get:bundle:${OWN_DEVICE}`,
      "prepare",
      "send",
      `post:recover-key:${TARGET_A}`,
    ]);
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();

    const recoverPost = backend.calls.find(
      (call) => call.method === "POST" && call.path.endsWith("/recover-key"),
    );
    expect(recoverPost?.body).toEqual({
      envelope: { version: 2, recoveryRequestId: RECOVERY_REQUEST_ID },
    });
    expect(Object.keys(recoverPost?.body ?? {})).toEqual(["envelope"]);
  });

  it("prepares an active target with all approve fields null", async () => {
    const backend = createBackend();
    backend.bundles[TARGET_A] = {
      status: "active",
      bundle: targetBundle(TARGET_A, TARGET_A_KEY),
    };
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [TARGET_A], failed: [] });
    expect(backend.events).toEqual([
      "get:user-devices",
      "get:pending-devices",
      `get:bundle:${TARGET_A}`,
      "prepare",
      "send",
      `post:recover-key:${TARGET_A}`,
    ]);
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();
    expect(commands.prepareD2dTarget).toHaveBeenCalledWith({
      userUuid: OWNER,
      keyEpochId: EPOCH,
      targetDeviceUuid: TARGET_A,
      targetDeviceKeyId: TARGET_A_KEY,
      targetBundle: targetBundle(TARGET_A, TARGET_A_KEY),
      targetStatus: "active",
      approveRecord: null,
      approverBundle: null,
      approverStatus: null,
    });
    expect(commands.sendD2dRecovery).toHaveBeenCalledWith({
      userUuid: OWNER,
      keyEpochId: EPOCH,
      targetDeviceUuid: TARGET_A,
      targetDeviceKeyId: TARGET_A_KEY,
      targetBundle: targetBundle(TARGET_A, TARGET_A_KEY),
      targetStatus: "active",
      approveRecord: null,
      approverBundle: null,
      approverStatus: null,
      ownerUserUuid: OWNER,
      recoveryRequestId: RECOVERY_REQUEST_ID,
      confirmationHex: FINGERPRINT,
    });
    const recoverPost = backend.calls.find(
      (call) => call.method === "POST" && call.path.endsWith("/recover-key"),
    );
    expect(recoverPost?.body).toEqual({
      envelope: { version: 2, recoveryRequestId: RECOVERY_REQUEST_ID },
    });
  });

  it("reports a revoked target without any command or post", async () => {
    const backend = createBackend();
    backend.bundles[TARGET_A] = {
      status: "revoked",
      bundle: targetBundle(TARGET_A, TARGET_A_KEY),
    };
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "revoked" }],
    });
    expect(backend.events).toEqual([
      "get:user-devices",
      "get:pending-devices",
      `get:bundle:${TARGET_A}`,
    ]);
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
    expect(commands.sendD2dRecovery).not.toHaveBeenCalled();
  });

  it("reports a missing target bundle as target_not_found", async () => {
    const backend = createBackend();
    delete backend.bundles[TARGET_A];
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "target_not_found" }],
    });
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports a malformed target bundle read as target_malformed", async () => {
    const backend = createBackend({
      bundle: (deviceUuid) =>
        deviceUuid === TARGET_A ? jsonResponse({ status: "pending" }) : undefined,
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "target_malformed" }],
    });
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports a bundle without deviceKeyId as malformed", async () => {
    const backend = createBackend();
    backend.bundles[TARGET_A] = {
      status: "pending",
      bundle: targetBundle(TARGET_A, TARGET_A_KEY, { deviceKeyId: "   " }),
    };
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "malformed" }],
    });
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports a pending bundle without signing keys as malformed", async () => {
    const backend = createBackend();
    backend.bundles[TARGET_A] = {
      status: "pending",
      bundle: targetBundle(TARGET_A, TARGET_A_KEY, {
        signingEd25519PublicKeyBase64Url: " ",
      }),
    };
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "malformed" }],
    });
    expect(commands.signDeviceApproval).not.toHaveBeenCalled();
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports an inactive own bundle as source_not_active", async () => {
    const backend = createBackend();
    backend.bundles[OWN_DEVICE] = { status: "pending", bundle: OWN_BUNDLE };
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "source_not_active" }],
    });
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports a failed approve POST as approve_failed without prepare or post", async () => {
    const backend = createBackend({
      approvePost: () =>
        jsonResponse({ code: "messaging.e2e.devices.approval_signature_invalid" }, 400),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "approve_failed" }],
    });
    expect(backend.events).toEqual([
      "get:user-devices",
      "get:pending-devices",
      `get:bundle:${TARGET_A}`,
      `get:approval:${TARGET_A}`,
      "sign",
      `post:approve:${TARGET_A}`,
    ]);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
    expect(commands.sendD2dRecovery).not.toHaveBeenCalled();
  });

  it("reports a missing approve record after the approve POST as approve_failed", async () => {
    const backend = createBackend({
      approvePost: (deviceUuid) =>
        jsonResponse({
          deviceUuid,
          trustedDeviceApprovalToken: APPROVE_TOKEN,
          trustedDeviceApprovalTokenExpiresAt: TIMESTAMP,
        }),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "approve_failed" }],
    });
    expect(backend.events).toEqual([
      "get:user-devices",
      "get:pending-devices",
      `get:bundle:${TARGET_A}`,
      `get:approval:${TARGET_A}`,
      "sign",
      `post:approve:${TARGET_A}`,
      `get:approval:${TARGET_A}`,
    ]);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports a thrown signDeviceApproval as approve_failed", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);
    commands.signDeviceApproval.mockImplementation(async () => {
      throw new Error("native sign failed");
    });

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "approve_failed" }],
    });
    expect(
      backend.calls.some((call) => call.method === "POST" && call.path.endsWith("/approve")),
    ).toBe(false);
    expect(commands.prepareD2dTarget).not.toHaveBeenCalled();
  });

  it("reports a prepare id mismatch as prepare_mismatch", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);
    commands.prepareD2dTarget.mockImplementation(async (request) => ({
      requestId: 2,
      deviceUuid: request.targetDeviceUuid,
      deviceKeyId: "other-key",
      fingerprintHex: FINGERPRINT,
    }));

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "prepare_mismatch" }],
    });
    expect(commands.sendD2dRecovery).not.toHaveBeenCalled();
    expect(
      backend.calls.some((call) => call.method === "POST" && call.path.endsWith("/recover-key")),
    ).toBe(false);
  });

  it("reports a thrown sendD2dRecovery as send_failed", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);
    commands.sendD2dRecovery.mockImplementation(async () => {
      throw new Error("native send failed");
    });

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "send_failed" }],
    });
    expect(
      backend.calls.some((call) => call.method === "POST" && call.path.endsWith("/recover-key")),
    ).toBe(false);
  });

  it("reports a failed recover-key POST as post_failed", async () => {
    const backend = createBackend({
      recoverPost: () => jsonResponse({ code: "messaging.e2e.recovery.failed" }, 409),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "post_failed" }],
    });
  });

  it("contains a failed target and still approves the next one", async () => {
    const backend = createBackend({
      pending: () =>
        jsonResponse({
          devices: [
            { deviceUuid: TARGET_A, deviceKeyId: TARGET_A_KEY },
            { deviceUuid: TARGET_B, deviceKeyId: TARGET_B_KEY },
          ],
          autoApproveDeviceUuids: [TARGET_A, TARGET_B],
        }),
    });
    backend.bundles[TARGET_B] = {
      status: "pending",
      bundle: targetBundle(TARGET_B, TARGET_B_KEY),
    };
    const commands = createCommands(backend.events);
    commands.prepareD2dTarget.mockImplementation(async (request) => {
      backend.events.push("prepare");
      if (request.targetDeviceUuid === TARGET_A) {
        throw new Error("native prepare failed");
      }
      return {
        requestId: 2,
        deviceUuid: request.targetDeviceUuid,
        deviceKeyId: request.targetDeviceKeyId,
        fingerprintHex: FINGERPRINT,
      };
    });

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [TARGET_B],
      failed: [{ deviceUuid: TARGET_A, code: "prepare_failed" }],
    });
    expect(commands.prepareD2dTarget).toHaveBeenCalledTimes(2);
    const recoverPosts = backend.calls.filter(
      (call) => call.method === "POST" && call.path.endsWith("/recover-key"),
    );
    expect(recoverPosts).toHaveLength(1);
    expect(recoverPosts[0]?.path).toBe(
      `/api/messaging/e2e/epochs/${EPOCH}/devices/${TARGET_B}/recover-key`,
    );
  });

  it("contains a revoked target and still approves the next one", async () => {
    const backend = createBackend({
      pending: () =>
        jsonResponse({
          devices: [
            { deviceUuid: TARGET_A, deviceKeyId: TARGET_A_KEY },
            { deviceUuid: TARGET_B, deviceKeyId: TARGET_B_KEY },
          ],
          autoApproveDeviceUuids: [TARGET_A, TARGET_B],
        }),
    });
    backend.bundles[TARGET_A] = {
      status: "revoked",
      bundle: targetBundle(TARGET_A, TARGET_A_KEY),
    };
    backend.bundles[TARGET_B] = {
      status: "pending",
      bundle: targetBundle(TARGET_B, TARGET_B_KEY),
    };
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({
      approved: [TARGET_B],
      failed: [{ deviceUuid: TARGET_A, code: "revoked" }],
    });
  });

  it("deduplicates repeated auto-approve targets", async () => {
    const backend = createBackend({
      pending: () =>
        jsonResponse({
          devices: [{ deviceUuid: TARGET_A, deviceKeyId: TARGET_A_KEY }],
          autoApproveDeviceUuids: [TARGET_A, TARGET_A.toUpperCase()],
        }),
    });
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, baseDeps(backend, commands));

    expect(result).toEqual({ approved: [TARGET_A], failed: [] });
    expect(commands.prepareD2dTarget).toHaveBeenCalledTimes(1);
    expect(commands.sendD2dRecovery).toHaveBeenCalledTimes(1);
  });

  it("prefers newRecoveryRequestId over newUuid and trims it", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, {
      ...baseDeps(backend, commands),
      newRecoveryRequestId: () => ` ${RECOVERY_REQUEST_ID} `,
      newUuid: () => "33333333-4444-4555-8666-777777777777",
    });

    expect(result).toEqual({ approved: [TARGET_A], failed: [] });
    expect(commands.sendD2dRecovery).toHaveBeenCalledWith(
      expect.objectContaining({ recoveryRequestId: RECOVERY_REQUEST_ID }),
    );
  });

  it("falls back to newUuid when newRecoveryRequestId is absent or blank", async () => {
    const fallbackId = "33333333-4444-4555-8666-777777777777";
    const backend = createBackend();
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, {
      ...baseDeps(backend, commands),
      newRecoveryRequestId: () => "   ",
      newUuid: () => fallbackId,
    });

    expect(result).toEqual({ approved: [TARGET_A], failed: [] });
    expect(commands.sendD2dRecovery).toHaveBeenCalledWith(
      expect.objectContaining({ recoveryRequestId: fallbackId }),
    );
  });

  it("fails send when every generated recovery request id is blank", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);

    const result = await autoApprovePendingV2DevicesForOwner(OWNER, {
      ...baseDeps(backend, commands),
      newRecoveryRequestId: () => "   ",
      newUuid: () => "  ",
    });

    expect(result).toEqual({
      approved: [],
      failed: [{ deviceUuid: TARGET_A, code: "send_failed" }],
    });
    expect(commands.sendD2dRecovery).not.toHaveBeenCalled();
  });

  it("uses the stored device uuid, UUIDv4 defaults and one lazy commands singleton", async () => {
    const backend = createBackend();
    const commands = createCommands(backend.events);
    mocks.createFscpV2Commands.mockReturnValue(commands.commands);

    const first = await autoApprovePendingV2DevicesForOwner(OWNER, {
      fetchImpl: backend.fetchImpl,
    });
    const second = await autoApprovePendingV2DevicesForOwner(` ${OWNER} `, {
      fetchImpl: backend.fetchImpl,
    });

    expect(first).toEqual({ approved: [TARGET_A], failed: [] });
    expect(second).toEqual({ approved: [TARGET_A], failed: [] });
    expect(mocks.createFscpV2Commands).toHaveBeenCalledTimes(1);
    expect(mocks.storedDeviceUuid).toHaveBeenCalledTimes(2);
    expect(commands.signDeviceApproval).toHaveBeenCalledWith(
      expect.objectContaining({ approvingDeviceUuid: OWN_DEVICE }),
    );
    expect(commands.sendD2dRecovery).toHaveBeenCalledTimes(2);
    expect(commands.sendD2dRecovery.mock.calls[0]?.[0]?.recoveryRequestId).toMatch(
      UUID_V4_PATTERN,
    );
  });

  it("exposes the closed failure vocabulary", () => {
    expect(V2_AUTO_APPROVE_SOURCE_FAILURE_CODES).toEqual({
      targetNotFound: "target_not_found",
      targetMalformed: "target_malformed",
      malformed: "malformed",
      revoked: "revoked",
      approveFailed: "approve_failed",
      sourceNotActive: "source_not_active",
      prepareFailed: "prepare_failed",
      prepareMismatch: "prepare_mismatch",
      sendFailed: "send_failed",
      postFailed: "post_failed",
      unexpected: "unexpected",
    });
  });
});
