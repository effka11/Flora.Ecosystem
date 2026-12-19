import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@/lib/authorized_fetch";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2ApproveDeviceRequest,
  type FscpV2ApproveDeviceRequestDto,
  type FscpV2D2dSendRequest,
  type FscpV2D2dTargetPrepared,
  type FscpV2D2dTargetRequest,
  type FscpV2Facade,
} from "@flora/client-core/fscp/v2";
import type { E2eV2Fetch } from "../messaging_e2e_v2_api.js";
import {
  listPendingV2DevicesForOwner,
  recoverPendingV2Device,
  V2_RECOVER_FAILURE_CODES,
  type V2RecoverFingerprint,
  type V2RecoverPendingDeps,
  type V2RecoverPendingResult,
} from "./v2_device_recovery_source.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const OWN_DEVICE = "33333333-3333-4333-8333-333333333333";
const OWN_KEY = "44444444-4444-4444-8444-444444444444";
const TARGET = "55555555-5555-4555-8555-555555555555";
const TARGET_KEY = "66666666-6666-4666-8666-666666666666";
const RECOVERY_ID = "77777777-7777-4777-8777-777777777777";
const SERVER_RECOVERY_ID = "88888888-8888-4888-8888-888888888888";
const TOKEN = "trusted-device-approval-token-canary";
const TOKEN_EXPIRES_AT = "2026-01-02T03:14:05.000Z";
const EXPIRES_AT = "2026-01-02T03:30:00.000Z";
const FINGERPRINT = "abcdef0123456789abcdef";
const ED25519_PUB = "ed25519-pub";
const MLDSA_PUB = "mldsa65-pub";

const USER_DEVICES_PATH = `/api/messaging/e2e/users/${OWNER}/devices`;
const PENDING_DEVICES_PATH = `/api/messaging/e2e/epochs/${EPOCH}/pending-devices`;
const TARGET_BUNDLE_PATH = `/api/messaging/e2e/epochs/${EPOCH}/devices/${TARGET}`;
const OWN_BUNDLE_PATH = `/api/messaging/e2e/epochs/${EPOCH}/devices/${OWN_DEVICE}`;
const APPROVAL_PATH = `/api/messaging/devices/${TARGET}/approve`;
const APPROVE_POST_PATH = `/api/messaging/e2e/epochs/${EPOCH}/devices/${TARGET}/approve`;
const RECOVER_POST_PATH = `/api/messaging/e2e/epochs/${EPOCH}/devices/${TARGET}/recover-key`;

const PENDING_TARGET_BUNDLE: Record<string, unknown> = {
  version: 2,
  bundleRevision: 1,
  deviceKeyId: TARGET_KEY,
  deviceUuid: TARGET,
  signingEd25519PublicKeyBase64Url: ED25519_PUB,
  signingMlDsa65PublicKeyBase64Url: MLDSA_PUB,
};

const ACTIVE_TARGET_BUNDLE: Record<string, unknown> = {
  ...PENDING_TARGET_BUNDLE,
  bundleRevision: 2,
  accountIdentity: { pending: false },
};

const OWN_BUNDLE: Record<string, unknown> = {
  version: 2,
  bundleRevision: 3,
  deviceKeyId: OWN_KEY,
  deviceUuid: OWN_DEVICE,
};

const APPROVE_DTO: FscpV2ApproveDeviceRequestDto = {
  approvingDeviceUuid: OWN_DEVICE,
  newDeviceKeyId: TARGET_KEY,
  newDeviceSigningEd25519PublicKeyBase64Url: ED25519_PUB,
  newDeviceSigningMlDsa65PublicKeyBase64Url: MLDSA_PUB,
  approvalSignatureBase64Url: "approval-ed",
  approvalMlDsa65SignatureBase64Url: "approval-ml",
};

const APPROVAL_RECORD = {
  approvingDeviceUuid: OWN_DEVICE,
  newDeviceKeyId: TARGET_KEY,
  newDeviceSigningEd25519PublicKeyBase64Url: ED25519_PUB,
  newDeviceSigningMlDsa65PublicKeyBase64Url: MLDSA_PUB,
  approvalSignatureBase64Url: "approval-ed",
  approvalMlDsa65SignatureBase64Url: "approval-ml",
  approvedAt: "2026-01-02T03:00:00.000Z",
} as const;

const ENVELOPE: Record<string, unknown> = {
  version: 2,
  targetDeviceKeyId: TARGET_KEY,
  ciphertext: "opaque-envelope",
};

