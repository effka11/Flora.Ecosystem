import assert from "node:assert/strict";
import test from "node:test";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2ApplyD2dRequest,
  type FscpV2Facade,
  type FscpV2MaterialState,
} from "@flora/client-core/fscp/v2";
import type {
  V2DeviceApprovalReadV2,
  V2DeviceBundleReadV2,
  V2RecoveryEnvelopeReadV2,
} from "../messaging_d2d_v2_api.js";
import type { UserDevicesV2 } from "../messaging_e2e_v2_api.js";
import type { PutV2DeviceBundleResult } from "../messaging_epochs_v2_api.js";
import type { V2AutoApproveConsentResult } from "./v2_auto_approve_consent.js";
import {
  provisionV2DeviceOnce,
  V2_WEB_BUNDLE_CODES,
  type V2ProvisioningCoreDeps,
} from "./v2_device_provisioning_core.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const SOURCE = "44444444-4444-4444-8444-444444444444";
const RECOVERY_ID = "55555555-5555-4555-8555-555555555555";
const TOKEN = "step-up-token-canary";
const EXPIRES_AT = "2026-01-02T03:14:05.000Z";

type LocalOverrides = {
  local?: Record<string, unknown> | null;
  primaryEpochId?: string | null;
  ownBundle?: V2DeviceBundleReadV2;
  sourceBundle?: V2DeviceBundleReadV2;
  envelope?: V2RecoveryEnvelopeReadV2;
  approval?: V2DeviceApprovalReadV2;
  putResults?: PutV2DeviceBundleResult[];
  consentResult?: V2AutoApproveConsentResult;
  stepUpToken?: string | null;
  ensureMaterialOverride?: (spec: unknown) => FscpV2MaterialState;
  applyError?: unknown;
  devicesAfterConflict?: UserDevicesV2;
  requireApproval?: boolean;
  password?: string | null;
  restoreError?: unknown;
};

