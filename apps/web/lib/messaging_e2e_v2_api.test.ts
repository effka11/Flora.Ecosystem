import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@/lib/authorized_fetch";
import {
  getPublishedDeviceBundleV2,
  getUserDevicesV2,
  leasePreKeyV2,
  type E2eV2Fetch,
  type PreKeyLeaseRequestV2,
} from "./messaging_e2e_v2_api.js";

const USER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const RECIPIENT_USER = "44444444-4444-4444-8444-444444444444";
const RECIPIENT_DEVICE = "55555555-5555-4555-8555-555555555555";
const RECIPIENT_KEY = "66666666-6666-4666-8666-666666666666";
const IDEMPOTENCY = "77777777-7777-4777-8777-777777777777";
const PRE_KEY = "88888888-8888-4888-8888-888888888888";
const LEASE = "99999999-9999-4999-8999-999999999999";
const EXPIRES_AT = "2026-01-02T03:14:05.000Z";

const LEASE_REQUEST: PreKeyLeaseRequestV2 = {
  keyEpochId: EPOCH,
  deviceUuid: DEVICE,
  recipientUserUuid: RECIPIENT_USER,
  recipientDeviceUuid: RECIPIENT_DEVICE,
  recipientDeviceKeyId: RECIPIENT_KEY,
  idempotencyKey: IDEMPOTENCY,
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

function validLeaseResponse(): unknown {
  return {
    deviceKeyBundle: { version: 2, deviceKeyId: RECIPIENT_KEY },
    lease: {
      leaseId: LEASE,
      reservedByDeviceUuid: DEVICE,
      expiresAt: EXPIRES_AT,
      preKeyId: PRE_KEY,
    },
  };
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

// ── getUserDevicesV2 ─────────────────────────────────────────────────────────

test("getUserDevicesV2 calls the recipient device route and parses the list", async () => {
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({
      primaryKeyEpochId: EPOCH,
      devices: [{ deviceUuid: RECIPIENT_DEVICE, deviceKeyId: RECIPIENT_KEY }],
    }),
  );

  const result = await getUserDevicesV2(USER, fetchImpl);

  assert.deepEqual(result, {
    primaryKeyEpochId: EPOCH,
    devices: [{ deviceUuid: RECIPIENT_DEVICE, deviceKeyId: RECIPIENT_KEY }],
  });
  assert.equal(calls.length, 1);
  assert.equal(calls[0]?.path, `/api/messaging/e2e/users/${USER}/devices`);
  assert.equal(calls[0]?.method, "GET");
  assert.equal(calls[0]?.body, null);
});

test("getUserDevicesV2 accepts a null primary epoch and an empty device list", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ primaryKeyEpochId: null, devices: [] }),
  );

  const result = await getUserDevicesV2(USER, fetchImpl);

  assert.deepEqual(result, { primaryKeyEpochId: null, devices: [] });
});

