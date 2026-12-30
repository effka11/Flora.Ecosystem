import { describe, expect, it } from "vitest";

import {
  createFscpV2SendRecipients,
  type FscpV2PreKeyLease,
  type FscpV2PreKeyLeaseRequest,
  type FscpV2RecipientDevices,
  type FscpV2RecipientsApi,
  type FscpV2RecipientsBundleReason,
  type FscpV2RecipientsParams,
} from "./v2_send_recipients";

const RECIPIENT = "recipient-user";
const SENDER = "sender-user";
const SENDER_DEVICE = "sender-device";
const SENDER_EPOCH = "sender-epoch";
const RECIPIENT_EPOCH = "recipient-epoch";
const DEVICE_A = "recipient-device-a";
const DEVICE_B = "recipient-device-b";
const DEVICE_KEY_A = "recipient-key-a";
const DEVICE_KEY_B = "recipient-key-b";
const FUTURE = "2030-01-01T00:00:00.000Z";

const BASE_PARAMS: FscpV2RecipientsParams = {
  newIdempotencyKey: () => "idempotency-key",
  recipientUserUuid: RECIPIENT,
  senderDeviceUuid: SENDER_DEVICE,
  senderKeyEpochId: SENDER_EPOCH,
  senderUserUuid: SENDER,
};

const DEVICE_LIST = [
  { deviceKeyId: DEVICE_KEY_A, deviceUuid: DEVICE_A },
  { deviceKeyId: DEVICE_KEY_B, deviceUuid: DEVICE_B },
] as const;

const DEFAULT_DEVICES: FscpV2RecipientDevices = {
  devices: DEVICE_LIST,
  ok: true,
  primaryKeyEpochId: RECIPIENT_EPOCH,
};

/** A §3.2 bundle the default lease handler returns for the requested target. */
function bundleFor(
  deviceUuid: string,
  deviceKeyId: string,
  overrides: Readonly<Record<string, unknown>> = {},
): Record<string, unknown> {
  return {
    deviceKeyId,
    deviceUuid,
    keyEpochId: RECIPIENT_EPOCH,
    oneTimePreKeys: [],
    userUuid: RECIPIENT,
    version: 2,
    ...overrides,
  };
}

type LeaseSuccess = Extract<FscpV2PreKeyLease, { ok: true }>;

/** A lease answer the sender device owns, with a valid bundle for the requested target. */
function leasedFor(
  request: FscpV2PreKeyLeaseRequest,
  overrides: Readonly<{
    deviceKeyBundle?: Record<string, unknown>;
    lease?: Partial<LeaseSuccess["lease"]>;
  }> = {},
): LeaseSuccess {
  const deviceKeyBundle =
    overrides.deviceKeyBundle ??
    bundleFor(request.recipientDeviceUuid, request.recipientDeviceKeyId);
  return {
    ok: true,
    deviceKeyBundle,
    lease: {
      leaseId: `lease-${request.recipientDeviceUuid}`,
      reservedByDeviceUuid: request.deviceUuid,
      expiresAt: FUTURE,
      preKeyId: `pre-key-${request.recipientDeviceUuid}`,
      ...overrides.lease,
    },
  };
}

type LeaseResult = Awaited<ReturnType<FscpV2RecipientsApi["leasePreKey"]>>;

/** Records call order across the port, so the choreography is asserted as one sequence. */
class FakeRecipientsApi {
  readonly order: string[] = [];
  readonly devicesCalls: string[] = [];
  readonly leaseCalls: FscpV2PreKeyLeaseRequest[] = [];

  devices: FscpV2RecipientDevices = DEFAULT_DEVICES;
  leaseHandler: (request: FscpV2PreKeyLeaseRequest) => Promise<LeaseResult> = (request) =>
    Promise.resolve(leasedFor(request));

  getUserDevices(userUuid: string): Promise<FscpV2RecipientDevices> {
    this.order.push("getUserDevices");
    this.devicesCalls.push(userUuid);
    return Promise.resolve(this.devices);
  }

  leasePreKey(request: FscpV2PreKeyLeaseRequest): Promise<LeaseResult> {
    this.order.push("leasePreKey");
    this.leaseCalls.push(request);
    return this.leaseHandler(request);
  }
}

function setup(): {
  api: FakeRecipientsApi;
  recipients: ReturnType<typeof createFscpV2SendRecipients>;
} {
  const api = new FakeRecipientsApi();
  return { api, recipients: createFscpV2SendRecipients(api) };
}

function deepFreeze(value: unknown): void {
  if (typeof value !== "object" || value === null) {
    return;
  }
  for (const nested of Object.values(value as Record<string, unknown>)) {
    deepFreeze(nested);
  }
  Object.freeze(value);
}