function setup(overrides: LocalOverrides = {}) {
  const calls: string[] = [];
  const specCalls: unknown[] = [];
  const envelopeRequests: FscpV2ApplyD2dRequest[] = [];
  const consentRequests: Array<{ keyEpochId: string; deviceUuid: string; stepUpToken: string }> = [];
  const clearedTokens: string[] = [];
  const putCalls: Array<{ keyEpochId: string; deviceUuid: string; bundle: Record<string, unknown> }> = [];
  const restoreRequests: Array<{ password: string; primaryKeyEpochId: string }> = [];
  const putQueue = [...(overrides.putResults ?? [{ ok: true }])];
  let getDevicesCount = 0;

  const local =
    overrides.local === undefined
      ? { keyEpochId: EPOCH, deviceUuid: DEVICE, deviceKeyId: "local-key" }
      : overrides.local;

  const facade = {
    deviceBundle: () => {
      calls.push("deviceBundle");
      if (local === null) {
        throw new FscpV2FacadeError("no material", FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial);
      }
      return local;
    },
    ensureMaterial: (spec: unknown) => {
      calls.push("ensureMaterial");
      specCalls.push(spec);
      if (overrides.ensureMaterialOverride) return overrides.ensureMaterialOverride(spec);
      return {
        ownerUserUuid: OWNER,
        deviceUuid: DEVICE,
        keyEpochId: EPOCH,
        deviceKeyId: "generated-key",
        hasMaterial: true,
      };
    },
    persist: async () => {
      calls.push("persist");
      return 1;
    },
    pendingDeviceBundle: () => {
      calls.push("pendingDeviceBundle");
      return { version: 2, bundleRevision: 1, deviceUuid: DEVICE, keyEpochId: EPOCH };
    },
    activeDeviceBundle: () => {
      calls.push("activeDeviceBundle");
      return { version: 2, bundleRevision: 1, deviceUuid: DEVICE, keyEpochId: EPOCH, active: true };
    },
    applyD2dEnvelope: async (request: FscpV2ApplyD2dRequest) => {
      calls.push("applyD2dEnvelope");
      envelopeRequests.push(request);
      if (overrides.applyError !== undefined) throw overrides.applyError;
      return { recoveryRequestId: request.recoveryRequestId, epochsApplied: 1 };
    },
    restoreKeyBackup: async (request: { password: string; primaryKeyEpochId: string }) => {
      calls.push("restoreKeyBackup");
      restoreRequests.push(request);
      if (overrides.restoreError !== undefined) throw overrides.restoreError;
      return { primaryKeyEpochId: request.primaryKeyEpochId, epochsApplied: 1 };
    },
  } as unknown as FscpV2Facade;

  const deps: V2ProvisioningCoreDeps = {
    ownerUserUuid: OWNER,
    deviceUuid: () => {
      calls.push("deviceUuid");
      return DEVICE;
    },
    getFacade: async (owner) => {
      calls.push(`getFacade:${owner}`);
      return facade;
    },
    getDevices: async (owner) => {
      calls.push(`getDevices:${owner}`);
      getDevicesCount += 1;
      if (overrides.devicesAfterConflict && getDevicesCount > 1) {
        return overrides.devicesAfterConflict;
      }
      return { primaryKeyEpochId: overrides.primaryEpochId === undefined ? EPOCH : overrides.primaryEpochId, devices: [] };
    },
    getDeviceBundle: async (params) => {
      calls.push(`getDeviceBundle:${params.deviceUuid}`);
      if (params.deviceUuid === SOURCE) {
        return (
          overrides.sourceBundle ?? {
            found: true,
            status: "active",
            bundle: { deviceUuid: SOURCE, active: true },
          }
        );
      }
      return overrides.ownBundle ?? { found: false };
    },
    putDeviceBundle: async (params) => {
      calls.push(`putDeviceBundle:${params.deviceUuid}`);
      putCalls.push(params);
      return putQueue.shift() ?? { ok: true };
    },
    getApproval: async (deviceUuid) => {
      calls.push(`getApproval:${deviceUuid}`);
      return overrides.approval ?? { found: true, record: {} as never };
    },
    getRecoveryEnvelope: async (params) => {
      calls.push(`getRecoveryEnvelope:${params.deviceUuid}`);
      return (
        overrides.envelope ?? {
          found: true,
          envelope: { version: 2 },
          sourceDeviceUuid: SOURCE,
          recoveryRequestId: RECOVERY_ID,
          createdAt: "2026-01-02T03:00:00.000Z",
          expiresAt: EXPIRES_AT,
          expiresAtUnixSeconds: Math.floor(Date.parse(EXPIRES_AT) / 1000),
        }
      );
    },
    postConsent: async (params) => {
      calls.push("postConsent");
      consentRequests.push(params);
      return overrides.consentResult ?? { ok: true };
    },
    peekStepUpToken: () => {
      calls.push("peekStepUpToken");
      return overrides.stepUpToken === undefined ? TOKEN : overrides.stepUpToken;
    },
    clearStepUpToken: (owner) => {
      calls.push(`clearStepUpToken:${owner}`);
      clearedTokens.push(owner);
    },
    newUuid: () => "66666666-6666-4666-8666-666666666666",
    nowUnixSeconds: () => 1_700_000_000,
    ...(overrides.requireApproval !== undefined
      ? {
          getRequireNewDeviceApproval: async (owner: string) => {
            calls.push(`getRequireNewDeviceApproval:${owner}`);
            return overrides.requireApproval as boolean;
          },
        }
      : {}),
    ...(overrides.password !== undefined
      ? {
          getAccountPassword: (owner: string) => {
            calls.push(`getAccountPassword:${owner}`);
            return overrides.password ?? null;
          },
        }
      : {}),
    ...(overrides.requireApproval === false || overrides.password !== undefined
      ? {
          setTransport: () => {
            calls.push("setTransport");
          },
        }
      : {}),
  };
  return {
    deps,
    calls,
    specCalls,
    envelopeRequests,
    consentRequests,
    clearedTokens,
    putCalls,
    restoreRequests,
  };
}