test("getUserDevicesV2 encodes the user segment", async () => {
  const raw = "1111/2222 3333";
  const { fetchImpl, calls } = recordingFetch(() =>
    jsonResponse({ primaryKeyEpochId: null, devices: [] }),
  );

  await getUserDevicesV2(raw, fetchImpl);

  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/users/${encodeURIComponent(raw)}/devices`,
  );
});

test("getUserDevicesV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.code", error: "boom" }, 500),
  );

  await assert.rejects(
    () => getUserDevicesV2(USER, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 500);
      assert.equal(error.code, "test.code");
      return true;
    },
  );
});

test("getUserDevicesV2 rejects malformed responses", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: [] },
    { label: "devices not an array", body: { primaryKeyEpochId: null, devices: {} } },
    {
      label: "devices entry not an object",
      body: { primaryKeyEpochId: null, devices: ["x"] },
    },
    {
      label: "empty deviceUuid",
      body: { primaryKeyEpochId: null, devices: [{ deviceUuid: "", deviceKeyId: RECIPIENT_KEY }] },
    },
    {
      label: "non-UUID deviceUuid",
      body: {
        primaryKeyEpochId: null,
        devices: [{ deviceUuid: "not-a-uuid", deviceKeyId: RECIPIENT_KEY }],
      },
    },
    {
      label: "empty deviceKeyId",
      body: { primaryKeyEpochId: null, devices: [{ deviceUuid: RECIPIENT_DEVICE, deviceKeyId: "  " }] },
    },
    {
      label: "non-UUID deviceKeyId",
      body: {
        primaryKeyEpochId: null,
        devices: [{ deviceUuid: RECIPIENT_DEVICE, deviceKeyId: "not-a-uuid" }],
      },
    },
    { label: "primaryKeyEpochId wrong type", body: { primaryKeyEpochId: 5, devices: [] } },
    {
      label: "non-UUID primaryKeyEpochId",
      body: { primaryKeyEpochId: "epoch-1", devices: [] },
    },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(() => getUserDevicesV2(USER, fetchImpl), label);
  }
});

test("getUserDevicesV2 caps the device list at 16 entries and normalizes UUIDs", async () => {
  const makeDevices = (count: number) =>
    Array.from({ length: count }, (_, index) => ({
      deviceUuid: `00000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
      deviceKeyId: `11111111-1111-4111-8111-${String(index + 1).padStart(12, "0")}`,
    }));

  const sixteen = recordingFetch(() =>
    jsonResponse({
      primaryKeyEpochId: ` ${EPOCH.toUpperCase()} `,
      devices: makeDevices(16).map((device) => ({
        deviceUuid: ` ${device.deviceUuid.toUpperCase()} `,
        deviceKeyId: ` ${device.deviceKeyId.toUpperCase()} `,
      })),
    }),
  );
  const result = await getUserDevicesV2(USER, sixteen.fetchImpl);
  assert.equal(result.primaryKeyEpochId, EPOCH);
  assert.equal(result.devices.length, 16);
  assert.deepEqual(result.devices[0], {
    deviceUuid: "00000000-0000-4000-8000-000000000001",
    deviceKeyId: "11111111-1111-4111-8111-000000000001",
  });

  const seventeen = recordingFetch(() =>
    jsonResponse({ primaryKeyEpochId: EPOCH, devices: makeDevices(17) }),
  );
  await expectPlainError(() => getUserDevicesV2(USER, seventeen.fetchImpl), "17 devices");
});

// ── getPublishedDeviceBundleV2 ───────────────────────────────────────────────

test("getPublishedDeviceBundleV2 reads the published bundle route", async () => {
  const bundle = { version: 2, deviceKeyId: RECIPIENT_KEY };
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(bundle));

  const result = await getPublishedDeviceBundleV2(
    {
      userUuid: ` ${RECIPIENT_USER.toUpperCase()} `,
      deviceUuid: ` ${RECIPIENT_DEVICE.toUpperCase()} `,
    },
    fetchImpl,
  );

  assert.deepEqual(result, bundle);
  assert.equal(calls.length, 1);
  assert.equal(
    calls[0]?.path,
    `/api/messaging/e2e/users/${RECIPIENT_USER}/devices/${RECIPIENT_DEVICE}/bundle`,
  );
  assert.equal(calls[0]?.method, "GET");
  assert.equal(calls[0]?.body, null);
});

test("getPublishedDeviceBundleV2 rejects non-UUID ids before any fetch", async () => {
  for (const params of [
    { userUuid: "not-a-uuid", deviceUuid: RECIPIENT_DEVICE },
    { userUuid: RECIPIENT_USER, deviceUuid: "not-a-uuid" },
  ]) {
    const { fetchImpl, calls } = recordingFetch(() => jsonResponse({}));
    await expectPlainError(() => getPublishedDeviceBundleV2(params, fetchImpl), params.userUuid);
    assert.equal(calls.length, 0);
  }
});

test("getPublishedDeviceBundleV2 propagates an HTTP error as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ error: "Device not found" }, 404),
  );

  await assert.rejects(
    () =>
      getPublishedDeviceBundleV2(
        { userUuid: RECIPIENT_USER, deviceUuid: RECIPIENT_DEVICE },
        fetchImpl,
      ),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 404);
      return true;
    },
  );
});

test("getPublishedDeviceBundleV2 rejects a non-object response", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse(["x"]));

  await expectPlainError(
    () =>
      getPublishedDeviceBundleV2(
        { userUuid: RECIPIENT_USER, deviceUuid: RECIPIENT_DEVICE },
        fetchImpl,
      ),
    "non-object",
  );
});

// ── leasePreKeyV2 ────────────────────────────────────────────────────────────

test("leasePreKeyV2 calls the pre-key route with the exact request body", async () => {
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validLeaseResponse()));

  await leasePreKeyV2(LEASE_REQUEST, fetchImpl);

  const call = calls[0];
  assert.ok(call);
  assert.equal(
    call.path,
    `/api/messaging/e2e/epochs/${EPOCH}/devices/${DEVICE}/pre-key`,
  );
  assert.equal(call.method, "POST");
  assert.equal(call.headers["content-type"], "application/json");
  assert.deepEqual(call.body, {
    recipientUserUuid: RECIPIENT_USER,
    recipientDeviceUuid: RECIPIENT_DEVICE,
    recipientDeviceKeyId: RECIPIENT_KEY,
    idempotencyKey: IDEMPOTENCY,
  });
  assert.equal(Object.keys(call.body as Record<string, unknown>).length, 4);
});