function jsonResponse(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

function expectFailed(
  result: V2RecoverPendingResult,
): Extract<V2RecoverPendingResult, { kind: "failed" }> {
  assert.equal(result.kind, "failed");
  if (result.kind !== "failed") throw new Error("expected a failed result");
  return result;
}

// ── fake facade ──────────────────────────────────────────────────────────────

type FacadeLog = {
  order: string[];
  deviceBundleCalls: number;
  approveRequests: FscpV2ApproveDeviceRequest[];
  prepareRequests: FscpV2D2dTargetRequest[];
  sendRequests: FscpV2D2dSendRequest[];
};

function freshLog(): FacadeLog {
  return {
    order: [],
    deviceBundleCalls: 0,
    approveRequests: [],
    prepareRequests: [],
    sendRequests: [],
  };
}

type FakeFacadeOptions = Readonly<{
  deviceBundle?: () => Record<string, unknown>;
  pendingDeviceBundle?: () => Record<string, unknown>;
  activeDeviceBundle?: () => Record<string, unknown>;
  applyD2dEnvelope?: () => Promise<{ recoveryRequestId: string; epochsApplied: number }>;
  approveDevice?: (request: FscpV2ApproveDeviceRequest) => FscpV2ApproveDeviceRequestDto;
  prepareD2dTarget?: (request: FscpV2D2dTargetRequest) => Promise<FscpV2D2dTargetPrepared>;
  sendD2dRecovery?: (request: FscpV2D2dSendRequest) => Promise<Record<string, unknown>>;
}>;

function unexpected(name: string): never {
  throw new Error(`test facade: unexpected ${name}`);
}

function makeFakeFacade(log: FacadeLog, options: FakeFacadeOptions = {}): FscpV2Facade {
  return {
    isDurable: () => true,
    persist: async () => unexpected("persist"),
    ensureMaterial: () => unexpected("ensureMaterial"),
    deviceBundle: () => {
      log.order.push("deviceBundle");
      log.deviceBundleCalls += 1;
      return options.deviceBundle ? options.deviceBundle() : { deviceKeyId: OWN_KEY };
    },
    pendingDeviceBundle: () =>
      options.pendingDeviceBundle ? options.pendingDeviceBundle() : unexpected("pendingDeviceBundle"),
    activeDeviceBundle: () =>
      options.activeDeviceBundle ? options.activeDeviceBundle() : unexpected("activeDeviceBundle"),
    applyD2dEnvelope: async () =>
      options.applyD2dEnvelope ? await options.applyD2dEnvelope() : unexpected("applyD2dEnvelope"),
    establishOutbound: async () => unexpected("establishOutbound"),
    establishInbound: async () => unexpected("establishInbound"),
    sendDm: async () => unexpected("sendDm"),
    receiveDm: async () => unexpected("receiveDm"),
    receiveDmChecked: async () => unexpected("receiveDmChecked"),
    receiveDmPreview: async () => unexpected("receiveDmPreview"),
    retryPendingSend: async () => unexpected("retryPendingSend"),
    approveDevice: (request) => {
      log.order.push("approve");
      log.approveRequests.push(request);
      return options.approveDevice ? options.approveDevice(request) : APPROVE_DTO;
    },
    signDeviceProof: () => unexpected("signDeviceProof"),
    prepareD2dTarget: async (request) => {
      log.order.push("prepare");
      log.prepareRequests.push(request);
      if (options.prepareD2dTarget) return await options.prepareD2dTarget(request);
      return { deviceUuid: TARGET, deviceKeyId: TARGET_KEY, fingerprintHex: FINGERPRINT };
    },
    sendD2dRecovery: async (request) => {
      log.order.push("send");
      log.sendRequests.push(request);
      if (options.sendD2dRecovery) return await options.sendD2dRecovery(request);
      return ENVELOPE;
    },
    setTransport: () => unexpected("setTransport"),
    bootstrapEpoch: async () => unexpected("bootstrapEpoch"),
    discardPendingBootstrap: async () => unexpected("discardPendingBootstrap"),
    restoreKeyBackup: async () => unexpected("restoreKeyBackup"),
    rotateKeyBackupPassphrase: async () => unexpected("rotateKeyBackupPassphrase"),
    ownPlaintext: async () => unexpected("ownPlaintext"),
    ownPlaintextForWire: async () => unexpected("ownPlaintextForWire"),
    free: () => undefined,
  };
}

// ── stub fetch ───────────────────────────────────────────────────────────────

type RecordedCall = Readonly<{
  path: string;
  method: string;
  headers: Record<string, string>;
  body: unknown;
}>;

type FetchOptions = Readonly<{
  respond?: (call: RecordedCall) => Response | Promise<Response> | null | undefined;
  sourceDevices?: unknown;
  pendingDevices?: unknown;
  targetMissing?: boolean;
  targetStatus?: "pending" | "active" | "revoked";
  targetBundle?: Record<string, unknown>;
  approval?: "appears-after-approve" | "existing" | "still-absent";
  approveResponseBody?: unknown;
  approveResponseStatus?: number;
  ownBundleMissing?: boolean;
  ownBundleStatus?: "pending" | "active" | "revoked";
  recoverResponseBody?: unknown;
  recoverResponseStatus?: number;
}>;

function readHeaders(init: RequestInit | undefined): Record<string, string> {
  const headers = init?.headers;
  if (!headers) return {};
  if (headers instanceof Headers) {
    const out: Record<string, string> = {};
    headers.forEach((value, name) => {
      out[name.toLowerCase()] = value;
    });
    return out;
  }
  if (Array.isArray(headers)) {
    return Object.fromEntries(headers.map(([name, value]) => [name.toLowerCase(), value]));
  }
  return Object.fromEntries(
    Object.entries(headers).map(([name, value]) => [name.toLowerCase(), value]),
  );
}

function makeFetch(options: FetchOptions = {}): {
  fetchImpl: E2eV2Fetch;
  calls: RecordedCall[];
} {
  const calls: RecordedCall[] = [];
  let approved = options.approval === "existing";
  const fetchImpl: E2eV2Fetch = async (path, init) => {
    const rawBody = typeof init?.body === "string" ? init.body : null;
    const call: RecordedCall = {
      path,
      method: init?.method ?? "GET",
      headers: readHeaders(init),
      body: rawBody === null ? null : (JSON.parse(rawBody) as unknown),
    };
    calls.push(call);

    if (options.respond) {
      const custom = await options.respond(call);
      if (custom !== null && custom !== undefined) return custom;
    }

    if (call.method === "GET" && path === USER_DEVICES_PATH) {
      return jsonResponse(
        options.sourceDevices ?? {
          primaryKeyEpochId: EPOCH,
          devices: [{ deviceUuid: OWN_DEVICE, deviceKeyId: OWN_KEY }],
        },
      );
    }
    if (call.method === "GET" && path === PENDING_DEVICES_PATH) {
      return jsonResponse(
        options.pendingDevices ?? {
          devices: [{ deviceUuid: TARGET, deviceKeyId: TARGET_KEY }],
        },
      );
    }
    if (call.method === "GET" && path === TARGET_BUNDLE_PATH) {
      if (options.targetMissing) {
        return jsonResponse({ code: "messaging.e2e.devices.not_found" }, 404);
      }
      return jsonResponse({
        status: options.targetStatus ?? "pending",
        bundle: options.targetBundle ?? PENDING_TARGET_BUNDLE,
      });
    }
    if (call.method === "GET" && path === APPROVAL_PATH) {
      const behavior = options.approval ?? "appears-after-approve";
      if (behavior === "existing" || (behavior === "appears-after-approve" && approved)) {
        return jsonResponse(APPROVAL_RECORD);
      }
      return jsonResponse({ code: "messaging.e2e.devices.approval_not_found" }, 404);
    }
    if (call.method === "POST" && path === APPROVE_POST_PATH) {
      if (options.approveResponseStatus !== undefined && options.approveResponseStatus !== 200) {
        return jsonResponse(
          options.approveResponseBody ?? { code: "messaging.e2e.devices.approve_failed", error: "rejected" },
          options.approveResponseStatus,
        );
      }
      approved = true;
      return jsonResponse(
        options.approveResponseBody ?? {
          deviceUuid: TARGET,
          trustedDeviceApprovalToken: TOKEN,
          trustedDeviceApprovalTokenExpiresAt: TOKEN_EXPIRES_AT,
        },
      );
    }
    if (call.method === "GET" && path === OWN_BUNDLE_PATH) {
      if (options.ownBundleMissing) {
        return jsonResponse({ code: "messaging.e2e.devices.not_found" }, 404);
      }
      return jsonResponse({
        status: options.ownBundleStatus ?? "active",
        bundle: OWN_BUNDLE,
      });
    }
    if (call.method === "POST" && path === RECOVER_POST_PATH) {
      if (options.recoverResponseStatus !== undefined && options.recoverResponseStatus !== 200) {
        return jsonResponse(
          options.recoverResponseBody ?? { code: "messaging.e2e.recovery.failed", error: "rejected" },
          options.recoverResponseStatus,
        );
      }
      return jsonResponse(
        options.recoverResponseBody ?? {
          recoveryRequestId: SERVER_RECOVERY_ID,
          expiresAt: EXPIRES_AT,
        },
      );
    }
    throw new Error(`test fetch: unexpected ${call.method} ${path}`);
  };
  return { fetchImpl, calls };
}

function makeDeps(
  log: FacadeLog,
  facade: FscpV2Facade,
  fetchImpl: E2eV2Fetch,
  overrides: Partial<V2RecoverPendingDeps> = {},
): { deps: V2RecoverPendingDeps; confirmed: V2RecoverFingerprint[] } {
  const confirmed: V2RecoverFingerprint[] = [];
  const deps: V2RecoverPendingDeps = {
    fetchImpl,
    getFacade: async () => facade,
    getOwnDeviceUuid: () => OWN_DEVICE,
    newRecoveryRequestId: () => RECOVERY_ID,
    confirm: (fingerprint) => {
      log.order.push("confirm");
      confirmed.push(fingerprint);
      return true;
    },
    ...overrides,
  };
  return { deps, confirmed };
}

function targetParams(overrides: Partial<{ ownerUserUuid: string; keyEpochId: string; targetDeviceUuid: string }> = {}) {
  return {
    ownerUserUuid: OWNER,
    keyEpochId: EPOCH,
    targetDeviceUuid: TARGET,
    ...overrides,
  };
}

// ── listPendingV2DevicesForOwner ─────────────────────────────────────────────

test("listPendingV2DevicesForOwner reads the primary epoch and lists pending devices", async () => {
  const { fetchImpl, calls } = makeFetch();

  const result = await listPendingV2DevicesForOwner(OWNER, { fetchImpl });

  assert.deepEqual(result, {
    primaryKeyEpochId: EPOCH,
    devices: [{ deviceUuid: TARGET, deviceKeyId: TARGET_KEY }],
    autoApproveDeviceUuids: [],
  });
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [`GET ${USER_DEVICES_PATH}`, `GET ${PENDING_DEVICES_PATH}`],
  );
});

