import { describe, expect, it } from "vitest";

import type {
  FscpV2DeviceBundlesDto,
  FscpV2DeviceBundlesRequest,
  FscpV2MaterialEnsureRequest,
  FscpV2MaterialStateDto,
} from "./bridge";
import { FscpV2BridgeError } from "./v2";
import { FscpV2HostError } from "./v2_host";
import {
  FSCP_V2_ENROLLMENT_BUNDLE_REVISION,
  FSCP_V2_ENROLLMENT_CODES,
  FSCP_V2_ENROLLMENT_OPK_COUNT,
  createFscpV2Enrollment,
  type FscpV2EnrollmentApi,
  type FscpV2EnrollmentOutcome,
  type FscpV2EnrollmentParams,
  type FscpV2EnrollmentPrimaryEpoch,
} from "./v2_enrollment";

const OWNER = "owner-1";
const DEVICE = "device-1";
const EPOCH = "epoch-1";
const SIGNED_PRE_KEY = "signed-pre-key-1";

const OPK_IDS: readonly string[] = Array.from(
  { length: FSCP_V2_ENROLLMENT_OPK_COUNT },
  (_, index) => `opk-${index + 1}`,
);

const BASE_PARAMS: FscpV2EnrollmentParams = {
  deviceUuid: DEVICE,
  oneTimePreKeyIds: OPK_IDS,
  ownerUserUuid: OWNER,
  signedPreKeyId: SIGNED_PRE_KEY,
};

/** The public pending bundle the FFI would assemble for `BASE_PARAMS`; no accountIdentity. */
function pendingBundle(): Record<string, unknown> {
  return {
    bundleRevision: FSCP_V2_ENROLLMENT_BUNDLE_REVISION,
    deviceKeyId: "device-key-1",
    deviceUuid: DEVICE,
    keyEpochId: EPOCH,
    oneTimePreKeys: [{ preKeyId: OPK_IDS[0] }],
    previewKey: null,
    userUuid: OWNER,
    version: 2,
  };
}

/** The approved bundle; enrollment must never upload this one. */
function activeBundle(): Record<string, unknown> {
  return {
    ...pendingBundle(),
    accountIdentity: {
      ed25519PublicKeyBase64Url: "account-ed25519",
      mlDsa65PublicKeyBase64Url: "account-ml-dsa-65",
      signature: { ed25519Base64Url: "signature", mlDsa65Base64Url: "signature" },
    },
  };
}

function materialState(
  request: FscpV2MaterialEnsureRequest,
  overrides: Partial<FscpV2MaterialStateDto> = {},
): FscpV2MaterialStateDto {
  return {
    deviceKeyId: "device-key-1",
    deviceUuid: request.deviceUuid,
    hasMaterial: true,
    keyEpochId: request.keyEpochId,
    ownerUserUuid: request.ownerUserUuid,
    requestId: 1,
    ...overrides,
  };
}

type PutPendingBundleRequest = Parameters<FscpV2EnrollmentApi["putPendingBundle"]>[0];
type PutPendingBundleResult = Awaited<ReturnType<FscpV2EnrollmentApi["putPendingBundle"]>>;

/** Records call order across both ports, so the choreography is asserted as one sequence. */
class FakeEnrollmentCommands {
  readonly order: string[];
  readonly ensureMaterialCalls: FscpV2MaterialEnsureRequest[] = [];
  readonly deviceBundlesCalls: FscpV2DeviceBundlesRequest[] = [];

  ensureMaterialHandler: (
    request: FscpV2MaterialEnsureRequest,
  ) => Promise<FscpV2MaterialStateDto>;
  deviceBundlesHandler: (request: FscpV2DeviceBundlesRequest) => Promise<FscpV2DeviceBundlesDto>;

  constructor(order: string[]) {
    this.order = order;
    this.ensureMaterialHandler = (request) => Promise.resolve(materialState(request));
    this.deviceBundlesHandler = () =>
      Promise.resolve({ activeBundle: activeBundle(), pendingBundle: pendingBundle(), requestId: 1 });
  }

