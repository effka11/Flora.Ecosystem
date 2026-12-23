import { describe, expect, it } from "vitest";

import type {
  FscpV2DeviceApprovalDto,
  FscpV2SignDeviceApprovalRequest,
} from "./bridge";
import { FscpV2BridgeError } from "./v2";
import { FscpV2HostError } from "./v2_host";
import {
  FSCP_V2_APPROVE_CODES,
  createFscpV2Approval,
  type FscpV2ApproveActiveDevices,
  type FscpV2ApproveApi,
  type FscpV2ApproveOutcome,
  type FscpV2ApproveParams,
} from "./v2_approve";

const OWNER = "owner-1";
const APPROVING_DEVICE = "approver-device";
const EPOCH = "epoch-1";
const NEW_DEVICE = "new-device";
const NEW_DEVICE_KEY = "new-device-key";
const ED_PUBLIC = "ed-public";
const ML_DSA_PUBLIC = "ml-dsa-public";

const BASE_PARAMS: FscpV2ApproveParams = {
  approvingDeviceUuid: APPROVING_DEVICE,
  keyEpochId: EPOCH,
  newDeviceKeyId: NEW_DEVICE_KEY,
  newDeviceSigningEd25519PublicKeyBase64Url: ED_PUBLIC,
  newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA_PUBLIC,
  newDeviceUuid: NEW_DEVICE,
  ownerUserUuid: OWNER,
};

const ACTIVE_DEVICES: FscpV2ApproveActiveDevices = {
  devices: [{ deviceKeyId: "approver-key", deviceUuid: APPROVING_DEVICE }],
  ok: true,
  primaryKeyEpochId: EPOCH,
};

type PostApprovalRequest = Parameters<FscpV2ApproveApi["postApproval"]>[0];
type PostApprovalResult = Awaited<ReturnType<FscpV2ApproveApi["postApproval"]>>;

/** Records call order across both ports, so the choreography is asserted as one sequence. */
class FakeApproveCommands {
  readonly order: string[];
  readonly signCalls: FscpV2SignDeviceApprovalRequest[] = [];

  signHandler: (request: FscpV2SignDeviceApprovalRequest) => Promise<FscpV2DeviceApprovalDto>;

  constructor(order: string[]) {
    this.order = order;
    this.signHandler = (request) =>
      Promise.resolve({
        approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
        approvalSignatureBase64Url: "approval-ed25519",
        approvingDeviceUuid: request.approvingDeviceUuid,
        requestId: 1,
      });
  }

  signDeviceApproval(
    request: FscpV2SignDeviceApprovalRequest,
  ): Promise<FscpV2DeviceApprovalDto> {
    this.order.push("signDeviceApproval");
    this.signCalls.push(request);
    return this.signHandler(request);
  }
}

class FakeApproveApi {
  readonly order: string[];
  readonly activeDevicesCalls: string[] = [];
  readonly postCalls: PostApprovalRequest[] = [];

  activeDevices: FscpV2ApproveActiveDevices = ACTIVE_DEVICES;
  postHandler: (params: PostApprovalRequest) => Promise<PostApprovalResult>;

  constructor(order: string[]) {
    this.order = order;
    this.postHandler = (params) =>
      Promise.resolve({
        deviceUuid: params.deviceUuid,
        ok: true,
        trustedDeviceApprovalToken: "approval-token",
        trustedDeviceApprovalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
      });
  }

  getActiveDevices(ownerUserUuid: string): Promise<FscpV2ApproveActiveDevices> {
    this.order.push("getActiveDevices");
    this.activeDevicesCalls.push(ownerUserUuid);
    return Promise.resolve(this.activeDevices);
  }

  postApproval(params: PostApprovalRequest): Promise<PostApprovalResult> {
    this.order.push("postApproval");
    this.postCalls.push(params);
    return this.postHandler(params);
  }
}

function setup(): {
  order: string[];
  commands: FakeApproveCommands;
  api: FakeApproveApi;
  approval: ReturnType<typeof createFscpV2Approval>;
} {
  const order: string[] = [];
  const commands = new FakeApproveCommands(order);
  const api = new FakeApproveApi(order);
  return { order, commands, api, approval: createFscpV2Approval(commands, api) };
}