test("listPendingV2DevicesForOwner forwards autoApproveDeviceUuids", async () => {
  const { fetchImpl } = makeFetch({
    pendingDevices: {
      devices: [{ deviceUuid: TARGET, deviceKeyId: TARGET_KEY }],
      autoApproveDeviceUuids: [TARGET],
    },
  });

  const result = await listPendingV2DevicesForOwner(OWNER, { fetchImpl });

  assert.deepEqual(result, {
    primaryKeyEpochId: EPOCH,
    devices: [{ deviceUuid: TARGET, deviceKeyId: TARGET_KEY }],
    autoApproveDeviceUuids: [TARGET],
  });
});

test("listPendingV2DevicesForOwner returns no devices without calling the pending route when no epoch exists", async () => {
  const { fetchImpl, calls } = makeFetch({
    sourceDevices: { primaryKeyEpochId: null, devices: [] },
  });

  const result = await listPendingV2DevicesForOwner(OWNER, { fetchImpl });

  assert.deepEqual(result, {
    primaryKeyEpochId: null,
    devices: [],
    autoApproveDeviceUuids: [],
  });
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [`GET ${USER_DEVICES_PATH}`],
  );
});

test("listPendingV2DevicesForOwner propagates HTTP errors to the caller", async () => {
  const { fetchImpl } = makeFetch({
    respond: (call) =>
      call.path === PENDING_DEVICES_PATH
        ? jsonResponse({ code: "test.pending.failed", error: "boom" }, 500)
        : null,
  });

  await assert.rejects(
    () => listPendingV2DevicesForOwner(OWNER, { fetchImpl }),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 500);
      assert.equal(error.code, "test.pending.failed");
      return true;
    },
  );
});