test("a blank owner or device fails params before any dependency call", async () => {
  const owner = setup();
  assert.deepEqual(
    await provisionV2DeviceOnce({ ...owner.deps, ownerUserUuid: "   " }),
    { kind: "failed", stage: "params", code: null },
  );
  const device = setup();
  assert.deepEqual(
    await provisionV2DeviceOnce({ ...device.deps, deviceUuid: () => "  " }),
    { kind: "failed", stage: "params", code: null },
  );
  assert.deepEqual(owner.calls, []);
  assert.deepEqual(device.calls, []);
});

test("an account without a primary epoch reports needs-bootstrap", async () => {
  const { deps, calls } = setup({ primaryEpochId: null, local: null });

  assert.deepEqual(await provisionV2DeviceOnce(deps), { kind: "needs-bootstrap" });
  assert.deepEqual(calls, [
    "deviceUuid",
    "getFacade:11111111-1111-4111-8111-111111111111",
    "deviceBundle",
    "getDevices:11111111-1111-4111-8111-111111111111",
  ]);
});

test("an already active device with local material is active without writes", async () => {
  const { deps, calls } = setup({
    ownBundle: { found: true, status: "active", bundle: {} },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), { kind: "active" });
  assert.deepEqual(calls, [
    "deviceUuid",
    "getFacade:11111111-1111-4111-8111-111111111111",
    "deviceBundle",
    "getDevices:11111111-1111-4111-8111-111111111111",
    `getDeviceBundle:${DEVICE}`,
  ]);
});

test("a server-active device without local material fails closed", async () => {
  const { deps, calls } = setup({
    local: null,
    ownBundle: { found: true, status: "active", bundle: {} },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "failed",
    stage: "material",
    code: "active-local-missing",
  });
  assert.equal(calls.includes("ensureMaterial"), false);
});

test("foreign local material epoch or device fails rekey-required before writes", async () => {
  for (const local of [
    { keyEpochId: "foreign-epoch", deviceUuid: DEVICE },
    { keyEpochId: EPOCH, deviceUuid: "foreign-device" },
    { keyEpochId: EPOCH },
  ]) {
    const { deps, calls } = setup({ local });
    const result = await provisionV2DeviceOnce(deps);
    assert.equal(result.kind, "failed");
    if (result.kind === "failed") {
      assert.equal(result.stage, "material");
      assert.ok(result.code === "rekey-required" || result.code === "malformed");
    }
    assert.equal(calls.some((call) => call.startsWith("getDeviceBundle")), false);
  }
});

test("a new device enrolls pending, registers consent and waits for the recovery envelope", async () => {
  const { deps, calls, specCalls, consentRequests, putCalls } = setup({
    local: null,
    envelope: { found: false },
  });

  const result = await provisionV2DeviceOnce(deps);

  assert.deepEqual(result, {
    kind: "pending",
    keyEpochId: EPOCH,
    consent: "registered",
  });
  assert.equal(specCalls.length, 1);
  const spec = specCalls[0] as Record<string, unknown>;
  assert.equal(spec.ownerUserUuid, OWNER);
  assert.equal(spec.deviceUuid, DEVICE);
  assert.equal(spec.keyEpochId, EPOCH);
  assert.equal((spec.oneTimePreKeyIds as string[]).length, 16);
  assert.equal(putCalls.length, 1);
  assert.equal(putCalls[0]?.keyEpochId, EPOCH);
  assert.equal(putCalls[0]?.deviceUuid, DEVICE);
  assert.deepEqual(consentRequests, [
    { keyEpochId: EPOCH, deviceUuid: DEVICE, stepUpToken: TOKEN },
  ]);
  assert.deepEqual(calls, [
    "deviceUuid",
    `getFacade:${OWNER}`,
    "deviceBundle",
    `getDevices:${OWNER}`,
    `getDeviceBundle:${DEVICE}`,
    "ensureMaterial",
    "persist",
    "pendingDeviceBundle",
    `putDeviceBundle:${DEVICE}`,
    "peekStepUpToken",
    "postConsent",
    `getRecoveryEnvelope:${DEVICE}`,
  ]);
});

test("enrollment without a step-up token still publishes pending and reports needs-step-up", async () => {
  const { deps, calls, consentRequests } = setup({
    local: null,
    envelope: { found: false },
    stepUpToken: null,
  });

  const result = await provisionV2DeviceOnce(deps);

  assert.deepEqual(result, { kind: "pending", keyEpochId: EPOCH, consent: "needs-step-up" });
  assert.equal(consentRequests.length, 0);
  assert.equal(calls.includes("postConsent"), false);
});

