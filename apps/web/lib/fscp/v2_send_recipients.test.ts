import assert from "node:assert/strict";
import test from "node:test";
import { ApiRequestError } from "@flora/client-core/api";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
} from "@flora/client-core/fscp/v2";
import {
  type PreKeyLeaseRequestV2,
  type PreKeyLeaseResponseV2,
  type UserDevicesV2,
  USER_DEVICES_V2_MAX_ACTIVE,
} from "../messaging_e2e_v2_api.js";
import type { FscpV2SendRecipientPlan } from "./v2_send.js";
import {
  prepareV2SendRecipients,
  type FscpV2RecipientsApi,
  type PreparedV2SendRecipients,
} from "./v2_send_recipients.js";

const SENDER_USER = "11111111-1111-4111-8111-111111111111";
const SENDER_DEVICE = "22222222-2222-4222-8222-222222222222";
const SENDER_EPOCH = "00000000-0000-4000-8000-0000000000aa";
const RECIPIENT_USER = "33333333-3333-4333-8333-333333333333";
const RECIPIENT_DEVICE_A = "44444444-4444-4444-8444-444444444444";
const RECIPIENT_DEVICE_B = "55555555-5555-4555-8555-555555555555";
const RECIPIENT_KEY_A = "66666666-6666-4666-8666-666666666661";
const RECIPIENT_KEY_B = "66666666-6666-4666-8666-666666666662";
const OTHER_USER = "77777777-7777-4777-8777-777777777777";
const OTHER_DEVICE = "88888888-8888-4888-8888-888888888888";
const OTHER_KEY = "99999999-9999-4999-8999-999999999991";
const OTHER_EPOCH = "99999999-9999-4999-8999-999999999992";

const EPOCH = "00000000-0000-4000-8000-000000000001";
const LEASE = "00000000-0000-4000-8000-000000000002";
const PRE_KEY = "00000000-0000-4000-8000-000000000003";
const FUTURE = "2999-01-01T00:00:00.000Z";
const PAST = "2000-01-01T00:00:00.000Z";
const IDEM_1 = "00000000-0000-4000-8000-000000000101";
const IDEM_2 = "00000000-0000-4000-8000-000000000102";

type PrepareParams = Parameters<typeof prepareV2SendRecipients>[0];

function prepareParams(overrides: Partial<PrepareParams> = {}): PrepareParams {
  return {
    recipientUserUuid: RECIPIENT_USER,
    senderUserUuid: SENDER_USER,
    senderDeviceUuid: SENDER_DEVICE,
    senderKeyEpochId: SENDER_EPOCH,
    ...overrides,
  };
}

function isBundleError(error: unknown): boolean {
  assert.ok(error instanceof FscpV2FacadeError);
  assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.bundle);
  return true;
}

/** Fake endpoints that record every call, so order and exact requests can be asserted. */
function makeApi(config: Readonly<{
  devices: UserDevicesV2 | (() => Promise<UserDevicesV2>);
  lease: (request: PreKeyLeaseRequestV2) => Promise<PreKeyLeaseResponseV2>;
  publishedBundle?: (params: {
    userUuid: string;
    deviceUuid: string;
  }) => Promise<Record<string, unknown>>;
}>): Readonly<{
  api: FscpV2RecipientsApi;
  deviceCalls: string[];
  leaseCalls: PreKeyLeaseRequestV2[];
  bundleCalls: Array<{ userUuid: string; deviceUuid: string }>;
}> {
  const deviceCalls: string[] = [];
  const leaseCalls: PreKeyLeaseRequestV2[] = [];
  const bundleCalls: Array<{ userUuid: string; deviceUuid: string }> = [];
  const api: FscpV2RecipientsApi = {
    getUserDevicesV2: async (userUuid: string) => {
      deviceCalls.push(userUuid);
      return typeof config.devices === "function" ? config.devices() : config.devices;
    },
    leasePreKeyV2: async (request: PreKeyLeaseRequestV2) => {
      leaseCalls.push(request);
      return config.lease(request);
    },
    ...(config.publishedBundle === undefined
      ? {}
      : {
          getPublishedDeviceBundleV2: async (params: {
            userUuid: string;
            deviceUuid: string;
          }) => {
            bundleCalls.push(params);
            return config.publishedBundle!(params);
          },
        }),
  };
  return { api, deviceCalls, leaseCalls, bundleCalls };
}

