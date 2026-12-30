import { describe, expect, it } from "vitest";

import type { FscpV2DeviceBundlesDto, FscpV2DeviceBundlesRequest } from "./bridge";
import { FscpV2BridgeError } from "./v2";
import { FscpV2HostError } from "./v2_host";
import {
  FSCP_V2_ACTIVATION_BUNDLE_REVISION,
  FSCP_V2_ACTIVATION_CODES,
  createFscpV2Activation,
  type FscpV2ActivationApi,
  type FscpV2ActivationOutcome,
  type FscpV2ActivationParams,
} from "./v2_activation";

const OWNER = "owner-1";
const DEVICE = "device-1";
const EPOCH = "epoch-1";
const DEVICE_KEY = "device-key-1";

const BASE_PARAMS: FscpV2ActivationParams = {
  deviceUuid: DEVICE,
  keyEpochId: EPOCH,
  ownerUserUuid: OWNER,
};

/** The public pending bundle the FFI assembles alongside the active one; activation never reads it. */
function pendingBundle(): Record<string, unknown> {
  return {
    bundleRevision: FSCP_V2_ACTIVATION_BUNDLE_REVISION,
    deviceKeyId: DEVICE_KEY,
    deviceUuid: DEVICE,
    keyEpochId: EPOCH,
    oneTimePreKeys: [],
    previewKey: null,
    userUuid: OWNER,
    version: 2,
  };
}

function accountIdentity(
  overrides: Readonly<Record<string, unknown>> = {},
): Record<string, unknown> {
  return {
    ed25519PublicKeyBase64Url: "account-ed25519",
    mlDsa65PublicKeyBase64Url: "account-ml-dsa-65",
    signature: {
      ed25519Base64Url: "signature-ed25519",
      mlDsa65Base64Url: "signature-ml-dsa-65",
    },
    ...overrides,
  };
}

/** The approved §3.2 active bundle the FFI assembles for `BASE_PARAMS`. */
function activeBundle(): Record<string, unknown> {
  return {
    ...pendingBundle(),
    accountIdentity: accountIdentity(),
  };
}

function withIdentity(identity: unknown): Record<string, unknown> {
  return { ...activeBundle(), accountIdentity: identity };
}

function bundlesDto(active: unknown): FscpV2DeviceBundlesDto {
  return {
    activeBundle: active as Record<string, unknown>,
    pendingBundle: pendingBundle(),
    requestId: 1,
  };
}

type ApprovalResult = Awaited<ReturnType<FscpV2ActivationApi["getApproval"]>>;
type ActiveDevicesResult = Awaited<ReturnType<FscpV2ActivationApi["getActiveDevices"]>>;
type PutActiveBundleRequest = Parameters<FscpV2ActivationApi["putActiveBundle"]>[0];
type PutActiveBundleResult = Awaited<ReturnType<FscpV2ActivationApi["putActiveBundle"]>>;
type InvalidReason = Extract<FscpV2ActivationOutcome, { kind: "invalid-bundle" }>["reason"];

const ACTIVE_DEVICES: ActiveDevicesResult = {
  devices: [{ deviceKeyId: DEVICE_KEY, deviceUuid: DEVICE }],
  ok: true,
  primaryKeyEpochId: EPOCH,
};

/** Records call order across both ports, so the choreography is asserted as one sequence. */
class FakeActivationCommands {
  readonly order: string[];
  readonly deviceBundlesCalls: FscpV2DeviceBundlesRequest[] = [];

  deviceBundlesHandler: (request: FscpV2DeviceBundlesRequest) => Promise<FscpV2DeviceBundlesDto> =
    () => Promise.resolve(bundlesDto(activeBundle()));

  constructor(order: string[]) {
    this.order = order;
  }

  deviceBundles(request: FscpV2DeviceBundlesRequest): Promise<FscpV2DeviceBundlesDto> {
    this.order.push("deviceBundles");
    this.deviceBundlesCalls.push(request);
    return this.deviceBundlesHandler(request);
  }
}

class FakeActivationApi {
  readonly order: string[];
  readonly approvalCalls: string[] = [];
  readonly activeDevicesCalls: string[] = [];
  readonly putCalls: PutActiveBundleRequest[] = [];

  approvalHandler: (deviceUuid: string) => Promise<ApprovalResult> = () =>
    Promise.resolve({ ok: true });
  activeDevicesHandler: (ownerUserUuid: string) => Promise<ActiveDevicesResult> = () =>
    Promise.resolve(ACTIVE_DEVICES);
  putHandler: (params: PutActiveBundleRequest) => Promise<PutActiveBundleResult> = () =>
    Promise.resolve({ ok: true });