test("a 403 consent clears the stored step-up token and reports needs-step-up", async () => {
  const { deps, calls, clearedTokens } = setup({
    local: null,
    envelope: { found: false },
    consentResult: { ok: false, status: 403, code: "messaging.e2e.epochs.step_up_required" },
  });

  const result = await provisionV2DeviceOnce(deps);

  assert.deepEqual(result, { kind: "pending", keyEpochId: EPOCH, consent: "needs-step-up" });
  assert.deepEqual(clearedTokens, [OWNER]);
  assert.equal(calls.includes(`clearStepUpToken:${OWNER}`), true);
});

test("a server-pending row without matching local material fails before generating new keys", async () => {
  const { deps, calls, specCalls, putCalls } = setup({
    local: null,
    ownBundle: { found: true, status: "pending", bundle: {} },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "failed",
    stage: "material",
    code: "pending-material-mismatch",
  });
  assert.equal(specCalls.length, 0);
  assert.equal(putCalls.length, 0);
  assert.equal(calls.includes("ensureMaterial"), false);
});

test("a revoked device fails before any upload", async () => {
  const { deps, putCalls } = setup({
    ownBundle: { found: true, status: "revoked", bundle: {} },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "failed",
    stage: "material",
    code: "revoked",
  });
  assert.equal(putCalls.length, 0);
});

test("an existing local pending device applies the envelope and uploads the active bundle", async () => {
  const { deps, calls, envelopeRequests, putCalls } = setup({
    ownBundle: { found: true, status: "pending", bundle: {} },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), { kind: "active" });
  assert.equal(envelopeRequests.length, 1);
  const request = envelopeRequests[0];
  assert.equal(request?.recoveryRequestId, RECOVERY_ID);
  assert.equal(request?.sourceDeviceUuid, SOURCE);
  assert.equal(request?.expiresAtUnixSeconds, Math.floor(Date.parse(EXPIRES_AT) / 1000));
  assert.equal(request?.nowUnixSeconds, 1_700_000_000);
  assert.deepEqual(request?.sourceBundle, { deviceUuid: SOURCE, active: true });
  assert.equal(putCalls.length, 1);
  assert.deepEqual(putCalls[0]?.bundle, {
    version: 2,
    bundleRevision: 1,
    deviceUuid: DEVICE,
    keyEpochId: EPOCH,
    active: true,
  });
  assert.equal(calls.includes("ensureMaterial"), false);
});

test("a non-active or missing source bundle fails before applying the envelope", async () => {
  for (const [sourceBundle, code] of [
    [{ found: false }, "source_not_found"],
    [{ found: true, status: "pending", bundle: {} }, "source_not_active"],
  ] as const) {
    const { deps, calls } = setup({
      ownBundle: { found: true, status: "pending", bundle: {} },
      sourceBundle,
    });
    const result = await provisionV2DeviceOnce(deps);
    assert.deepEqual(result, { kind: "failed", stage: "source", code });
    assert.equal(calls.includes("applyD2dEnvelope"), false);
  }
});

test("an apply failure maps the facade code and stops before activation", async () => {
  const { deps, calls } = setup({
    ownBundle: { found: true, status: "pending", bundle: {} },
    applyError: new FscpV2FacadeError("expired", FSCP_V2_FACADE_ERROR_CODES.d2d),
  });

  const result = await provisionV2DeviceOnce(deps);
  assert.equal(result.kind, "failed");
  if (result.kind === "failed") {
    assert.equal(result.stage, "apply");
    assert.equal(result.code, "d2d");
  }
  assert.equal(calls.includes("activeDeviceBundle"), false);
});

test("a missing approval record fails activation before uploading the active bundle", async () => {
  const { deps, putCalls } = setup({
    ownBundle: { found: true, status: "pending", bundle: {} },
    approval: { found: false },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "failed",
    stage: "activate",
    code: "approval_not_found",
  });
  assert.equal(putCalls.length, 0);
});