/** Answer a lease with a bundle that matches the request, as a faithful server would. */
function matchingLease(request: PreKeyLeaseRequestV2): PreKeyLeaseResponseV2 {
  return {
    deviceKeyBundle: {
      userUuid: request.recipientUserUuid,
      deviceUuid: request.recipientDeviceUuid,
      deviceKeyId: request.recipientDeviceKeyId,
      // The bundle names the recipient epoch; the request path names the sender one.
      keyEpochId: EPOCH,
    },
    lease: {
      leaseId: LEASE,
      reservedByDeviceUuid: SENDER_DEVICE,
      expiresAt: FUTURE,
      preKeyId: `${PRE_KEY}-${request.recipientDeviceUuid}`,
    },
  };
}

const TWO_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: EPOCH,
  devices: [
    { deviceUuid: RECIPIENT_DEVICE_A, deviceKeyId: RECIPIENT_KEY_A },
    { deviceUuid: RECIPIENT_DEVICE_B, deviceKeyId: RECIPIENT_KEY_B },
  ],
};

const ONE_DEVICE: UserDevicesV2 = {
  primaryKeyEpochId: EPOCH,
  devices: [{ deviceUuid: RECIPIENT_DEVICE_A, deviceKeyId: RECIPIENT_KEY_A }],
};

// ── success ──────────────────────────────────────────────────────────────────

test("builds one verified plan per device, in order, with unique idempotency keys", async () => {
  let counter = 0;
  const { api, deviceCalls, leaseCalls } = makeApi({
    devices: TWO_DEVICES,
    lease: async (request) => matchingLease(request),
  });

  const result = await prepareV2SendRecipients(
    prepareParams({ newIdempotencyKey: () => (++counter === 1 ? IDEM_1 : IDEM_2) }),
    api,
  );

  assert.deepEqual(deviceCalls, [RECIPIENT_USER]);
  assert.deepEqual(leaseCalls, [
    {
      keyEpochId: SENDER_EPOCH,
      deviceUuid: SENDER_DEVICE,
      recipientUserUuid: RECIPIENT_USER,
      recipientDeviceUuid: RECIPIENT_DEVICE_A,
      recipientDeviceKeyId: RECIPIENT_KEY_A,
      idempotencyKey: IDEM_1,
    },
    {
      keyEpochId: SENDER_EPOCH,
      deviceUuid: SENDER_DEVICE,
      recipientUserUuid: RECIPIENT_USER,
      recipientDeviceUuid: RECIPIENT_DEVICE_B,
      recipientDeviceKeyId: RECIPIENT_KEY_B,
      idempotencyKey: IDEM_2,
    },
  ]);

  const expectedPlans: FscpV2SendRecipientPlan[] = [
    {
      userUuid: RECIPIENT_USER,
      deviceUuid: RECIPIENT_DEVICE_A,
      deviceKeyId: RECIPIENT_KEY_A,
      bundle: {
        userUuid: RECIPIENT_USER,
        deviceUuid: RECIPIENT_DEVICE_A,
        deviceKeyId: RECIPIENT_KEY_A,
        keyEpochId: EPOCH,
      },
      oneTimePreKeyId: `${PRE_KEY}-${RECIPIENT_DEVICE_A}`,
    },
    {
      userUuid: RECIPIENT_USER,
      deviceUuid: RECIPIENT_DEVICE_B,
      deviceKeyId: RECIPIENT_KEY_B,
      bundle: {
        userUuid: RECIPIENT_USER,
        deviceUuid: RECIPIENT_DEVICE_B,
        deviceKeyId: RECIPIENT_KEY_B,
        keyEpochId: EPOCH,
      },
      oneTimePreKeyId: `${PRE_KEY}-${RECIPIENT_DEVICE_B}`,
    },
  ];
  const expected: PreparedV2SendRecipients = {
    plans: expectedPlans,
    receiverDevices: [
      { userUuid: RECIPIENT_USER, deviceUuid: RECIPIENT_DEVICE_A, deviceKeyId: RECIPIENT_KEY_A },
      { userUuid: RECIPIENT_USER, deviceUuid: RECIPIENT_DEVICE_B, deviceKeyId: RECIPIENT_KEY_B },
    ],
    keyEpochId: EPOCH,
  };

  assert.deepEqual(result, expected);
});

test("the default idempotency factory yields one distinct key per device", async () => {
  const { api, leaseCalls } = makeApi({
    devices: TWO_DEVICES,
    lease: async (request) => matchingLease(request),
  });

  await prepareV2SendRecipients(prepareParams(), api);

  const keys = leaseCalls.map((call) => call.idempotencyKey);
  assert.equal(keys.length, 2);
  assert.equal(new Set(keys).size, 2);
  for (const key of keys) assert.ok(key.length > 0);
});

// ── missing recipient state ───────────────────────────────────────────────────