  ensureMaterial(request: FscpV2MaterialEnsureRequest): Promise<FscpV2MaterialStateDto> {
    this.order.push("ensureMaterial");
    this.ensureMaterialCalls.push(request);
    return this.ensureMaterialHandler(request);
  }

  deviceBundles(request: FscpV2DeviceBundlesRequest): Promise<FscpV2DeviceBundlesDto> {
    this.order.push("deviceBundles");
    this.deviceBundlesCalls.push(request);
    return this.deviceBundlesHandler(request);
  }
}

class FakeEnrollmentApi {
  readonly order: string[];
  readonly primaryEpochCalls: string[] = [];
  readonly putCalls: PutPendingBundleRequest[] = [];

  primaryEpoch: FscpV2EnrollmentPrimaryEpoch = { ok: true, primaryKeyEpochId: EPOCH };
  putHandler: (params: PutPendingBundleRequest) => Promise<PutPendingBundleResult> = () =>
    Promise.resolve({ ok: true });

  constructor(order: string[]) {
    this.order = order;
  }

  getPrimaryEpoch(ownerUserUuid: string): Promise<FscpV2EnrollmentPrimaryEpoch> {
    this.order.push("getPrimaryEpoch");
    this.primaryEpochCalls.push(ownerUserUuid);
    return Promise.resolve(this.primaryEpoch);
  }

  putPendingBundle(params: PutPendingBundleRequest): Promise<PutPendingBundleResult> {
    this.order.push("putPendingBundle");
    this.putCalls.push(params);
    return this.putHandler(params);
  }
}

function setup(): {
  order: string[];
  commands: FakeEnrollmentCommands;
  api: FakeEnrollmentApi;
  enrollment: ReturnType<typeof createFscpV2Enrollment>;
} {
  const order: string[] = [];
  const commands = new FakeEnrollmentCommands(order);
  const api = new FakeEnrollmentApi(order);
  return { order, commands, api, enrollment: createFscpV2Enrollment(commands, api) };
}

/** Serve one arbitrary bundle payload through the FFI fake, valid or not. */
function servePending(commands: FakeEnrollmentCommands, pending: unknown): void {
  commands.deviceBundlesHandler = () =>
    Promise.resolve({
      activeBundle: activeBundle(),
      pendingBundle: pending as unknown as Record<string, unknown>,
      requestId: 1,
    });
}

