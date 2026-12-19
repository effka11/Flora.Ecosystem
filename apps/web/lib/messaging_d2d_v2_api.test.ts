import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@/lib/authorized_fetch";
import type { FscpV2ApproveDeviceRequestDto } from "@flora/client-core/fscp/v2";
import {
  getV2DeviceApprovalV2,
  getV2DeviceBundleV2,
  getV2RecoveryEnvelopeV2,
  listV2PendingDevicesV2,
  postV2ApproveDeviceV2,
  postV2RecoveryEnvelopeV2,
  type V2DeviceApprovalRecordV2,
} from "./messaging_d2d_v2_api.js";
import type { E2eV2Fetch } from "./messaging_e2e_v2_api.js";

const EPOCH = "22222222-2222-4222-8222-222222222222";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const KEY_ID = "44444444-4444-4444-8444-444444444444";
const APPROVING_DEVICE = "55555555-5555-4555-8555-555555555555";
const RECOVERY_ID = "66666666-6666-4666-8666-666666666666";
const EXPIRES_AT = "2026-01-02T03:14:05.000Z";
const APPROVED_AT = "2026-01-02T03:00:00.000Z";
const TOKEN = "trusted-device-approval-token-canary";

const APPROVE_BODY: FscpV2ApproveDeviceRequestDto = {
  approvingDeviceUuid: APPROVING_DEVICE,
  newDeviceKeyId: KEY_ID,
  newDeviceSigningEd25519PublicKeyBase64Url: "ed25519-pub",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "mldsa65-pub",
  approvalSignatureBase64Url: "approval-ed",
  approvalMlDsa65SignatureBase64Url: "approval-ml",
};

const APPROVAL_RECORD: V2DeviceApprovalRecordV2 = {
  approvingDeviceUuid: APPROVING_DEVICE,
  newDeviceKeyId: KEY_ID,
  newDeviceSigningEd25519PublicKeyBase64Url: "ed25519-pub",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "mldsa65-pub",
  approvalSignatureBase64Url: "approval-ed",
  approvalMlDsa65SignatureBase64Url: "approval-ml",
  approvedAt: APPROVED_AT,
};

type RecordedCall = Readonly<{
  path: string;
  method: string | undefined;
  headers: Record<string, string>;
  body: unknown;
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

function recordingFetch(respond: (call: RecordedCall) => Response | Promise<Response>): {
  fetchImpl: E2eV2Fetch;
  calls: RecordedCall[];
} {
  const calls: RecordedCall[] = [];
  const fetchImpl: E2eV2Fetch = async (path, init) => {
    const rawBody = typeof init?.body === "string" ? init.body : null;
    const call: RecordedCall = {
      path,
      method: init?.method,
      headers: readHeaders(init),
      body: rawBody === null ? null : (JSON.parse(rawBody) as unknown),
    };
    calls.push(call);
    return respond(call);
  };
  return { fetchImpl, calls };
}

function jsonResponse(body: unknown, status = 200): Response {
  return Response.json(body, { status });
}

async function expectPlainError(
  run: () => Promise<unknown>,
  label: string,
): Promise<void> {
  await assert.rejects(run, (error: unknown) => {
    assert.ok(error instanceof Error, `${label}: expected an Error`);
    assert.equal(
      error instanceof ApiRequestError,
      false,
      `${label}: validation failures must not be ApiRequestError`,
    );
    return true;
  });
}

// ── getV2DeviceBundleV2 ──────────────────────────────────────────────────────

test("getV2DeviceBundleV2 calls the device bundle route and parses the status and bundle", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ status: "pending", bundle: { version: 2, deviceKeyId: KEY_ID } }),
  );

  const result = await getV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl);

  assert.deepEqual(result, {
    found: true,
    status: "pending",
    bundle: { version: 2, deviceKeyId: KEY_ID },
  });
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.path, `/api/messaging/e2e/epochs/${EPOCH}/devices/${DEVICE}`);
  assert.equal(calls[0]?.method, "GET");
  assert.equal(calls[0]?.body, null);
});