describe("the v2 send-recipient preparer", () => {
  it("leases each device once and prepares verified plans in device order", async () => {
    const { api, recipients } = setup();
    let issued = 0;
    api.devices = {
      devices: [
        { deviceKeyId: "  RECIPIENT-KEY-A  ", deviceUuid: " Recipient-Device-A " },
        { deviceKeyId: DEVICE_KEY_B, deviceUuid: DEVICE_B },
      ],
      ok: true,
      primaryKeyEpochId: " RECIPIENT-EPOCH ",
    };

    const outcome = await recipients.prepare({
      newIdempotencyKey: () => {
        issued += 1;
        return `idempotency-${issued}`;
      },
      recipientUserUuid: "  RECIPIENT-USER  ",
      senderDeviceUuid: " SENDER-DEVICE ",
      senderKeyEpochId: " Sender-Epoch ",
      senderUserUuid: " Sender-User ",
    });

    expect(outcome).toEqual({
      kind: "prepared",
      keyEpochId: RECIPIENT_EPOCH,
      plans: [
        {
          bundleJson: JSON.stringify(bundleFor(DEVICE_A, DEVICE_KEY_A)),
          deviceKeyId: DEVICE_KEY_A,
          deviceUuid: DEVICE_A,
          oneTimePreKeyId: `pre-key-${DEVICE_A}`,
          userUuid: RECIPIENT,
        },
        {
          bundleJson: JSON.stringify(bundleFor(DEVICE_B, DEVICE_KEY_B)),
          deviceKeyId: DEVICE_KEY_B,
          deviceUuid: DEVICE_B,
          oneTimePreKeyId: `pre-key-${DEVICE_B}`,
          userUuid: RECIPIENT,
        },
      ],
      receiverDevices: [
        { deviceKeyId: DEVICE_KEY_A, deviceUuid: DEVICE_A, userUuid: RECIPIENT },
        { deviceKeyId: DEVICE_KEY_B, deviceUuid: DEVICE_B, userUuid: RECIPIENT },
      ],
    });
    expect(api.devicesCalls).toEqual([RECIPIENT]);
    expect(api.order).toEqual(["getUserDevices", "leasePreKey", "leasePreKey"]);
    expect(api.leaseCalls).toEqual([
      {
        deviceUuid: SENDER_DEVICE,
        idempotencyKey: "idempotency-1",
        keyEpochId: SENDER_EPOCH,
        recipientDeviceKeyId: DEVICE_KEY_A,
        recipientDeviceUuid: DEVICE_A,
        recipientUserUuid: RECIPIENT,
      },
      {
        deviceUuid: SENDER_DEVICE,
        idempotencyKey: "idempotency-2",
        keyEpochId: SENDER_EPOCH,
        recipientDeviceKeyId: DEVICE_KEY_B,
        recipientDeviceUuid: DEVICE_B,
        recipientUserUuid: RECIPIENT,
      },
    ]);
    expect(issued).toBe(2);
  });

  it("calls the idempotency factory exactly once per device with distinct keys", async () => {
    const { api, recipients } = setup();
    const keys: string[] = [];

    const outcome = await recipients.prepare({
      ...BASE_PARAMS,
      newIdempotencyKey: () => {
        const key = `fresh-${keys.length + 1}`;
        keys.push(key);
        return key;
      },
    });

    expect(outcome.kind).toBe("prepared");
    expect(keys).toEqual(["fresh-1", "fresh-2"]);
    expect(api.leaseCalls.map((call) => call.idempotencyKey)).toEqual(["fresh-1", "fresh-2"]);
    expect(new Set(api.leaseCalls.map((call) => call.idempotencyKey)).size).toBe(2);
  });

  it("refuses a recipient without a primary epoch or devices before any lease", async () => {
    const cases: readonly FscpV2RecipientDevices[] = [
      { devices: DEVICE_LIST, ok: true, primaryKeyEpochId: null },
      { devices: DEVICE_LIST, ok: true, primaryKeyEpochId: "   " },
      { devices: [], ok: true, primaryKeyEpochId: RECIPIENT_EPOCH },
    ];

    for (const devices of cases) {
      const { api, recipients } = setup();
      api.devices = devices;

      const outcome = await recipients.prepare(BASE_PARAMS);

      expect(outcome).toEqual({ kind: "bundle", reason: "no-devices" });
      expect(api.devicesCalls).toEqual([RECIPIENT]);
      expect(api.leaseCalls).toHaveLength(0);
    }
  });

  it("surfaces a device-list refusal as rejected at the devices stage", async () => {
    const { api, recipients } = setup();
    api.devices = { code: "messaging.e2e.devices.unavailable", ok: false, status: 503 };

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome).toEqual({
      kind: "rejected",
      stage: "devices",
      status: 503,
      code: "messaging.e2e.devices.unavailable",
    });
    expect(api.devicesCalls).toEqual([RECIPIENT]);
    expect(api.leaseCalls).toHaveLength(0);
  });

  it("refuses a device entry without ids before leasing it", async () => {
    const { api, recipients } = setup();
    api.devices = {
      devices: [{ deviceKeyId: "   ", deviceUuid: DEVICE_A }],
      ok: true,
      primaryKeyEpochId: RECIPIENT_EPOCH,
    };

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "bundle", reason: "device" });
    expect(api.leaseCalls).toHaveLength(0);
  });

  it("stops on the first lease refusal and returns no plans", async () => {
    const { api, recipients } = setup();
    api.leaseHandler = () => Promise.resolve({ code: null, ok: false, status: 409 });

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "rejected", stage: "lease", status: 409, code: null });
    expect(api.leaseCalls).toHaveLength(1);
  });

  it("refuses a lease reserved by another device", async () => {
    const { api, recipients } = setup();
    api.leaseHandler = (request) =>
      Promise.resolve(leasedFor(request, { lease: { reservedByDeviceUuid: "other-device" } }));

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "bundle", reason: "lease-owner" });
  });

  it("accepts the lease owner in any case and whitespace", async () => {
    const { api, recipients } = setup();
    api.leaseHandler = (request) =>
      Promise.resolve(
        leasedFor(request, { lease: { reservedByDeviceUuid: "  SENDER-DEVICE  " } }),
      );

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome.kind).toBe("prepared");
  });

  it("refuses an expired lease, treating the expiry instant itself as expired", async () => {
    const { api, recipients } = setup();
    const now = Date.parse("2026-12-07T10:00:00.000Z");
    api.leaseHandler = (request) =>
      Promise.resolve(leasedFor(request, { lease: { expiresAt: new Date(now).toISOString() } }));

    const outcome = await recipients.prepare({ ...BASE_PARAMS, now: () => now });

    expect(outcome).toEqual({ kind: "bundle", reason: "lease-expired" });
  });

  it("refuses a lease without a one-time pre-key id", async () => {
    const { api, recipients } = setup();
    api.leaseHandler = (request) =>
      Promise.resolve(leasedFor(request, { lease: { preKeyId: "   " } }));

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "bundle", reason: "pre-key" });
  });

  it("refuses a bundle that is not a JSON object", async () => {
    const { api, recipients } = setup();
    api.leaseHandler = (request) =>
      Promise.resolve(
        leasedFor(request, {
          deviceKeyBundle: [] as unknown as Record<string, unknown>,
        }),
      );

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome).toEqual({ kind: "bundle", reason: "bundle-device" });
  });

  it("refuses a bundle that names another owner, device, key or epoch", async () => {
    const cases: readonly Readonly<{
      overrides: Readonly<Record<string, unknown>>;
      reason: FscpV2RecipientsBundleReason;
    }>[] = [
      { overrides: { userUuid: "other-user" }, reason: "bundle-owner" },
      { overrides: { deviceUuid: "other-device" }, reason: "bundle-device" },
      { overrides: { deviceKeyId: "other-key" }, reason: "bundle-device-key" },
      { overrides: { keyEpochId: "other-epoch" }, reason: "bundle-epoch" },
    ];

    for (const testCase of cases) {
      const { api, recipients } = setup();
      api.leaseHandler = (request) =>
        Promise.resolve(
          leasedFor(request, {
            deviceKeyBundle: bundleFor(
              request.recipientDeviceUuid,
              request.recipientDeviceKeyId,
              testCase.overrides,
            ),
          }),
        );

      const outcome = await recipients.prepare(BASE_PARAMS);

      expect(outcome).toEqual({ kind: "bundle", reason: testCase.reason });
    }
  });

  it("refuses blank params before any port or factory call", async () => {
    const invalid: readonly FscpV2RecipientsParams[] = [
      { ...BASE_PARAMS, recipientUserUuid: "   " },
      { ...BASE_PARAMS, senderUserUuid: "" },
      { ...BASE_PARAMS, senderDeviceUuid: " " },
      { ...BASE_PARAMS, senderKeyEpochId: "" },
    ];

    for (const params of invalid) {
      const { api, recipients } = setup();
      let issued = 0;

      const outcome = await recipients.prepare({
        ...params,
        newIdempotencyKey: () => {
          issued += 1;
          return "unused";
        },
      });

      expect(outcome).toEqual({ kind: "bundle", reason: "params" });
      expect(api.order).toHaveLength(0);
      expect(issued).toBe(0);
    }
  });

  it("leaves the leased bundle untouched", async () => {
    const { api, recipients } = setup();
    const bundle: Record<string, unknown> = {
      deviceKeyId: DEVICE_KEY_A,
      deviceUuid: DEVICE_A,
      keyEpochId: RECIPIENT_EPOCH,
      oneTimePreKeys: [{ keyId: "opk-1" }],
      userUuid: RECIPIENT,
      version: 2,
    };
    deepFreeze(bundle);
    const snapshot = JSON.parse(JSON.stringify(bundle)) as Record<string, unknown>;
    api.devices = {
      devices: [{ deviceKeyId: DEVICE_KEY_A, deviceUuid: DEVICE_A }],
      ok: true,
      primaryKeyEpochId: RECIPIENT_EPOCH,
    };
    api.leaseHandler = (request) =>
      Promise.resolve(leasedFor(request, { deviceKeyBundle: bundle }));

    const outcome = await recipients.prepare(BASE_PARAMS);

    expect(outcome.kind).toBe("prepared");
    expect(bundle).toEqual(snapshot);
    if (outcome.kind === "prepared") {
      expect(outcome.plans[0]?.bundleJson).toBe(JSON.stringify(snapshot));
    }
  });
});