// ── recoverPendingV2Device: happy paths ──────────────────────────────────────

test("recoverPendingV2Device approves a pending target, confirms and posts the recovery envelope", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({ approval: "appears-after-approve" });
  const { deps, confirmed } = makeDeps(log, facade, fetchImpl);

  const result = await recoverPendingV2Device(targetParams(), deps);

  assert.deepEqual(result, {
    kind: "sent",
    recoveryRequestId: SERVER_RECOVERY_ID,
    expiresAt: EXPIRES_AT,
    targetDeviceUuid: TARGET,
  });

  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [
      `GET ${USER_DEVICES_PATH}`,
      `GET ${TARGET_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `POST ${APPROVE_POST_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `GET ${OWN_BUNDLE_PATH}`,
      `POST ${RECOVER_POST_PATH}`,
    ],
  );

  assert.deepEqual(log.order, ["deviceBundle", "approve", "prepare", "confirm", "send"]);
  assert.equal(log.deviceBundleCalls, 1);
  assert.deepEqual(log.approveRequests, [
    {
      userUuid: OWNER,
      keyEpochId: EPOCH,
      approverStatus: "active",
      newDeviceUuid: TARGET,
      newDeviceKeyId: TARGET_KEY,
      newDeviceSigningEd25519PublicKeyBase64Url: ED25519_PUB,
      newDeviceSigningMlDsa65PublicKeyBase64Url: MLDSA_PUB,
    },
  ]);

  const approvePost = calls.find(
    (call) => call.method === "POST" && call.path === APPROVE_POST_PATH,
  );
  assert.ok(approvePost);
  assert.equal(approvePost.headers["content-type"], "application/json");
  assert.deepEqual(approvePost.body, APPROVE_DTO);
  assert.equal(Object.keys(approvePost.body as Record<string, unknown>).length, 6);

  const expectedTargetRequest = {
    userUuid: OWNER,
    keyEpochId: EPOCH,
    targetDeviceUuid: TARGET,
    targetDeviceKeyId: TARGET_KEY,
    targetBundle: PENDING_TARGET_BUNDLE,
    targetStatus: "pending",
    approveRecord: APPROVAL_RECORD,
    approverBundle: OWN_BUNDLE,
    approverStatus: "active",
  };
  assert.deepEqual(log.prepareRequests, [expectedTargetRequest]);
  assert.deepEqual(confirmed, [
    { deviceUuid: TARGET, deviceKeyId: TARGET_KEY, fingerprintHex: FINGERPRINT },
  ]);
  assert.deepEqual(log.sendRequests, [
    {
      ...expectedTargetRequest,
      recoveryRequestId: RECOVERY_ID,
      confirmationHex: FINGERPRINT,
      trustedDeviceApprovalToken: TOKEN,
    },
  ]);

  const recoverPost = calls.find(
    (call) => call.method === "POST" && call.path === RECOVER_POST_PATH,
  );
  assert.ok(recoverPost);
  assert.equal(recoverPost.headers["content-type"], "application/json");
  assert.deepEqual(recoverPost.body, {
    envelope: ENVELOPE,
    trustedDeviceApprovalToken: TOKEN,
  });
});