test("a revision conflict on activation confirms the device became active", async () => {
  const { deps, putCalls } = setup({
    ownBundle: { found: true, status: "pending", bundle: {} },
    putResults: [
      { ok: false, status: 409, code: V2_WEB_BUNDLE_CODES.bundleRevisionConflict },
    ],
    devicesAfterConflict: {
      primaryKeyEpochId: EPOCH,
      devices: [{ deviceUuid: DEVICE, deviceKeyId: "key" }],
    },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), { kind: "active" });
  assert.equal(putCalls.length, 1);
});

test("a pending bundle PUT refusal maps to the enroll stage", async () => {
  const { deps } = setup({
    local: null,
    putResults: [
      {
        ok: false,
        status: 409,
        code: V2_WEB_BUNDLE_CODES.notAllowedInAccountState,
      },
    ],
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "failed",
    stage: "enroll",
    code: V2_WEB_BUNDLE_CODES.notAllowedInAccountState,
    status: 409,
  });
});

test("API failures map to their stage and never throw", async () => {
  const { deps } = setup({ local: null });
  const failing: V2ProvisioningCoreDeps = {
    ...deps,
    getDevices: async () => {
      throw new Error("offline");
    },
  };
  assert.deepEqual(await provisionV2DeviceOnce(failing), {
    kind: "failed",
    stage: "epoch",
    code: null,
  });
});

test("setting off restores the password backup and activates without another device", async () => {
  const { deps, calls, restoreRequests, putCalls, envelopeRequests, consentRequests } = setup({
    local: null,
    requireApproval: false,
    password: "  account password with spaces  ",
    envelope: { found: false },
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), { kind: "active" });
  assert.deepEqual(restoreRequests, [
    { password: "  account password with spaces  ", primaryKeyEpochId: EPOCH },
  ]);
  assert.equal(putCalls.length, 2);
  assert.equal(putCalls[0]?.bundle.bundleRevision, 1);
  assert.equal(putCalls[1]?.bundle.active, true);
  assert.deepEqual(envelopeRequests, []);
  assert.deepEqual(consentRequests, []);
  assert.deepEqual(calls, [
    "deviceUuid",
    `getFacade:${OWNER}`,
    "deviceBundle",
    `getDevices:${OWNER}`,
    `getDeviceBundle:${DEVICE}`,
    "ensureMaterial",
    "persist",
    "pendingDeviceBundle",
    `putDeviceBundle:${DEVICE}`,
    `getRequireNewDeviceApproval:${OWNER}`,
    `getAccountPassword:${OWNER}`,
    "setTransport",
    "restoreKeyBackup",
    "persist",
    "activeDeviceBundle",
    `putDeviceBundle:${DEVICE}`,
  ]);
});

test("setting off without a password asks for it after enrolling the pending device", async () => {
  const { deps, restoreRequests, putCalls, envelopeRequests } = setup({
    local: null,
    requireApproval: false,
    password: null,
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "password-required",
    purpose: "restore",
  });
  assert.deepEqual(restoreRequests, []);
  assert.equal(putCalls.length, 1);
  assert.deepEqual(envelopeRequests, []);
});

test("a backup restore refusal maps to the backup stage", async () => {
  const { deps, restoreRequests } = setup({
    local: null,
    requireApproval: false,
    password: "account-password",
    restoreError: new FscpV2FacadeError(
      "missing",
      FSCP_V2_FACADE_ERROR_CODES.backup,
    ),
  });

  assert.deepEqual(await provisionV2DeviceOnce(deps), {
    kind: "failed",
    stage: "backup",
    code: "backup",
  });
  assert.equal(restoreRequests.length, 1);
});

test("a failed policy read keeps the approval flow instead of auto-activating", async () => {
  const { deps } = setup({ local: null, envelope: { found: false } });
  const failingPolicy: V2ProvisioningCoreDeps = {
    ...deps,
    getRequireNewDeviceApproval: async () => {
      throw new Error("offline");
    },
  };
  assert.deepEqual(await provisionV2DeviceOnce(failingPolicy), {
    kind: "pending",
    keyEpochId: EPOCH,
    consent: "registered",
  });
});