test("getV2DeviceBundleV2 accepts each lifecycle status and trims and encodes both segments", async () => {
  for (const status of ["pending", "active", "revoked"] as const) {
    const { fetchImpl, calls } = recordingFetch(() =>
      jsonResponse({ status, bundle: {} }),
    );
    const result = await getV2DeviceBundleV2(
      { keyEpochId: "  epoch/one  ", deviceUuid: " device two " },
      fetchImpl,
    );
    assert.deepEqual(result, { found: true, status, bundle: {} });
    assert.equal(
      calls[0]?.path,
      `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/one")}` +
        `/devices/${encodeURIComponent("device two")}`,
    );
  }
});

test("getV2DeviceBundleV2 maps 404 to found:false without parsing the body", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse({ code: "not.found" }, 404));

  const result = await getV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl);

  assert.deepEqual(result, { found: false });
});

test("getV2DeviceBundleV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.bundle.failed", error: "boom" }, 500),
  );

  await assert.rejects(
    () => getV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 500);
      assert.equal(error.code, "test.bundle.failed");
      return true;
    },
  );
});

test("getV2DeviceBundleV2 rejects malformed responses", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: [] },
    { label: "missing bundle", body: { status: "pending" } },
    { label: "extra key", body: { status: "pending", bundle: {}, extra: true } },
    { label: "bad status", body: { status: "unknown", bundle: {} } },
    { label: "bundle array", body: { status: "pending", bundle: [] } },
    { label: "bundle null", body: { status: "pending", bundle: null } },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(
      () => getV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl),
      label,
    );
  }
});

test("getV2DeviceBundleV2 rejects invalid JSON and propagates transport failures", async () => {
  const invalidJson = new Response("not-json", { status: 200 });
  const { fetchImpl } = recordingFetch(() => invalidJson);
  await expectPlainError(
    () => getV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl),
    "invalid json",
  );

  const failure = new Error("offline");
  const rejecting: E2eV2Fetch = () => Promise.reject(failure);
  await assert.rejects(
    () => getV2DeviceBundleV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, rejecting),
    (error: unknown) => error === failure,
  );
});

// ── getV2DeviceApprovalV2 ────────────────────────────────────────────────────

test("getV2DeviceApprovalV2 calls the approve route and parses the seven-field record", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(APPROVAL_RECORD));

  const result = await getV2DeviceApprovalV2(` ${DEVICE} `, fetchImpl);

  assert.deepEqual(result, { found: true, record: APPROVAL_RECORD });
  assert.equal(Object.keys(result.found ? result.record : {}).length, 7);
  assert.equal(calls[0]?.path, `/api/messaging/devices/${DEVICE}/approve`);
  assert.equal(calls[0]?.method, "GET");
  assert.equal(calls[0]?.body, null);
});

test("getV2DeviceApprovalV2 encodes the device segment and maps 404 to found:false", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse({ code: "missing" }, 404));

  const result = await getV2DeviceApprovalV2("dev/one two", fetchImpl);

  assert.deepEqual(result, { found: false });
  assert.equal(
    calls[0]?.path,
    `/api/messaging/devices/${encodeURIComponent("dev/one two")}/approve`,
  );
});

test("getV2DeviceApprovalV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.approval.failed", error: "boom" }, 403),
  );

  await assert.rejects(
    () => getV2DeviceApprovalV2(DEVICE, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 403);
      assert.equal(error.code, "test.approval.failed");
      return true;
    },
  );
});

test("getV2DeviceApprovalV2 rejects malformed responses", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: "x" },
    { label: "missing approvedAt", body: { ...APPROVAL_RECORD, approvedAt: undefined } },
    { label: "blank newDeviceKeyId", body: { ...APPROVAL_RECORD, newDeviceKeyId: "  " } },
    { label: "wrong type", body: { ...APPROVAL_RECORD, approvingDeviceUuid: 5 } },
    { label: "extra field", body: { ...APPROVAL_RECORD, extra: "x" } },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(() => getV2DeviceApprovalV2(DEVICE, fetchImpl), label);
  }
});