test("recoverPendingV2Device skips approval for an active target and sends null approver fields", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({
    targetStatus: "active",
    targetBundle: ACTIVE_TARGET_BUNDLE,
  });
  const { deps, confirmed } = makeDeps(log, facade, fetchImpl);

  const result = await recoverPendingV2Device(targetParams(), deps);

  assert.equal(result.kind, "sent");
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [`GET ${USER_DEVICES_PATH}`, `GET ${TARGET_BUNDLE_PATH}`, `POST ${RECOVER_POST_PATH}`],
  );
  assert.deepEqual(log.order, ["deviceBundle", "prepare", "confirm", "send"]);
  assert.deepEqual(log.approveRequests, []);

  const expectedTargetRequest = {
    userUuid: OWNER,
    keyEpochId: EPOCH,
    targetDeviceUuid: TARGET,
    targetDeviceKeyId: TARGET_KEY,
    targetBundle: ACTIVE_TARGET_BUNDLE,
    targetStatus: "active",
    approveRecord: null,
    approverBundle: null,
    approverStatus: null,
  };
  assert.deepEqual(log.prepareRequests, [expectedTargetRequest]);
  assert.deepEqual(confirmed, [
    { deviceUuid: TARGET, deviceKeyId: TARGET_KEY, fingerprintHex: FINGERPRINT },
  ]);
  assert.deepEqual(log.sendRequests, [
    {
      ...expectedTargetRequest,
      recoveryRequestId: RECOVERY_ID,
      confirmationHex: FINGERPRINT,
      trustedDeviceApprovalToken: null,
    },
  ]);

  const recoverPost = calls.find((call) => call.path === RECOVER_POST_PATH);
  assert.ok(recoverPost);
  const body = recoverPost.body as Record<string, unknown>;
  assert.deepEqual(body, { envelope: ENVELOPE });
  assert.equal("trustedDeviceApprovalToken" in body, false);
});