  constructor(order: string[]) {
    this.order = order;
  }

  getApproval(deviceUuid: string): Promise<ApprovalResult> {
    this.order.push("getApproval");
    this.approvalCalls.push(deviceUuid);
    return this.approvalHandler(deviceUuid);
  }

  getActiveDevices(ownerUserUuid: string): Promise<ActiveDevicesResult> {
    this.order.push("getActiveDevices");
    this.activeDevicesCalls.push(ownerUserUuid);
    return this.activeDevicesHandler(ownerUserUuid);
  }

  putActiveBundle(params: PutActiveBundleRequest): Promise<PutActiveBundleResult> {
    this.order.push("putActiveBundle");
    this.putCalls.push(params);
    return this.putHandler(params);
  }
}

function setup(): {
  order: string[];
  commands: FakeActivationCommands;
  api: FakeActivationApi;
  activation: ReturnType<typeof createFscpV2Activation>;
} {
  const order: string[] = [];
  const commands = new FakeActivationCommands(order);
  const api = new FakeActivationApi(order);
  return { order, commands, api, activation: createFscpV2Activation(commands, api) };
}

describe("the v2 activation choreographer", () => {
  it("reads the approval and the native active bundle, then PUTs exactly that bundle", async () => {
    const { order, commands, api, activation } = setup();
    const served = activeBundle();
    commands.deviceBundlesHandler = () => Promise.resolve(bundlesDto(served));

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "active" });
    expect(order).toEqual(["getApproval", "deviceBundles", "putActiveBundle"]);
    expect(api.approvalCalls).toEqual([DEVICE]);
    expect(commands.deviceBundlesCalls).toEqual([{ ownerUserUuid: OWNER }]);
    expect(api.putCalls).toHaveLength(1);
    expect(api.putCalls[0]).toEqual({ bundle: served, deviceUuid: DEVICE, keyEpochId: EPOCH });
    expect(api.putCalls[0]?.bundle).toBe(served);
  });

  it("matches bundle ids case-insensitively and uploads the bundle unchanged", async () => {
    const { commands, api, activation } = setup();
    const served = {
      ...activeBundle(),
      deviceUuid: "  Device-1 ",
      keyEpochId: " EPOCH-1 ",
      userUuid: "OWNER-1",
    };
    commands.deviceBundlesHandler = () => Promise.resolve(bundlesDto(served));

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "active" });
    expect(api.putCalls).toHaveLength(1);
    expect(api.putCalls[0]).toEqual({ bundle: served, deviceUuid: DEVICE, keyEpochId: EPOCH });
    expect(api.putCalls[0]?.bundle).toBe(served);
  });

  it("reports not-approved only for the approval_not_found 404 and stops before the bundle read", async () => {
    const { order, commands, api, activation } = setup();
    api.approvalHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ACTIVATION_CODES.approvalNotFound,
        ok: false,
        status: 404,
      });

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "not-approved" });
    expect(order).toEqual(["getApproval"]);
    expect(api.approvalCalls).toEqual([DEVICE]);
    expect(commands.deviceBundlesCalls).toHaveLength(0);
    expect(api.putCalls).toHaveLength(0);
  });

  it("surfaces other approval refusals at the approval stage, including a 404 with another code", async () => {
    const refusals: readonly Readonly<{ status: number; code: string | null }>[] = [
      { code: null, status: 404 },
      { code: "messaging.e2e.devices.approval_revoked", status: 404 },
      { code: FSCP_V2_ACTIVATION_CODES.notAllowedInAccountState, status: 403 },
      { code: null, status: 500 },
    ];

    for (const refusal of refusals) {
      const { order, commands, api, activation } = setup();
      api.approvalHandler = () =>
        Promise.resolve({ code: refusal.code, ok: false, status: refusal.status });

      const outcome = await activation.activate(BASE_PARAMS);

      expect(outcome).toEqual({
        kind: "rejected",
        stage: "approval",
        status: refusal.status,
        code: refusal.code,
      });
      expect(order).toEqual(["getApproval"]);
      expect(commands.deviceBundlesCalls).toHaveLength(0);
      expect(api.putCalls).toHaveLength(0);
    }
  });

  it("refuses an active bundle that fails shape, revision, owner, device, epoch or identity checks", async () => {
    const missingUserUuid = activeBundle();
    delete missingUserUuid.userUuid;
    const missingIdentity = activeBundle();
    delete missingIdentity.accountIdentity;

    const invalid: readonly Readonly<{ name: string; active: unknown; reason: InvalidReason }>[] = [
      { active: null, name: "null", reason: "shape" },
      { active: [], name: "an array", reason: "shape" },
      {
        active: { ...activeBundle(), deviceKeyId: " " },
        name: "a blank deviceKeyId",
        reason: "shape",
      },
      { active: missingUserUuid, name: "a missing userUuid", reason: "shape" },
      { active: { ...activeBundle(), bundleRevision: 2 }, name: "revision 2", reason: "revision" },
      {
        active: { ...activeBundle(), userUuid: "owner-2" },
        name: "another owner",
        reason: "owner",
      },
      {
        active: { ...activeBundle(), deviceUuid: "device-2" },
        name: "another device",
        reason: "device",
      },
      {
        active: { ...activeBundle(), keyEpochId: "epoch-2" },
        name: "another epoch",
        reason: "epoch",
      },
      { active: missingIdentity, name: "a missing accountIdentity", reason: "identity" },
      { active: withIdentity(null), name: "a null accountIdentity", reason: "identity" },
      {
        active: withIdentity(accountIdentity({ ed25519PublicKeyBase64Url: " " })),
        name: "a blank account Ed25519 key",
        reason: "identity",
      },
      {
        active: withIdentity({ ed25519PublicKeyBase64Url: "account-ed25519" }),
        name: "a missing account ML-DSA-65 key",
        reason: "identity",
      },
      {
        active: withIdentity({
          ed25519PublicKeyBase64Url: "account-ed25519",
          mlDsa65PublicKeyBase64Url: "account-ml-dsa-65",
        }),
        name: "a missing signature",
        reason: "identity",
      },
      {
        active: withIdentity(
          accountIdentity({
            signature: { ed25519Base64Url: " ", mlDsa65Base64Url: "signature-ml-dsa-65" },
          }),
        ),
        name: "a blank signature Ed25519 value",
        reason: "identity",
      },
      {
        active: withIdentity(accountIdentity({ signature: { ed25519Base64Url: "signature" } })),
        name: "a missing signature ML-DSA-65 value",
        reason: "identity",
      },
    ];

    for (const testCase of invalid) {
      const { order, commands, api, activation } = setup();
      commands.deviceBundlesHandler = () => Promise.resolve(bundlesDto(testCase.active));

      const outcome = await activation.activate(BASE_PARAMS);

      expect(outcome, testCase.name).toEqual({
        kind: "invalid-bundle",
        reason: testCase.reason,
      });
      expect(order, testCase.name).toEqual(["getApproval", "deviceBundles"]);
      expect(commands.deviceBundlesCalls, testCase.name).toHaveLength(1);
      expect(api.putCalls, testCase.name).toHaveLength(0);
    }
  });

  it("maps the account-state PUT code and keeps the server code", async () => {
    const { order, api, activation } = setup();
    api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ACTIVATION_CODES.notAllowedInAccountState,
        ok: false,
        status: 403,
      });

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "account-state",
      code: FSCP_V2_ACTIVATION_CODES.notAllowedInAccountState,
    });
    expect(order).toEqual(["getApproval", "deviceBundles", "putActiveBundle"]);
    expect(api.putCalls).toHaveLength(1);
    expect(api.activeDevicesCalls).toHaveLength(0);
  });

  it("treats a revision conflict as active when the active-device list already contains the device", async () => {
    const { order, api, activation } = setup();
    api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
        ok: false,
        status: 409,
      });
    api.activeDevicesHandler = () =>
      Promise.resolve({
        devices: [
          { deviceKeyId: "other-key", deviceUuid: "other-device" },
          { deviceKeyId: DEVICE_KEY, deviceUuid: "  Device-1  " },
        ],
        ok: true,
        primaryKeyEpochId: EPOCH,
      });

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "active" });
    expect(order).toEqual([
      "getApproval",
      "deviceBundles",
      "putActiveBundle",
      "getActiveDevices",
    ]);
    expect(api.activeDevicesCalls).toEqual([OWNER]);
  });

  it("reports the revision conflict when the device is absent from the active list", async () => {
    const { order, api, activation } = setup();
    api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
        ok: false,
        status: 409,
      });
    api.activeDevicesHandler = () =>
      Promise.resolve({
        devices: [{ deviceKeyId: "other-key", deviceUuid: "other-device" }],
        ok: true,
        primaryKeyEpochId: EPOCH,
      });

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "conflict",
      code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
    });
    expect(order).toEqual([
      "getApproval",
      "deviceBundles",
      "putActiveBundle",
      "getActiveDevices",
    ]);
    expect(api.activeDevicesCalls).toEqual([OWNER]);
  });

  it("surfaces an active-device read failure after a conflict at the devices stage", async () => {
    const { api, activation } = setup();
    api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
        ok: false,
        status: 409,
      });
    api.activeDevicesHandler = () =>
      Promise.resolve({ code: "messaging.e2e.devices.read_failed", ok: false, status: 500 });

    const outcome = await activation.activate(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "rejected",
      stage: "devices",
      status: 500,
      code: "messaging.e2e.devices.read_failed",
    });
    expect(api.activeDevicesCalls).toEqual([OWNER]);
  });

  it("maps every other PUT refusal to rejected at the bundle stage", async () => {
    const refusals: readonly Readonly<{ status: number; code: string | null }>[] = [
      { code: "messaging.e2e.devices.pending_limit_exceeded", status: 409 },
      { code: null, status: 500 },
    ];

    for (const refusal of refusals) {
      const { api, activation } = setup();
      api.putHandler = () => Promise.resolve({ code: refusal.code, ok: false, status: refusal.status });

      const outcome = await activation.activate(BASE_PARAMS);

      expect(outcome).toEqual({
        kind: "rejected",
        stage: "bundle",
        status: refusal.status,
        code: refusal.code,
      });
      expect(api.putCalls).toHaveLength(1);
      expect(api.activeDevicesCalls).toHaveLength(0);
    }
  });

  it("propagates FFI and transport rejections unchanged instead of turning them into outcomes", async () => {
    const approvalFailure = new Error("transport unavailable");
    const duringApproval = setup();
    duringApproval.api.approvalHandler = () => Promise.reject(approvalFailure);

    const approvalError = await duringApproval.activation
      .activate(BASE_PARAMS)
      .catch((value: unknown) => value);

    expect(approvalError).toBe(approvalFailure);
    expect(duringApproval.commands.deviceBundlesCalls).toHaveLength(0);

    const bundleFailure = new FscpV2BridgeError(
      "timeout",
      "flora-client-ffi: v2 command 14 timed out",
    );
    const duringBundles = setup();
    duringBundles.commands.deviceBundlesHandler = () => Promise.reject(bundleFailure);

    const bundleError = await duringBundles.activation
      .activate(BASE_PARAMS)
      .catch((value: unknown) => value);

    expect(bundleError).toBe(bundleFailure);
    expect(duringBundles.api.putCalls).toHaveLength(0);

    const putFailure = new Error("socket hang up");
    const duringPut = setup();
    duringPut.api.putHandler = () => Promise.reject(putFailure);

    const putError = await duringPut.activation
      .activate(BASE_PARAMS)
      .catch((value: unknown) => value);

    expect(putError).toBe(putFailure);

    const devicesFailure = new FscpV2BridgeError(
      "rejected",
      "flora-client-ffi: v2 command 15 was rejected (error code 4)",
      { errorCode: 4 },
    );
    const duringDevices = setup();
    duringDevices.api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ACTIVATION_CODES.bundleRevisionConflict,
        ok: false,
        status: 409,
      });
    duringDevices.api.activeDevicesHandler = () => Promise.reject(devicesFailure);

    const devicesError = await duringDevices.activation
      .activate(BASE_PARAMS)
      .catch((value: unknown) => value);

    expect(devicesError).toBe(devicesFailure);
  });

  it("rejects blank ids before any port call", async () => {
    const invalid: FscpV2ActivationParams[] = [
      { ...BASE_PARAMS, ownerUserUuid: "   " },
      { ...BASE_PARAMS, deviceUuid: "" },
      { ...BASE_PARAMS, keyEpochId: " " },
      { ...BASE_PARAMS, ownerUserUuid: undefined as unknown as string },
    ];

    for (const params of invalid) {
      const { order, commands, api, activation } = setup();

      const error = await activation.activate(params).catch((value: unknown) => value);

      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
      expect(order).toHaveLength(0);
      expect(api.approvalCalls).toHaveLength(0);
      expect(commands.deviceBundlesCalls).toHaveLength(0);
      expect(api.putCalls).toHaveLength(0);
      expect(api.activeDevicesCalls).toHaveLength(0);
    }
  });
});