test("leasePreKeyV2 parses the bundle and lease descriptor", async () => {
  const { fetchImpl } = recordingFetch(() => jsonResponse(validLeaseResponse()));

  const result = await leasePreKeyV2(LEASE_REQUEST, fetchImpl);

  assert.deepEqual(result, {
    deviceKeyBundle: { version: 2, deviceKeyId: RECIPIENT_KEY },
    lease: {
      leaseId: LEASE,
      reservedByDeviceUuid: DEVICE,
      expiresAt: EXPIRES_AT,
      preKeyId: PRE_KEY,
    },
  });
});

test("leasePreKeyV2 normalizes canonical ids before the call", async () => {
  const request: PreKeyLeaseRequestV2 = {
    keyEpochId: ` ${EPOCH.toUpperCase()} `,
    deviceUuid: ` ${DEVICE.toUpperCase()} `,
    recipientUserUuid: ` ${RECIPIENT_USER.toUpperCase()} `,
    recipientDeviceUuid: ` ${RECIPIENT_DEVICE.toUpperCase()} `,
    recipientDeviceKeyId: ` ${RECIPIENT_KEY.toUpperCase()} `,
    idempotencyKey: ` ${IDEMPOTENCY.toUpperCase()} `,
  };
  const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validLeaseResponse()));

  await leasePreKeyV2(request, fetchImpl);

  assert.equal(calls[0]?.path, `/api/messaging/e2e/epochs/${EPOCH}/devices/${DEVICE}/pre-key`);
  assert.deepEqual(calls[0]?.body, {
    recipientUserUuid: RECIPIENT_USER,
    recipientDeviceUuid: RECIPIENT_DEVICE,
    recipientDeviceKeyId: RECIPIENT_KEY,
    idempotencyKey: IDEMPOTENCY,
  });
});

test("leasePreKeyV2 rejects non-UUID request ids before any fetch", async () => {
  const badFields: ReadonlyArray<keyof PreKeyLeaseRequestV2> = [
    "keyEpochId",
    "deviceUuid",
    "recipientUserUuid",
    "recipientDeviceUuid",
    "recipientDeviceKeyId",
    "idempotencyKey",
  ];
  for (const field of badFields) {
    const { fetchImpl, calls } = recordingFetch(() => jsonResponse(validLeaseResponse()));
    const request: PreKeyLeaseRequestV2 = { ...LEASE_REQUEST, [field]: "not-a-uuid" };
    await expectPlainError(() => leasePreKeyV2(request, fetchImpl), `bad ${field}`);
    assert.equal(calls.length, 0, `${field}: no lease request is sent`);
  }
});

test("leasePreKeyV2 propagates a 409 lease rejection as an ApiRequestError", async () => {
  const { fetchImpl } = recordingFetch(() =>
    jsonResponse({ code: "test.lease.invalid", error: "rejected" }, 409),
  );

  await assert.rejects(
    () => leasePreKeyV2(LEASE_REQUEST, fetchImpl),
    (error: unknown) => {
      assert.ok(error instanceof ApiRequestError);
      assert.equal(error.status, 409);
      assert.equal(error.code, "test.lease.invalid");
      return true;
    },
  );
});

test("leasePreKeyV2 rejects malformed responses", async () => {
  const cases: ReadonlyArray<Readonly<{ label: string; body: unknown }>> = [
    { label: "non-object", body: "x" },
    { label: "deviceKeyBundle not an object", body: { deviceKeyBundle: [], lease: {} } },
    {
      label: "lease not an object",
      body: { deviceKeyBundle: {}, lease: "x" },
    },
    {
      label: "lease missing preKeyId",
      body: {
        deviceKeyBundle: {},
        lease: { leaseId: LEASE, reservedByDeviceUuid: DEVICE, expiresAt: EXPIRES_AT },
      },
    },
    {
      label: "lease with empty leaseId",
      body: {
        deviceKeyBundle: {},
        lease: {
          leaseId: " ",
          reservedByDeviceUuid: DEVICE,
          expiresAt: EXPIRES_AT,
          preKeyId: PRE_KEY,
        },
      },
    },
  ];

  for (const { label, body } of cases) {
    const { fetchImpl } = recordingFetch(() => jsonResponse(body));
    await expectPlainError(() => leasePreKeyV2(LEASE_REQUEST, fetchImpl), label);
  }
});