test("recoverPendingV2Device uses an existing approval record without an approve POST", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({ approval: "existing" });
  const { deps } = makeDeps(log, facade, fetchImpl);

  const result = await recoverPendingV2Device(targetParams(), deps);

  assert.equal(result.kind, "sent");
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [
      `GET ${USER_DEVICES_PATH}`,
      `GET ${TARGET_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `GET ${OWN_BUNDLE_PATH}`,
      `POST ${RECOVER_POST_PATH}`,
    ],
  );
  assert.deepEqual(log.order, ["deviceBundle", "prepare", "confirm", "send"]);
  assert.deepEqual(log.approveRequests, []);
  assert.deepEqual(log.prepareRequests[0]?.approveRecord, APPROVAL_RECORD);
  assert.deepEqual(log.prepareRequests[0]?.approverBundle, OWN_BUNDLE);
  assert.equal(log.prepareRequests[0]?.approverStatus, "active");
  assert.equal(log.sendRequests[0]?.trustedDeviceApprovalToken, null);

  const recoverPost = calls.find((call) => call.path === RECOVER_POST_PATH);
  assert.ok(recoverPost);
  assert.deepEqual(recoverPost.body, { envelope: ENVELOPE });
});

// ── recoverPendingV2Device: confirmation and cancellation ────────────────────

test("recoverPendingV2Device cancels without send or post when confirm returns false", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({ targetStatus: "active", targetBundle: ACTIVE_TARGET_BUNDLE });
  let confirmCalls = 0;
  const { deps } = makeDeps(log, facade, fetchImpl, {
    confirm: () => {
      confirmCalls += 1;
      return false;
    },
  });

  const result = await recoverPendingV2Device(targetParams(), deps);

  assert.deepEqual(result, { kind: "cancelled", targetDeviceUuid: TARGET });
  assert.equal(confirmCalls, 1);
  assert.deepEqual(log.order, ["deviceBundle", "prepare"]);
  assert.deepEqual(log.sendRequests, []);
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [`GET ${USER_DEVICES_PATH}`, `GET ${TARGET_BUNDLE_PATH}`],
  );
});

test("recoverPendingV2Device maps a throwing confirm to a failed confirm stage without send or post", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({ approval: "existing" });
  const { deps } = makeDeps(log, facade, fetchImpl, {
    confirm: async () => {
      throw new Error("confirm dialog failed");
    },
  });

  const result = await recoverPendingV2Device(targetParams(), deps);

  const failure = expectFailed(result);
  assert.equal(failure.stage, "confirm");
  assert.equal(failure.code, V2_RECOVER_FAILURE_CODES.confirmFailed);
  assert.deepEqual(log.order, ["deviceBundle", "prepare"]);
  assert.deepEqual(log.sendRequests, []);
  assert.equal(
    calls.some((call) => call.path === RECOVER_POST_PATH),
    false,
  );
});

// ── recoverPendingV2Device: source checks ────────────────────────────────────

test("recoverPendingV2Device fails source_not_active before opening the facade or approving", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({
    sourceDevices: {
      primaryKeyEpochId: EPOCH,
      devices: [{ deviceUuid: "99999999-9999-4999-8999-999999999999", deviceKeyId: OWN_KEY }],
    },
  });
  let facadeOpened = 0;
  const { deps } = makeDeps(log, facade, fetchImpl, {
    getFacade: async () => {
      facadeOpened += 1;
      return facade;
    },
  });

  const result = await recoverPendingV2Device(targetParams(), deps);

  const failure = expectFailed(result);
  assert.equal(failure.stage, "source");
  assert.equal(failure.code, V2_RECOVER_FAILURE_CODES.sourceNotActive);
  assert.equal(facadeOpened, 0);
  assert.deepEqual(log.order, []);
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [`GET ${USER_DEVICES_PATH}`],
  );
});

test("recoverPendingV2Device reports needs-bootstrap and epoch-mismatch from the source read", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);

  const noEpoch = makeFetch({ sourceDevices: { primaryKeyEpochId: null, devices: [] } });
  const { deps: noEpochDeps } = makeDeps(log, facade, noEpoch.fetchImpl);
  const noEpochResult = expectFailed(await recoverPendingV2Device(targetParams(), noEpochDeps));
  assert.equal(noEpochResult.stage, "source");
  assert.equal(noEpochResult.code, V2_RECOVER_FAILURE_CODES.needsBootstrap);
  assert.deepEqual(log.order, []);

  const otherEpoch = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const mismatch = makeFetch({
    sourceDevices: {
      primaryKeyEpochId: otherEpoch,
      devices: [{ deviceUuid: OWN_DEVICE, deviceKeyId: OWN_KEY }],
    },
  });
  const { deps: mismatchDeps } = makeDeps(log, facade, mismatch.fetchImpl);
  const mismatchResult = expectFailed(await recoverPendingV2Device(targetParams(), mismatchDeps));
  assert.equal(mismatchResult.stage, "source");
  assert.equal(mismatchResult.code, V2_RECOVER_FAILURE_CODES.epochMismatch);
  assert.deepEqual(log.order, []);
});

// ── recoverPendingV2Device: target and material failures ─────────────────────

test("recoverPendingV2Device maps a missing target to not_found and a revoked target to revoked", async () => {
  for (const scenario of ["missing", "revoked"] as const) {
    const log = freshLog();
    const facade = makeFakeFacade(log);
    const { fetchImpl, calls } = makeFetch(
      scenario === "missing" ? { targetMissing: true } : { targetStatus: "revoked" },
    );
    const { deps } = makeDeps(log, facade, fetchImpl);

    const result = await recoverPendingV2Device(targetParams(), deps);

    const failure = expectFailed(result);
    assert.equal(failure.stage, "target");
    assert.equal(
      failure.code,
      scenario === "missing"
        ? V2_RECOVER_FAILURE_CODES.notFound
        : V2_RECOVER_FAILURE_CODES.revoked,
    );
    assert.deepEqual(log.order, ["deviceBundle"]);
    assert.deepEqual(
      calls.map((call) => `${call.method} ${call.path}`),
      [`GET ${USER_DEVICES_PATH}`, `GET ${TARGET_BUNDLE_PATH}`],
    );
  }
});

test("recoverPendingV2Device rejects a pending bundle without deviceKeyId or signing keys", async () => {
  const missingKeyIdLog = freshLog();
  const missingKeyIdFetch = makeFetch({
    targetBundle: {
      signingEd25519PublicKeyBase64Url: ED25519_PUB,
      signingMlDsa65PublicKeyBase64Url: MLDSA_PUB,
    },
  });
  const { deps: missingKeyIdDeps } = makeDeps(
    missingKeyIdLog,
    makeFakeFacade(missingKeyIdLog),
    missingKeyIdFetch.fetchImpl,
  );
  const missingKeyIdResult = expectFailed(
    await recoverPendingV2Device(targetParams(), missingKeyIdDeps),
  );
  assert.equal(missingKeyIdResult.stage, "target");
  assert.equal(missingKeyIdResult.code, V2_RECOVER_FAILURE_CODES.malformedBundle);
  assert.deepEqual(missingKeyIdLog.approveRequests, []);
  assert.deepEqual(
    missingKeyIdFetch.calls.map((call) => `${call.method} ${call.path}`),
    [`GET ${USER_DEVICES_PATH}`, `GET ${TARGET_BUNDLE_PATH}`],
  );

  const missingSigningLog = freshLog();
  const missingSigningFetch = makeFetch({
    targetBundle: { deviceKeyId: TARGET_KEY, signingMlDsa65PublicKeyBase64Url: MLDSA_PUB },
  });
  const { deps: missingSigningDeps } = makeDeps(
    missingSigningLog,
    makeFakeFacade(missingSigningLog),
    missingSigningFetch.fetchImpl,
  );
  const missingSigningResult = expectFailed(
    await recoverPendingV2Device(targetParams(), missingSigningDeps),
  );
  assert.equal(missingSigningResult.stage, "target");
  assert.equal(missingSigningResult.code, V2_RECOVER_FAILURE_CODES.malformedBundle);
  assert.deepEqual(missingSigningLog.approveRequests, []);
  assert.deepEqual(
    missingSigningFetch.calls.map((call) => `${call.method} ${call.path}`),
    [
      `GET ${USER_DEVICES_PATH}`,
      `GET ${TARGET_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
    ],
  );
});