describe("the v2 enrollment choreographer", () => {
  it("reads the epoch, ensures material, reads bundles and uploads exactly the pending bundle", async () => {
    const { order, commands, api, enrollment } = setup();

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "pending" });
    expect(order).toEqual([
      "getPrimaryEpoch",
      "ensureMaterial",
      "deviceBundles",
      "putPendingBundle",
    ]);
    expect(api.primaryEpochCalls).toEqual([OWNER]);
    expect(commands.ensureMaterialCalls).toEqual([
      {
        deviceUuid: DEVICE,
        keyEpochId: EPOCH,
        oneTimePreKeyIds: [...OPK_IDS],
        ownerUserUuid: OWNER,
        signedPreKeyId: SIGNED_PRE_KEY,
      },
    ]);
    expect(commands.deviceBundlesCalls).toEqual([{ ownerUserUuid: OWNER }]);
    expect(api.putCalls).toHaveLength(1);

    const put = api.putCalls[0];
    expect(put).toEqual({ bundle: pendingBundle(), deviceUuid: DEVICE, keyEpochId: EPOCH });
    expect(put.bundle).not.toHaveProperty("accountIdentity");
    expect(put.bundle).not.toEqual(activeBundle());
  });

  it("reports needs-bootstrap and stops before any FFI or upload call", async () => {
    const { order, commands, api, enrollment } = setup();
    api.primaryEpoch = { ok: true, primaryKeyEpochId: null };

    const outcome: FscpV2EnrollmentOutcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "needs-bootstrap" });
    expect(order).toEqual(["getPrimaryEpoch"]);
    expect(commands.ensureMaterialCalls).toHaveLength(0);
    expect(commands.deviceBundlesCalls).toHaveLength(0);
    expect(api.putCalls).toHaveLength(0);
  });

  it("surfaces a primary-epoch refusal with its status and code, before any FFI or upload call", async () => {
    const { order, commands, api, enrollment } = setup();
    const code = "messaging.e2e.epochs.not_allowed_in_current_account_state";
    api.primaryEpoch = { ok: false, status: 403, code };

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "rejected", stage: "primary-epoch", status: 403, code });
    expect(order).toEqual(["getPrimaryEpoch"]);
    expect(commands.ensureMaterialCalls).toHaveLength(0);
    expect(commands.deviceBundlesCalls).toHaveLength(0);
    expect(api.putCalls).toHaveLength(0);
  });

  it("requires a rekey when the local material belongs to another epoch", async () => {
    const { commands, api, enrollment } = setup();
    commands.ensureMaterialHandler = (request) =>
      Promise.resolve(materialState(request, { keyEpochId: "epoch-old" }));

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "rekey-required", serverEpoch: EPOCH, localEpoch: "epoch-old" });
    expect(commands.deviceBundlesCalls).toHaveLength(0);
    expect(api.putCalls).toHaveLength(0);
  });

  it("requires a rekey when the local material belongs to another device", async () => {
    const { commands, api, enrollment } = setup();
    commands.ensureMaterialHandler = (request) =>
      Promise.resolve(materialState(request, { deviceUuid: "device-2" }));

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "rekey-required", serverEpoch: EPOCH, localEpoch: EPOCH });
    expect(commands.deviceBundlesCalls).toHaveLength(0);
    expect(api.putCalls).toHaveLength(0);
  });

  it("requires a rekey when ensureMaterial reports no live material", async () => {
    const { commands, api, enrollment } = setup();
    commands.ensureMaterialHandler = (request) =>
      Promise.resolve(materialState(request, { hasMaterial: false }));

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "rekey-required", serverEpoch: EPOCH, localEpoch: EPOCH });
    expect(commands.deviceBundlesCalls).toHaveLength(0);
    expect(api.putCalls).toHaveLength(0);
  });

  it("refuses to upload a pending bundle that fails identity, revision or shape checks", async () => {
    const invalid: readonly Readonly<{ name: string; pending: unknown; reason: string }>[] = [
      {
        name: "an accountIdentity-bearing bundle",
        pending: activeBundle(),
        reason: "accountIdentity",
      },
      {
        name: "revision 2",
        pending: { ...pendingBundle(), bundleRevision: 2 },
        reason: "revision",
      },
      { name: "another epoch", pending: { ...pendingBundle(), keyEpochId: "epoch-2" }, reason: "epoch" },
      { name: "another device", pending: { ...pendingBundle(), deviceUuid: "device-2" }, reason: "device" },
      { name: "another owner", pending: { ...pendingBundle(), userUuid: "owner-2" }, reason: "owner" },
      { name: "a blank deviceKeyId", pending: { ...pendingBundle(), deviceKeyId: " " }, reason: "shape" },
      { name: "an array", pending: [], reason: "shape" },
      { name: "null", pending: null, reason: "shape" },
    ];

    for (const testCase of invalid) {
      const { commands, api, enrollment } = setup();
      servePending(commands, testCase.pending);

      const outcome = await enrollment.enroll(BASE_PARAMS);

      expect(outcome).toEqual({ kind: "invalid-bundle", reason: testCase.reason });
      expect(api.putCalls).toHaveLength(0);
    }
  });

  it("maps a bundle revision conflict to conflict and keeps the server code", async () => {
    const { api, enrollment } = setup();
    api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict,
        ok: false,
        status: 409,
      });

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "conflict",
      code: FSCP_V2_ENROLLMENT_CODES.bundleRevisionConflict,
    });
    expect(api.putCalls).toHaveLength(1);
  });

  it("maps an account-state refusal to account-state and keeps the server code", async () => {
    const { api, enrollment } = setup();
    api.putHandler = () =>
      Promise.resolve({
        code: FSCP_V2_ENROLLMENT_CODES.notAllowedInAccountState,
        ok: false,
        status: 403,
      });

    const outcome = await enrollment.enroll(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "account-state",
      code: FSCP_V2_ENROLLMENT_CODES.notAllowedInAccountState,
    });
    expect(api.putCalls).toHaveLength(1);
  });

  it("maps every other upload refusal to rejected at the upload stage", async () => {
    const refusals: readonly Readonly<{ status: number; code: string | null }>[] = [
      { code: "messaging.e2e.devices.pending_limit_exceeded", status: 409 },
      { code: null, status: 500 },
    ];

    for (const refusal of refusals) {
      const { api, enrollment } = setup();
      api.putHandler = () => Promise.resolve({ ok: false, status: refusal.status, code: refusal.code });

      const outcome = await enrollment.enroll(BASE_PARAMS);

      expect(outcome).toEqual({
        kind: "rejected",
        stage: "upload",
        status: refusal.status,
        code: refusal.code,
      });
      expect(api.putCalls).toHaveLength(1);
    }
  });

  it("rejects blank ids and a wrong or repeated OPK list before any port call", async () => {
    const invalid: FscpV2EnrollmentParams[] = [
      { ...BASE_PARAMS, ownerUserUuid: "   " },
      { ...BASE_PARAMS, deviceUuid: "" },
      { ...BASE_PARAMS, signedPreKeyId: " " },
      { ...BASE_PARAMS, ownerUserUuid: undefined as unknown as string },
      { ...BASE_PARAMS, oneTimePreKeyIds: OPK_IDS.slice(0, FSCP_V2_ENROLLMENT_OPK_COUNT - 1) },
      { ...BASE_PARAMS, oneTimePreKeyIds: [...OPK_IDS, "opk-17"] },
      {
        ...BASE_PARAMS,
        oneTimePreKeyIds: OPK_IDS.map((id, index) => (index === 3 ? " " : id)),
      },
      {
        ...BASE_PARAMS,
        oneTimePreKeyIds: OPK_IDS.map((id, index) => (index === 3 ? OPK_IDS[0] : id)),
      },
      { ...BASE_PARAMS, oneTimePreKeyIds: null as unknown as string[] },
    ];

    for (const params of invalid) {
      const { order, commands, api, enrollment } = setup();

      const error = await enrollment.enroll(params).catch((value: unknown) => value);

      expect(error).toBeInstanceOf(FscpV2HostError);
      expect(error).toMatchObject({ code: "malformed", name: "FscpV2HostError" });
      expect(order).toHaveLength(0);
      expect(commands.ensureMaterialCalls).toHaveLength(0);
      expect(commands.deviceBundlesCalls).toHaveLength(0);
      expect(api.putCalls).toHaveLength(0);
    }
  });

  it("propagates an FFI rejection unchanged instead of turning it into an outcome", async () => {
    const ensureFailure = new FscpV2BridgeError(
      "rejected",
      "flora-client-ffi: v2 command 7 was rejected (error code 4)",
      { errorCode: 4 },
    );
    const duringEnsure = setup();
    duringEnsure.commands.ensureMaterialHandler = () => Promise.reject(ensureFailure);

    const ensureError = await duringEnsure.enrollment
      .enroll(BASE_PARAMS)
      .catch((value: unknown) => value);

    expect(ensureError).toBe(ensureFailure);

    const bundleFailure = new FscpV2BridgeError("timeout", "flora-client-ffi: v2 command 8 timed out");
    const duringBundles = setup();
    duringBundles.commands.deviceBundlesHandler = () => Promise.reject(bundleFailure);

    const bundleError = await duringBundles.enrollment
      .enroll(BASE_PARAMS)
      .catch((value: unknown) => value);

    expect(bundleError).toBe(bundleFailure);
    expect(duringBundles.api.putCalls).toHaveLength(0);
  });
});