test("aborts with a bundle error when the recipient has no primary epoch", async () => {
  const { api } = makeApi({
    devices: { primaryKeyEpochId: null, devices: ONE_DEVICE.devices },
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});

test("aborts with a bundle error when the recipient has no devices", async () => {
  const { api } = makeApi({
    devices: { primaryKeyEpochId: EPOCH, devices: [] },
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.bundle);
    assert.match(error.message, /no active devices/i);
    return true;
  });
});

// ── lease descriptor trust checks (D55) ──────────────────────────────────────

test("aborts with a bundle error when the lease was reserved by another device", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async (request) => ({
      ...matchingLease(request),
      lease: { ...matchingLease(request).lease, reservedByDeviceUuid: OTHER_DEVICE },
    }),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});

test("aborts with a bundle error when the lease already expired", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async (request) => ({
      ...matchingLease(request),
      lease: { ...matchingLease(request).lease, expiresAt: PAST },
    }),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});

test("aborts with a bundle error when the lease expiry is not a date", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async (request) => ({
      ...matchingLease(request),
      lease: { ...matchingLease(request).lease, expiresAt: "not-a-date" },
    }),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});

// ── bundle trust checks (D55) ────────────────────────────────────────────────

const BUNDLE_MISMATCHES: ReadonlyArray<readonly [label: string, field: string, value: string]> = [
  ["userUuid", "userUuid", OTHER_USER],
  ["deviceUuid", "deviceUuid", OTHER_DEVICE],
  ["deviceKeyId", "deviceKeyId", OTHER_KEY],
  ["keyEpochId", "keyEpochId", OTHER_EPOCH],
];

for (const [label, field, value] of BUNDLE_MISMATCHES) {
  test(`aborts with a bundle error when the leased bundle has a wrong ${label}`, async () => {
    const { api } = makeApi({
      devices: ONE_DEVICE,
      lease: async (request) => {
        const response = matchingLease(request);
        return {
          ...response,
          deviceKeyBundle: { ...response.deviceKeyBundle, [field]: value },
        };
      },
    });

    await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
  });
}

test("aborts with a bundle error when a later device's bundle is swapped", async () => {
  const { api } = makeApi({
    devices: TWO_DEVICES,
    lease: async (request) => {
      const response = matchingLease(request);
      if (request.recipientDeviceUuid !== RECIPIENT_DEVICE_B) return response;
      return {
        ...response,
        deviceKeyBundle: { ...response.deviceKeyBundle, deviceUuid: RECIPIENT_DEVICE_A },
      };
    },
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});

test("aborts with a bundle error when the bundle misses a trust field", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async (request) => {
      const response = matchingLease(request);
      const { deviceKeyId: _omitted, ...rest } = response.deviceKeyBundle;
      return { ...response, deviceKeyBundle: rest };
    },
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});

// ── API errors propagate unchanged ───────────────────────────────────────────

test("propagates a device list failure unchanged", async () => {
  const sentinel = new Error("device list boom");
  const { api } = makeApi({
    devices: () => Promise.reject(sentinel),
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), (error: unknown) => {
    assert.equal(error, sentinel);
    return true;
  });
});

test("propagates a lease failure unchanged", async () => {
  const sentinel = new Error("lease boom");
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async () => {
      throw sentinel;
    },
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), (error: unknown) => {
    assert.equal(error, sentinel);
    return true;
  });
});

// ── device list cap and UUID validation before lease ─────────────────────────