test("recoverPendingV2Device fails material when the facade has no device material or throws", async () => {
  const cases = [
    {
      label: "missing material code",
      error: new FscpV2FacadeError("missing material", FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial),
      code: "fscp.v2.missingdevicematerial",
    },
    { label: "plain failure", error: new Error("store broken"), code: V2_RECOVER_FAILURE_CODES.materialFailed },
  ];

  for (const { error, code } of cases) {
    const log = freshLog();
    const facade = makeFakeFacade(log, {
      deviceBundle: () => {
        throw error;
      },
    });
    const { fetchImpl, calls } = makeFetch();
    const { deps } = makeDeps(log, facade, fetchImpl);

    const result = await recoverPendingV2Device(targetParams(), deps);

    const failure = expectFailed(result);
    assert.equal(failure.stage, "material");
    assert.equal(failure.code, code);
    assert.deepEqual(log.order, ["deviceBundle"]);
    assert.deepEqual(
      calls.map((call) => `${call.method} ${call.path}`),
      [`GET ${USER_DEVICES_PATH}`],
    );
  }
});

// ── recoverPendingV2Device: approval failures ────────────────────────────────

test("recoverPendingV2Device fails approve approval_not_found when the approval is still missing after approve", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl, calls } = makeFetch({ approval: "still-absent" });
  const { deps } = makeDeps(log, facade, fetchImpl);

  const result = await recoverPendingV2Device(targetParams(), deps);

  const failure = expectFailed(result);
  assert.equal(failure.stage, "approve");
  assert.equal(failure.code, V2_RECOVER_FAILURE_CODES.approvalNotFound);
  assert.deepEqual(log.order, ["deviceBundle", "approve"]);
  assert.deepEqual(log.prepareRequests, []);
  assert.deepEqual(
    calls.map((call) => `${call.method} ${call.path}`),
    [
      `GET ${USER_DEVICES_PATH}`,
      `GET ${TARGET_BUNDLE_PATH}`,
      `GET ${APPROVAL_PATH}`,
      `POST ${APPROVE_POST_PATH}`,
      `GET ${APPROVAL_PATH}`,
    ],
  );
});

test("recoverPendingV2Device fails source when the own bundle is missing or not active", async () => {
  for (const scenario of ["missing", "pending"] as const) {
    const log = freshLog();
    const facade = makeFakeFacade(log);
    const { fetchImpl, calls } = makeFetch({
      approval: "existing",
      ...(scenario === "missing" ? { ownBundleMissing: true } : { ownBundleStatus: "pending" as const }),
    });
    const { deps } = makeDeps(log, facade, fetchImpl);

    const result = await recoverPendingV2Device(targetParams(), deps);

    const failure = expectFailed(result);
    assert.equal(failure.stage, "source");
    assert.equal(
      failure.code,
      scenario === "missing"
        ? V2_RECOVER_FAILURE_CODES.sourceNotFound
        : V2_RECOVER_FAILURE_CODES.sourceNotActive,
    );
    assert.deepEqual(log.order, ["deviceBundle"]);
    assert.equal(
      calls.some((call) => call.path === RECOVER_POST_PATH),
      false,
    );
  }
});

// ── recoverPendingV2Device: facade error mapping ─────────────────────────────

test("recoverPendingV2Device maps facade approve code 12 to failed approve", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log, {
    approveDevice: () => {
      throw new FscpV2FacadeError("approve failed", FSCP_V2_FACADE_ERROR_CODES.approve);
    },
  });
  const { fetchImpl, calls } = makeFetch({ approval: "appears-after-approve" });
  const { deps } = makeDeps(log, facade, fetchImpl);

  const result = await recoverPendingV2Device(targetParams(), deps);

  const failure = expectFailed(result);
  assert.equal(failure.stage, "approve");
  assert.equal(failure.code, "fscp.v2.approve");
  assert.deepEqual(log.order, ["deviceBundle", "approve"]);
  assert.equal(
    calls.some((call) => call.path === APPROVE_POST_PATH && call.method === "POST"),
    false,
  );
});

test("recoverPendingV2Device maps facade d2d code 13 to failed prepare and failed send", async () => {
  const prepareLog = freshLog();
  const prepareFacade = makeFakeFacade(prepareLog, {
    prepareD2dTarget: async () => {
      throw new FscpV2FacadeError("d2d prepare failed", FSCP_V2_FACADE_ERROR_CODES.d2d);
    },
  });
  const prepareFetch = makeFetch({ targetStatus: "active", targetBundle: ACTIVE_TARGET_BUNDLE });
  const { deps: prepareDeps } = makeDeps(prepareLog, prepareFacade, prepareFetch.fetchImpl);
  const prepareResult = expectFailed(
    await recoverPendingV2Device(targetParams(), prepareDeps),
  );
  assert.equal(prepareResult.stage, "prepare");
  assert.equal(prepareResult.code, "fscp.v2.d2d");
  assert.deepEqual(prepareLog.order, ["deviceBundle", "prepare"]);
  assert.equal(
    prepareFetch.calls.some((call) => call.path === RECOVER_POST_PATH),
    false,
  );

  const sendLog = freshLog();
  const sendFacade = makeFakeFacade(sendLog, {
    sendD2dRecovery: async () => {
      throw new FscpV2FacadeError("d2d send failed", FSCP_V2_FACADE_ERROR_CODES.d2d);
    },
  });
  const sendFetch = makeFetch({ targetStatus: "active", targetBundle: ACTIVE_TARGET_BUNDLE });
  const { deps: sendDeps } = makeDeps(sendLog, sendFacade, sendFetch.fetchImpl);
  const sendResult = expectFailed(await recoverPendingV2Device(targetParams(), sendDeps));
  assert.equal(sendResult.stage, "send");
  assert.equal(sendResult.code, "fscp.v2.d2d");
  assert.deepEqual(sendLog.order, ["deviceBundle", "prepare", "confirm", "send"]);
  assert.equal(
    sendFetch.calls.some((call) => call.path === RECOVER_POST_PATH),
    false,
  );
});