// ── listV2PendingDevicesV2 ───────────────────────────────────────────────────

test("listV2PendingDevicesV2 calls the pending devices route and parses the list", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ devices: [{ deviceUuid: DEVICE, deviceKeyId: KEY_ID }] }),
  );

  const result = await listV2PendingDevicesV2(` ${EPOCH} `, fetchImpl);

  assert.deepEqual(result, {
    devices: [{ deviceUuid: DEVICE, deviceKeyId: KEY_ID }],
    autoApproveDeviceUuids: [],
  });
  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${EPOCH}/pending-devices`,
  );
  assert.equal(calls[0]?.method, "GET");
  assert.equal(calls[0]?.body, null);
});

test("listV2PendingDevicesV2 encodes the epoch segment and accepts an empty list", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse({ devices: [] }));

  const result = await listV2PendingDevicesV2("epoch/one two", fetchImpl);

  assert.deepEqual(result, { devices: [], autoApproveDeviceUuids: [] });
  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/one two")}/pending-devices`,
  );
});

test("listV2PendingDevicesV2 reads and deduplicates autoApproveDeviceUuids", async () => {
  const first = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
  const second = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({
      devices: [{ deviceUuid: DEVICE, deviceKeyId: KEY_ID }],
      autoApproveDeviceUuids: [` ${first.toUpperCase()} `, second, first],
    }),
  );

  const result = await listV2PendingDevicesV2(EPOCH, fetchImpl);

  assert.deepEqual(result, {
    devices: [{ deviceUuid: DEVICE, deviceKeyId: KEY_ID }],
    autoApproveDeviceUuids: [first, second],
  });
  assert.equal(calls.length, 1);
});

test("listV2PendingDevicesV2 defaults absent autoApproveDeviceUuids to an empty list", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ devices: [{ deviceUuid: DEVICE, deviceKeyId: KEY_ID }] }),
  );

  const result = await listV2PendingDevicesV2(EPOCH, fetchImpl);

  assert.deepEqual(result.autoApproveDeviceUuids, []);
});

test("listV2PendingDevicesV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.pending.failed", error: "boom" }, 500),
  );

  await assert.rejects(
    () => listV2PendingDevicesV2(EPOCH, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 500);
      assert.equal(error.code, "test.pending.failed");
      return true;
    },
  );
});

test("listV2PendingDevicesV2 rejects malformed responses", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: [] },
    { label: "extra top-level key", body: { devices: [], extra: true } },
    { label: "devices not an array", body: { devices: {} } },
    { label: "entry not an object", body: { devices: ["x"] } },
    { label: "entry extra key", body: { devices: [{ deviceUuid: DEVICE, deviceKeyId: KEY_ID, x: 1 }] } },
    { label: "empty deviceUuid", body: { devices: [{ deviceUuid: " ", deviceKeyId: KEY_ID }] } },
    { label: "empty deviceKeyId", body: { devices: [{ deviceUuid: DEVICE, deviceKeyId: "" }] } },
    {
      label: "autoApproveDeviceUuids not an array",
      body: { devices: [], autoApproveDeviceUuids: "x" },
    },
    {
      label: "autoApproveDeviceUuids null",
      body: { devices: [], autoApproveDeviceUuids: null },
    },
    {
      label: "autoApproveDeviceUuids non-string entry",
      body: { devices: [], autoApproveDeviceUuids: [1] },
    },
    {
      label: "autoApproveDeviceUuids blank entry",
      body: { devices: [], autoApproveDeviceUuids: [" "] },
    },
    {
      label: "autoApproveDeviceUuids non-UUID entry",
      body: { devices: [], autoApproveDeviceUuids: ["not-a-uuid"] },
    },
    {
      label: "extra key next to autoApproveDeviceUuids",
      body: { devices: [], autoApproveDeviceUuids: [], extra: true },
    },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(() => listV2PendingDevicesV2(EPOCH, fetchImpl), label);
  }
});