function deviceList(count: number): UserDevicesV2["devices"] {
  return Array.from({ length: count }, (_, index) => ({
    deviceUuid: `00000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
    deviceKeyId: `11111111-1111-4111-8111-${String(index + 1).padStart(12, "0")}`,
  }));
}

test("accepts exactly 16 devices and leases each once", async () => {
  const { api, leaseCalls } = makeApi({
    devices: {
      primaryKeyEpochId: EPOCH,
      devices: deviceList(USER_DEVICES_V2_MAX_ACTIVE),
    },
    lease: async (request) => matchingLease(request),
  });

  const result = await prepareV2SendRecipients(prepareParams(), api);

  assert.equal(result.plans.length, USER_DEVICES_V2_MAX_ACTIVE);
  assert.equal(result.receiverDevices.length, USER_DEVICES_V2_MAX_ACTIVE);
  assert.equal(leaseCalls.length, USER_DEVICES_V2_MAX_ACTIVE);
});

test("aborts with a bundle error before any lease when the device list exceeds 16", async () => {
  const { api, leaseCalls } = makeApi({
    devices: {
      primaryKeyEpochId: EPOCH,
      devices: deviceList(USER_DEVICES_V2_MAX_ACTIVE + 1),
    },
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
  assert.deepEqual(leaseCalls, []);
});

test("aborts with a bundle error before any lease when an injected entry is not a string", async () => {
  const { api, leaseCalls } = makeApi({
    devices: {
      primaryKeyEpochId: EPOCH,
      devices: [{ deviceUuid: 42 as unknown as string, deviceKeyId: RECIPIENT_KEY_A }],
    },
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
  assert.deepEqual(leaseCalls, []);
});

test("aborts before any lease when a later device entry is not a UUID", async () => {
  const { api, leaseCalls } = makeApi({
    devices: {
      primaryKeyEpochId: EPOCH,
      devices: [
        { deviceUuid: RECIPIENT_DEVICE_A, deviceKeyId: RECIPIENT_KEY_A },
        { deviceUuid: "not-a-uuid", deviceKeyId: RECIPIENT_KEY_B },
      ],
    },
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
  assert.deepEqual(leaseCalls, []);
});

test("aborts with a bundle error before the device read when a sender id is not a UUID", async () => {
  const { api, deviceCalls, leaseCalls } = makeApi({
    devices: TWO_DEVICES,
    lease: async (request) => matchingLease(request),
  });

  for (const overrides of [
    { recipientUserUuid: "not-a-uuid" },
    { senderDeviceUuid: "not-a-uuid" },
    { senderKeyEpochId: "not-a-uuid" },
  ]) {
    await assert.rejects(prepareV2SendRecipients(prepareParams(overrides), api), isBundleError);
  }
  assert.deepEqual(deviceCalls, []);
  assert.deepEqual(leaseCalls, []);
});

test("aborts with a bundle error when the recipient primary epoch is not a UUID", async () => {
  const { api, leaseCalls } = makeApi({
    devices: { primaryKeyEpochId: "epoch-1", devices: ONE_DEVICE.devices },
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
  assert.deepEqual(leaseCalls, []);
});

test("aborts with a bundle error before the lease when the idempotency key is not a UUID", async () => {
  const { api, leaseCalls } = makeApi({
    devices: ONE_DEVICE,
    lease: async (request) => matchingLease(request),
  });

  await assert.rejects(
    prepareV2SendRecipients(prepareParams({ newIdempotencyKey: () => "idem-1" }), api),
    isBundleError,
  );
  assert.deepEqual(leaseCalls, []);
});

// ── normalization ────────────────────────────────────────────────────────────

test("normalizes ids case-insensitively and returns canonical lowercase values", async () => {
  const upperDevices: UserDevicesV2 = {
    primaryKeyEpochId: ` ${EPOCH.toUpperCase()} `,
    devices: [
      { deviceUuid: ` ${RECIPIENT_DEVICE_A.toUpperCase()} `, deviceKeyId: ` ${RECIPIENT_KEY_A.toUpperCase()} ` },
    ],
  };
  const { api, deviceCalls, leaseCalls } = makeApi({
    devices: upperDevices,
    lease: async () => ({
      deviceKeyBundle: {
        userUuid: RECIPIENT_USER.toUpperCase(),
        deviceUuid: RECIPIENT_DEVICE_A.toUpperCase(),
        deviceKeyId: RECIPIENT_KEY_A.toUpperCase(),
        keyEpochId: EPOCH.toUpperCase(),
      },
      lease: {
        leaseId: LEASE,
        reservedByDeviceUuid: SENDER_DEVICE.toUpperCase(),
        expiresAt: FUTURE,
        preKeyId: PRE_KEY,
      },
    }),
  });

  const result = await prepareV2SendRecipients(
    prepareParams({
      recipientUserUuid: ` ${RECIPIENT_USER.toUpperCase()} `,
      senderDeviceUuid: ` ${SENDER_DEVICE.toUpperCase()} `,
      senderKeyEpochId: ` ${SENDER_EPOCH.toUpperCase()} `,
    }),
    api,
  );

  assert.deepEqual(deviceCalls, [RECIPIENT_USER]);
  assert.equal(leaseCalls[0]?.keyEpochId, SENDER_EPOCH);
  assert.equal(leaseCalls[0]?.deviceUuid, SENDER_DEVICE);
  assert.equal(leaseCalls[0]?.recipientUserUuid, RECIPIENT_USER);
  assert.equal(leaseCalls[0]?.recipientDeviceUuid, RECIPIENT_DEVICE_A);
  assert.equal(leaseCalls[0]?.recipientDeviceKeyId, RECIPIENT_KEY_A);
  assert.equal(result.keyEpochId, EPOCH);
  assert.equal(result.plans[0]?.userUuid, RECIPIENT_USER);
  assert.equal(result.plans[0]?.deviceUuid, RECIPIENT_DEVICE_A);
  assert.equal(result.plans[0]?.deviceKeyId, RECIPIENT_KEY_A);
  assert.equal(result.receiverDevices[0]?.userUuid, RECIPIENT_USER);
  assert.equal(result.receiverDevices[0]?.deviceUuid, RECIPIENT_DEVICE_A);
});

// ── cached sessions and signed-pre-key fallback ──────────────────────────────

function publishedBundleFor(
  deviceUuid: string,
  deviceKeyId: string,
  overrides: Record<string, unknown> = {},
): Record<string, unknown> {
  return {
    userUuid: RECIPIENT_USER,
    deviceUuid,
    deviceKeyId,
    keyEpochId: EPOCH,
    signedPreKeyId: "00000000-0000-4000-8000-000000000004",
    oneTimePreKeys: [],
    ...overrides,
  };
}

const LEASE_DENIED = new ApiRequestError(
  400,
  "pre-key lease request: отклонён.",
  "messaging.e2e.devices.prekey_lease_request_invalid",
);

test("skips the lease for a device with a cached directed session", async () => {
  const { api, leaseCalls } = makeApi({
    devices: ONE_DEVICE,
    lease: async (request) => matchingLease(request),
  });

  const result = await prepareV2SendRecipients(
    prepareParams({ hasEstablishedSession: (deviceKeyId) => deviceKeyId === RECIPIENT_KEY_A }),
    api,
  );

  assert.deepEqual(leaseCalls, []);
  assert.deepEqual(result.plans, [
    {
      userUuid: RECIPIENT_USER,
      deviceUuid: RECIPIENT_DEVICE_A,
      deviceKeyId: RECIPIENT_KEY_A,
      oneTimePreKeyId: null,
    },
  ]);
  assert.deepEqual(result.receiverDevices, [
    { userUuid: RECIPIENT_USER, deviceUuid: RECIPIENT_DEVICE_A, deviceKeyId: RECIPIENT_KEY_A },
  ]);
});

test("falls back to the published bundle with the signed pre-key when the lease is denied", async () => {
  const bundle = publishedBundleFor(RECIPIENT_DEVICE_A, RECIPIENT_KEY_A);
  const { api, leaseCalls, bundleCalls } = makeApi({
    devices: ONE_DEVICE,
    lease: async () => {
      throw LEASE_DENIED;
    },
    publishedBundle: async () => bundle,
  });

  const result = await prepareV2SendRecipients(prepareParams(), api);

  assert.equal(leaseCalls.length, 1);
  assert.deepEqual(bundleCalls, [
    { userUuid: RECIPIENT_USER, deviceUuid: RECIPIENT_DEVICE_A },
  ]);
  assert.deepEqual(result.plans, [
    {
      userUuid: RECIPIENT_USER,
      deviceUuid: RECIPIENT_DEVICE_A,
      deviceKeyId: RECIPIENT_KEY_A,
      bundle,
      oneTimePreKeyId: null,
    },
  ]);
});

test("falls back on a 429 lease rate limit without a §16 code", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async () => {
      throw new ApiRequestError(429, "too many leases");
    },
    publishedBundle: async () => publishedBundleFor(RECIPIENT_DEVICE_A, RECIPIENT_KEY_A),
  });

  const result = await prepareV2SendRecipients(prepareParams(), api);

  assert.equal(result.plans[0]?.oneTimePreKeyId, null);
  assert.equal(result.plans[0]?.bundle?.deviceUuid, RECIPIENT_DEVICE_A);
});

test("rethrows the lease denial when the published bundle read fails", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async () => {
      throw LEASE_DENIED;
    },
    publishedBundle: async () => {
      throw new Error("bundle read failed");
    },
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), (error: unknown) => {
    assert.equal(error, LEASE_DENIED);
    return true;
  });
});

test("propagates the lease denial unchanged without a fallback bundle reader", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async () => {
      throw LEASE_DENIED;
    },
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), (error: unknown) => {
    assert.equal(error, LEASE_DENIED);
    return true;
  });
});

test("rejects a fallback bundle that names another device with a bundle error", async () => {
  const { api } = makeApi({
    devices: ONE_DEVICE,
    lease: async () => {
      throw LEASE_DENIED;
    },
    publishedBundle: async () =>
      publishedBundleFor(RECIPIENT_DEVICE_A, RECIPIENT_KEY_A, { deviceKeyId: OTHER_KEY }),
  });

  await assert.rejects(prepareV2SendRecipients(prepareParams(), api), isBundleError);
});