describe("the v2 approval choreographer", () => {
  it("lists active devices, signs the approval natively and posts exactly the §3.4 body", async () => {
    const { order, commands, api, approval } = setup();
    api.postHandler = () =>
      Promise.resolve({
        deviceUuid: "New-Device",
        ok: true,
        trustedDeviceApprovalToken: "approval-token",
        trustedDeviceApprovalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
      });

    const outcome = await approval.approve(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "approved",
      deviceUuid: "New-Device",
      approvalToken: "approval-token",
      approvalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
    });
    expect(order).toEqual(["getActiveDevices", "signDeviceApproval", "postApproval"]);
    expect(api.activeDevicesCalls).toEqual([OWNER]);
    expect(commands.signCalls).toEqual([
      {
        approvingDeviceStatus: "active",
        approvingDeviceUuid: APPROVING_DEVICE,
        keyEpochId: EPOCH,
        newDeviceKeyId: NEW_DEVICE_KEY,
        newDeviceSigningEd25519PublicKeyBase64Url: ED_PUBLIC,
        newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA_PUBLIC,
        newDeviceUuid: NEW_DEVICE,
        ownerUserUuid: OWNER,
      },
    ]);
    expect(api.postCalls).toEqual([
      {
        approvalMlDsa65SignatureBase64Url: "approval-ml-dsa65",
        approvalSignatureBase64Url: "approval-ed25519",
        approvingDeviceUuid: APPROVING_DEVICE,
        deviceUuid: NEW_DEVICE,
        keyEpochId: EPOCH,
        newDeviceKeyId: NEW_DEVICE_KEY,
        newDeviceSigningEd25519PublicKeyBase64Url: ED_PUBLIC,
        newDeviceSigningMlDsa65PublicKeyBase64Url: ML_DSA_PUBLIC,
      },
    ]);
  });

  it("compares the server epoch and approver case-insensitively and posts the expected epoch", async () => {
    const { commands, api, approval } = setup();
    api.activeDevices = {
      devices: [{ deviceKeyId: "approver-key", deviceUuid: "  Approver-Device  " }],
      ok: true,
      primaryKeyEpochId: " EPOCH-1 ",
    };

    const outcome = await approval.approve(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "approved",
      deviceUuid: NEW_DEVICE,
      approvalToken: "approval-token",
      approvalTokenExpiresAt: "2026-12-06T12:00:00.000Z",
    });
    expect(commands.signCalls).toHaveLength(1);
    expect(api.postCalls).toHaveLength(1);
    expect(api.postCalls[0]?.keyEpochId).toBe(EPOCH);
    expect(api.postCalls[0]?.approvingDeviceUuid).toBe(APPROVING_DEVICE);
  });

  it("reports not-bootstrapped and stops before signing or posting", async () => {
    const { order, commands, api, approval } = setup();
    api.activeDevices = { devices: [], ok: true, primaryKeyEpochId: null };

    const outcome: FscpV2ApproveOutcome = await approval.approve(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "not-bootstrapped" });
    expect(order).toEqual(["getActiveDevices"]);
    expect(commands.signCalls).toHaveLength(0);
    expect(api.postCalls).toHaveLength(0);
  });

  it("reports an epoch mismatch with both epochs before signing", async () => {
    const { order, commands, api, approval } = setup();
    api.activeDevices = { ...ACTIVE_DEVICES, primaryKeyEpochId: "epoch-2" };

    const outcome = await approval.approve(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "epoch-mismatch",
      serverEpoch: "epoch-2",
      expectedEpoch: EPOCH,
    });
    expect(order).toEqual(["getActiveDevices"]);
    expect(commands.signCalls).toHaveLength(0);
    expect(api.postCalls).toHaveLength(0);
  });

  it("reports not-active when the approving device is absent from the active list", async () => {
    const { order, commands, api, approval } = setup();
    api.activeDevices = {
      devices: [{ deviceKeyId: "other-key", deviceUuid: "other-device" }],
      ok: true,
      primaryKeyEpochId: EPOCH,
    };

    const outcome = await approval.approve(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "not-active" });
    expect(order).toEqual(["getActiveDevices"]);
    expect(commands.signCalls).toHaveLength(0);
    expect(api.postCalls).toHaveLength(0);
  });

  it("surfaces an active-device refusal with its status and code", async () => {
    const refusals: readonly Readonly<{ status: number; code: string | null }>[] = [
      { code: FSCP_V2_APPROVE_CODES.notAllowedInAccountState, status: 403 },
      { code: null, status: 500 },
    ];

    for (const refusal of refusals) {
      const { commands, api, approval } = setup();
      api.activeDevices = { code: refusal.code, ok: false, status: refusal.status };

      const outcome = await approval.approve(BASE_PARAMS);

      expect(outcome).toEqual({
        kind: "rejected",
        stage: "devices",
        status: refusal.status,
        code: refusal.code,
      });
      expect(commands.signCalls).toHaveLength(0);
      expect(api.postCalls).toHaveLength(0);
    }
  });

  it("maps signature, revision-conflict and account-state codes to their outcomes", async () => {
    const cases: readonly Readonly<{
      code: string;
      kind: "signature-invalid" | "conflict" | "account-state";
      status: number;
    }>[] = [
      { code: FSCP_V2_APPROVE_CODES.signatureInvalid, kind: "signature-invalid", status: 400 },
      { code: FSCP_V2_APPROVE_CODES.bundleRevisionConflict, kind: "conflict", status: 409 },
      { code: FSCP_V2_APPROVE_CODES.notAllowedInAccountState, kind: "account-state", status: 403 },
    ];

    for (const testCase of cases) {
      const { api, approval } = setup();
      api.postHandler = () =>
        Promise.resolve({ code: testCase.code, ok: false, status: testCase.status });

      const outcome = await approval.approve(BASE_PARAMS);

      expect(outcome).toEqual({ kind: testCase.kind, code: testCase.code });
      expect(api.postCalls).toHaveLength(1);
    }
  });

  it("maps every other approve refusal to rejected at the approve stage", async () => {
    const refusals: readonly Readonly<{ status: number; code: string | null }>[] = [
      { code: null, status: 404 },
      { code: "messaging.e2e.devices.pending_limit_exceeded", status: 409 },
      { code: "internal", status: 500 },
    ];

    for (const refusal of refusals) {
      const { api, approval } = setup();
      api.postHandler = () =>
        Promise.resolve({ code: refusal.code, ok: false, status: refusal.status });

      const outcome = await approval.approve(BASE_PARAMS);

      expect(outcome).toEqual({
        kind: "rejected",
        stage: "approve",
        status: refusal.status,
        code: refusal.code,
      });
      expect(api.postCalls).toHaveLength(1);
    }
  });

  it("reports approved with null tokens when the server issues none", async () => {
    const { api, approval } = setup();
    api.postHandler = (params) =>
      Promise.resolve({
        deviceUuid: params.deviceUuid,
        ok: true,
        trustedDeviceApprovalToken: null,
        trustedDeviceApprovalTokenExpiresAt: null,
      });

    const outcome = await approval.approve(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "approved",
      deviceUuid: NEW_DEVICE,
      approvalToken: null,
      approvalTokenExpiresAt: null,
    });
  });

  it("rejects blank ids and keys before any port call", async () => {
    const invalid: FscpV2ApproveParams[] = [
      { ...BASE_PARAMS, ownerUserUuid: "   " },
      { ...BASE_PARAMS, approvingDeviceUuid: "" },
      { ...BASE_PARAMS, keyEpochId: " " },
      { ...BASE_PARAMS, newDeviceUuid: "" },
      { ...BASE_PARAMS, newDeviceKeyId: " " },
      { ...BASE_PARAMS, newDeviceSigningEd25519PublicKeyBase64Url: "" },
      { ...BASE_PARAMS, newDeviceSigningMlDsa65PublicKeyBase64Url: " " },
      { ...BASE_PARAMS, ownerUserUuid: undefined as unknown as string },
    ];

    for (const params of invalid) {
      const { order, commands, api, approval } = setup();

      const error = await approval.approve(params).catch((value: unknown) => value);

      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
      expect(order).toHaveLength(0);
      expect(commands.signCalls).toHaveLength(0);
      expect(api.postCalls).toHaveLength(0);
    }
  });

  it("propagates a native signing rejection unchanged instead of posting", async () => {
    const failure = new FscpV2BridgeError(
      "rejected",
      "flora-client-ffi: v2 command 17 was rejected (error code 4)",
      { errorCode: 4 },
    );
    const { commands, api, approval } = setup();
    commands.signHandler = () => Promise.reject(failure);

    const error = await approval.approve(BASE_PARAMS).catch((value: unknown) => value);

    expect(error).toBe(failure);
    expect(api.postCalls).toHaveLength(0);
  });
});