// ── postV2ApproveDeviceV2 ────────────────────────────────────────────────────

test("postV2ApproveDeviceV2 posts the exact six-field body with JSON content type", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({
      deviceUuid: DEVICE,
      trustedDeviceApprovalToken: TOKEN,
      trustedDeviceApprovalTokenExpiresAt: EXPIRES_AT,
    }),
  );

  const result = await postV2ApproveDeviceV2(
    { keyEpochId: ` ${EPOCH} `, deviceUuid: ` ${DEVICE} `, body: APPROVE_BODY },
    fetchImpl,
  );

  assert.deepEqual(result, {
    deviceUuid: DEVICE,
    trustedDeviceApprovalToken: TOKEN,
    trustedDeviceApprovalTokenExpiresAt: EXPIRES_AT,
  });
  const call = calls[0];
  assert.ok(call);
  assert.equal(call.path, `/api/messaging/e2e/epochs/${EPOCH}/devices/${DEVICE}/approve`);
  assert.equal(call.method, "POST");
  assert.equal(call.headers["content-type"], "application/json");
  assert.deepEqual(call.body, APPROVE_BODY);
  assert.equal(Object.keys(call.body as Record<string, unknown>).length, 6);
});

test("postV2ApproveDeviceV2 encodes path segments", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ deviceUuid: "dev/one two" }),
  );

  await postV2ApproveDeviceV2(
    { keyEpochId: "epoch/one", deviceUuid: " dev/one two ", body: APPROVE_BODY },
    fetchImpl,
  );

  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/one")}` +
      `/devices/${encodeURIComponent("dev/one two")}/approve`,
  );
});

test("postV2ApproveDeviceV2 normalizes the echoed device uuid and parses optional fields", async () => {
  const withAbsent = recordingFetch(() => jsonResponse({ deviceUuid: DEVICE }));
  assert.deepEqual(
    await postV2ApproveDeviceV2(
      { keyEpochId: EPOCH, deviceUuid: DEVICE, body: APPROVE_BODY },
      withAbsent.fetchImpl,
    ),
    { deviceUuid: DEVICE, trustedDeviceApprovalToken: null, trustedDeviceApprovalTokenExpiresAt: null },
  );

  const withNulls = recordingFetch(() =>
    jsonResponse({
      deviceUuid: DEVICE.toUpperCase(),
      trustedDeviceApprovalToken: null,
      trustedDeviceApprovalTokenExpiresAt: null,
    }),
  );
  assert.deepEqual(
    await postV2ApproveDeviceV2(
      { keyEpochId: EPOCH, deviceUuid: DEVICE, body: APPROVE_BODY },
      withNulls.fetchImpl,
    ),
    {
      deviceUuid: DEVICE.toUpperCase(),
      trustedDeviceApprovalToken: null,
      trustedDeviceApprovalTokenExpiresAt: null,
    },
  );

  const withPartial = recordingFetch(() =>
    jsonResponse({ deviceUuid: DEVICE, trustedDeviceApprovalToken: TOKEN }),
  );
  assert.deepEqual(
    await postV2ApproveDeviceV2(
      { keyEpochId: EPOCH, deviceUuid: DEVICE, body: APPROVE_BODY },
      withPartial.fetchImpl,
    ),
    { deviceUuid: DEVICE, trustedDeviceApprovalToken: TOKEN, trustedDeviceApprovalTokenExpiresAt: null },
  );
});