test("recoverPendingV2Device fails prepare on a normalized device mismatch without confirming", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log, {
    prepareD2dTarget: async () => ({
      deviceUuid: TARGET,
      deviceKeyId: "99999999-9999-4999-8999-999999999999",
      fingerprintHex: FINGERPRINT,
    }),
  });
  const { fetchImpl } = makeFetch({ targetStatus: "active", targetBundle: ACTIVE_TARGET_BUNDLE });
  let confirmCalls = 0;
  const { deps } = makeDeps(log, facade, fetchImpl, {
    confirm: () => {
      confirmCalls += 1;
      return true;
    },
  });

  const result = await recoverPendingV2Device(targetParams(), deps);

  const failure = expectFailed(result);
  assert.equal(failure.stage, "prepare");
  assert.equal(failure.code, V2_RECOVER_FAILURE_CODES.prepareMismatch);
  assert.equal(confirmCalls, 0);
  assert.deepEqual(log.sendRequests, []);
});

// ── recoverPendingV2Device: transport and params ─────────────────────────────

test("recoverPendingV2Device maps transport rejections to failed stages without throwing", async () => {
  const sourceLog = freshLog();
  const sourceFacade = makeFakeFacade(sourceLog);
  const sourceFetch = makeFetch({
    respond: (call) => {
      if (call.path === USER_DEVICES_PATH) throw new Error("offline");
      return null;
    },
  });
  const { deps: sourceDeps } = makeDeps(sourceLog, sourceFacade, sourceFetch.fetchImpl);
  const sourceResult = expectFailed(await recoverPendingV2Device(targetParams(), sourceDeps));
  assert.equal(sourceResult.stage, "source");
  assert.equal(sourceResult.code, null);
  assert.equal("status" in sourceResult, false);

  const postLog = freshLog();
  const postFacade = makeFakeFacade(postLog);
  const postFetch = makeFetch({
    targetStatus: "active",
    targetBundle: ACTIVE_TARGET_BUNDLE,
    respond: (call) => {
      if (call.method === "POST" && call.path === RECOVER_POST_PATH) throw new Error("offline");
      return null;
    },
  });
  const { deps: postDeps } = makeDeps(postLog, postFacade, postFetch.fetchImpl);
  const postResult = expectFailed(await recoverPendingV2Device(targetParams(), postDeps));
  assert.equal(postResult.stage, "post");
  assert.equal(postResult.code, null);
  assert.equal("status" in postResult, false);
  assert.deepEqual(postLog.order, ["deviceBundle", "prepare", "confirm", "send"]);
});

test("recoverPendingV2Device maps an HTTP post failure with status and server code", async () => {
  const log = freshLog();
  const facade = makeFakeFacade(log);
  const { fetchImpl } = makeFetch({
    targetStatus: "active",
    targetBundle: ACTIVE_TARGET_BUNDLE,
    recoverResponseStatus: 409,
    recoverResponseBody: { code: "messaging.e2e.recovery.conflict", error: "conflict" },
  });
  const { deps } = makeDeps(log, facade, fetchImpl);

  const result = await recoverPendingV2Device(targetParams(), deps);

  const failure = expectFailed(result);
  assert.equal(failure.stage, "post");
  assert.equal(failure.status, 409);
  assert.equal(failure.code, "messaging.e2e.recovery.conflict");
});

test("recoverPendingV2Device fails params on blank identifiers before any request or facade call", async () => {
  const cases = [
    { ownerUserUuid: " ", keyEpochId: EPOCH, targetDeviceUuid: TARGET },
    { ownerUserUuid: OWNER, keyEpochId: "  ", targetDeviceUuid: TARGET },
    { ownerUserUuid: OWNER, keyEpochId: EPOCH, targetDeviceUuid: "" },
  ];

  for (const params of cases) {
    const log = freshLog();
    const facade = makeFakeFacade(log);
    const { fetchImpl, calls } = makeFetch();
    let facadeOpened = 0;
    const { deps } = makeDeps(log, facade, fetchImpl, {
      getFacade: async () => {
        facadeOpened += 1;
        return facade;
      },
    });

    const result = await recoverPendingV2Device(params, deps);

    const failure = expectFailed(result);
    assert.equal(failure.stage, "params");
    assert.equal(failure.code, V2_RECOVER_FAILURE_CODES.invalidParams);
    assert.equal(facadeOpened, 0);
    assert.deepEqual(log.order, []);
    assert.equal(calls.length, 0);
  }
});