test("postV2ApproveDeviceV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.approve.failed", error: "boom" }, 403),
  );

  await assert.rejects(
    () => postV2ApproveDeviceV2({ keyEpochId: EPOCH, deviceUuid: DEVICE, body: APPROVE_BODY }, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 403);
      assert.equal(error.code, "test.approve.failed");
      return true;
    },
  );
});

test("postV2ApproveDeviceV2 rejects malformed responses and a mismatched target device", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: [] },
    { label: "missing deviceUuid", body: {} },
    { label: "blank deviceUuid", body: { deviceUuid: " " } },
    {
      label: "mismatched deviceUuid",
      body: { deviceUuid: "99999999-9999-4999-8999-999999999999" },
    },
    { label: "blank token", body: { deviceUuid: DEVICE, trustedDeviceApprovalToken: "  " } },
    {
      label: "blank token expiry",
      body: { deviceUuid: DEVICE, trustedDeviceApprovalTokenExpiresAt: "" },
    },
    { label: "wrong token type", body: { deviceUuid: DEVICE, trustedDeviceApprovalToken: 5 } },
    { label: "extra field", body: { deviceUuid: DEVICE, extra: true } },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(
      () => postV2ApproveDeviceV2({ keyEpochId: EPOCH, deviceUuid: DEVICE, body: APPROVE_BODY }, fetchImpl),
      label,
    );
  }
});

// ── postV2RecoveryEnvelopeV2 ─────────────────────────────────────────────────

test("postV2RecoveryEnvelopeV2 posts the envelope with the token and parses the receipt", async () => {
  const envelope = { version: 2, targetDeviceKeyId: KEY_ID };
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ recoveryRequestId: RECOVERY_ID, expiresAt: EXPIRES_AT }),
  );

  const result = await postV2RecoveryEnvelopeV2(
    {
      keyEpochId: ` ${EPOCH} `,
      deviceUuid: ` ${DEVICE} `,
      envelope,
      trustedDeviceApprovalToken: TOKEN,
    },
    fetchImpl,
  );

  assert.deepEqual(result, { recoveryRequestId: RECOVERY_ID, expiresAt: EXPIRES_AT });
  const call = calls[0];
  assert.ok(call);
  assert.equal(call.path, `/api/messaging/e2e/epochs/${EPOCH}/devices/${DEVICE}/recover-key`);
  assert.equal(call.method, "POST");
  assert.equal(call.headers["content-type"], "application/json");
  assert.deepEqual(call.body, { envelope, trustedDeviceApprovalToken: TOKEN });
});

test("postV2RecoveryEnvelopeV2 omits the token key when the token is null", async () => {
  const envelope = { version: 2 };
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ recoveryRequestId: RECOVERY_ID, expiresAt: EXPIRES_AT }),
  );

  await postV2RecoveryEnvelopeV2(
    { keyEpochId: EPOCH, deviceUuid: DEVICE, envelope, trustedDeviceApprovalToken: null },
    fetchImpl,
  );

  const body = calls[0]?.body as Record<string, unknown>;
  assert.deepEqual(body, { envelope });
  assert.equal("trustedDeviceApprovalToken" in body, false);
});

test("getV2RecoveryEnvelopeV2 reads the stored envelope and reports 404 as waiting", async () => {
  const envelope = { version: 2, recoveryRequestId: RECOVERY_ID };
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({
      envelope,
      sourceDeviceUuid: APPROVING_DEVICE,
      recoveryRequestId: RECOVERY_ID,
      createdAt: APPROVED_AT,
      expiresAt: EXPIRES_AT,
    }),
  );

  const result = await getV2RecoveryEnvelopeV2(
    { keyEpochId: " epoch/1 ", deviceUuid: " device/1 " },
    fetchImpl,
  );

  assert.deepEqual(result, {
    found: true,
    envelope,
    sourceDeviceUuid: APPROVING_DEVICE,
    recoveryRequestId: RECOVERY_ID,
    createdAt: APPROVED_AT,
    expiresAt: EXPIRES_AT,
    expiresAtUnixSeconds: Math.floor(Date.parse(EXPIRES_AT) / 1000),
  });
  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/1")}` +
      `/devices/${encodeURIComponent("device/1")}/recover-key`,
  );
  assert.equal(calls[0]?.method, "GET");

  const missing = recordingFetch(() => new Response(null, { status: 404 }));
  assert.deepEqual(
    await getV2RecoveryEnvelopeV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, missing.fetchImpl),
    { found: false },
  );
});

test("getV2RecoveryEnvelopeV2 rejects malformed bodies and propagates HTTP errors", async () => {
  const valid = {
    envelope: { version: 2 },
    sourceDeviceUuid: APPROVING_DEVICE,
    recoveryRequestId: RECOVERY_ID,
    createdAt: APPROVED_AT,
    expiresAt: EXPIRES_AT,
  };
  for (const body of [
    "not-object",
    { ...valid, envelope: null },
    { ...valid, sourceDeviceUuid: " " },
    { ...valid, recoveryRequestId: "" },
    { ...valid, createdAt: 42 },
    { ...valid, expiresAt: "not-a-date" },
  ]) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(
      () => getV2RecoveryEnvelopeV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl),
      "malformed recovery envelope",
    );
  }

  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "messaging.e2e.devices.not_allowed", error: "no" }, 409),
  );
  await assert.rejects(
    () => getV2RecoveryEnvelopeV2({ keyEpochId: EPOCH, deviceUuid: DEVICE }, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 409);
      assert.equal(error.code, "messaging.e2e.devices.not_allowed");
      return true;
    },
  );
});

test("postV2RecoveryEnvelopeV2 encodes path segments", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ recoveryRequestId: RECOVERY_ID, expiresAt: EXPIRES_AT }),
  );

  await postV2RecoveryEnvelopeV2(
    {
      keyEpochId: "epoch/one",
      deviceUuid: " device two ",
      envelope: {},
      trustedDeviceApprovalToken: null,
    },
    fetchImpl,
  );

  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/epochs/${encodeURIComponent("epoch/one")}` +
      `/devices/${encodeURIComponent("device two")}/recover-key`,
  );
});

test("postV2RecoveryEnvelopeV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.recover.failed", error: "boom" }, 409),
  );

  await assert.rejects(
    () =>
      postV2RecoveryEnvelopeV2(
        { keyEpochId: EPOCH, deviceUuid: DEVICE, envelope: {}, trustedDeviceApprovalToken: null },
        fetchImpl,
      ),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 409);
      assert.equal(error.code, "test.recover.failed");
      return true;
    },
  );
});

test("postV2RecoveryEnvelopeV2 rejects malformed responses and propagates transport failures", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: "x" },
    { label: "missing expiresAt", body: { recoveryRequestId: RECOVERY_ID } },
    { label: "blank recoveryRequestId", body: { recoveryRequestId: " ", expiresAt: EXPIRES_AT } },
    { label: "blank expiresAt", body: { recoveryRequestId: RECOVERY_ID, expiresAt: "" } },
    { label: "wrong type", body: { recoveryRequestId: 5, expiresAt: EXPIRES_AT } },
    { label: "extra field", body: { recoveryRequestId: RECOVERY_ID, expiresAt: EXPIRES_AT, x: 1 } },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(
      () =>
        postV2RecoveryEnvelopeV2(
          { keyEpochId: EPOCH, deviceUuid: DEVICE, envelope: {}, trustedDeviceApprovalToken: null },
          fetchImpl,
        ),
      label,
    );
  }

  const failure = new Error("offline");
  const rejecting: E2eV2Fetch = () => Promise.reject(failure);
  await assert.rejects(
    () =>
      postV2RecoveryEnvelopeV2(
        { keyEpochId: EPOCH, deviceUuid: DEVICE, envelope: {}, trustedDeviceApprovalToken: null },
        rejecting,
      ),
    (error: unknown) => error === failure,
  );
});
