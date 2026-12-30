import assert from "node:assert/strict";
import { describe, it } from "node:test";
import type { UserDevicesV2 } from "../messaging_e2e_v2_api";
import { createV2SenderFactsResolver, type V2SenderFacts } from "./v2_sender_facts";

const OWNER = "11111111-1111-4111-8111-111111111111";
const SENDER = "22222222-2222-4222-8222-222222222222";
const OTHER_SENDER = "44444444-4444-4444-8444-444444444444";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const OTHER_DEVICE = "55555555-5555-4555-8555-555555555555";

const SOLID: V2SenderFacts = { senderDeviceStatus: "active", senderEpochCurrent: true };
const UNKNOWN: V2SenderFacts = { senderDeviceStatus: "unknown", senderEpochCurrent: false };

const SENDER_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: "epoch-1",
  devices: [{ deviceUuid: SENDER_DEVICE, deviceKeyId: "key-sender" }],
};

const OTHER_DEVICES: UserDevicesV2 = {
  primaryKeyEpochId: "epoch-1",
  devices: [{ deviceUuid: OTHER_DEVICE, deviceKeyId: "key-other" }],
};

type DeviceRead = (userUuid: string) => Promise<UserDevicesV2>;

function resolverOf(options: {
  read: DeviceRead;
  nowMs?: () => number;
  ttlMs?: number;
}) {
  const calls: string[] = [];
  const resolver = createV2SenderFactsResolver({
    getActiveDevices: (userUuid) => {
      calls.push(userUuid);
      return options.read(userUuid);
    },
    ...(options.nowMs !== undefined ? { nowMs: options.nowMs } : {}),
    ...(options.ttlMs !== undefined ? { ttlMs: options.ttlMs } : {}),
  });
  return { resolver, calls };
}

function deferred<T>() {
  let settle: (value: T) => void = () => {};
  const promise = new Promise<T>((resolve) => {
    settle = resolve;
  });
  return { promise, resolve: settle };
}

describe("createV2SenderFactsResolver", () => {
  it("returns solid facts for the owner's own message without reading the registry", async () => {
    const { resolver, calls } = resolverOf({
      read: (userUuid) => {
        throw new Error(`unexpected registry read for ${userUuid}`);
      },
    });

    await assert.deepEqual(
      await resolver.resolve(` ${OWNER.toUpperCase()} `, OWNER, ` ${SENDER_DEVICE.toUpperCase()} `),
      SOLID,
    );
    assert.equal(calls.length, 0);
  });

  it("reports an active, current device that is in the sender's registry", async () => {
    const { resolver, calls } = resolverOf({ read: async () => SENDER_DEVICES });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    assert.deepEqual(calls, [SENDER]);
  });

  it("matches the device id case-insensitively and trims it", async () => {
    const { resolver } = resolverOf({ read: async () => SENDER_DEVICES });

    assert.deepEqual(
      await resolver.resolve(OWNER, SENDER, ` ${SENDER_DEVICE.toUpperCase()} `),
      SOLID,
    );
  });

  it("reports an unknown, non-current device that is absent from the registry", async () => {
    const { resolver } = resolverOf({ read: async () => OTHER_DEVICES });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), UNKNOWN);
  });

  it("falls open to solid facts when the registry read rejects", async () => {
    const { resolver } = resolverOf({
      read: () => Promise.reject(new Error("network down")),
    });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
  });

  it("falls open to solid facts when the registry read throws synchronously", async () => {
    const { resolver } = resolverOf({
      read: () => {
        throw new Error("registry exploded");
      },
    });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
  });

  it("serves the second resolve of the same sender from the cache until the TTL", async () => {
    let now = 1_000;
    const { resolver, calls } = resolverOf({
      read: async () => SENDER_DEVICES,
      nowMs: () => now,
      ttlMs: 50,
    });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    now = 1_040;
    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    assert.deepEqual(calls, [SENDER]);

    now = 1_050;
    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    assert.deepEqual(calls, [SENDER, SENDER]);
  });

  it("caches fail-open reads for the TTL too", async () => {
    let now = 1_000;
    const { resolver, calls } = resolverOf({
      read: () => Promise.reject(new Error("network down")),
      nowMs: () => now,
      ttlMs: 50,
    });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    now = 1_010;
    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    assert.deepEqual(calls, [SENDER]);
  });

  it("shares one in-flight registry read across concurrent resolves", async () => {
    const pending = deferred<UserDevicesV2>();
    const { resolver, calls } = resolverOf({ read: () => pending.promise });

    const first = resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    const second = resolver.resolve(OWNER, SENDER, OTHER_DEVICE);
    pending.resolve(SENDER_DEVICES);

    assert.deepEqual(await first, SOLID);
    assert.deepEqual(await second, UNKNOWN);
    assert.deepEqual(calls, [SENDER]);
  });

  it("keeps a second sender in its own cache entry", async () => {
    const { resolver, calls } = resolverOf({
      read: async (userUuid) => (userUuid === SENDER ? SENDER_DEVICES : OTHER_DEVICES),
    });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    assert.deepEqual(await resolver.resolve(OWNER, OTHER_SENDER, SENDER_DEVICE), UNKNOWN);
    assert.deepEqual(calls, [SENDER, OTHER_SENDER]);
  });

  it("falls back to the default TTL for a non-positive one", async () => {
    let now = 1_000;
    const { resolver, calls } = resolverOf({
      read: async () => SENDER_DEVICES,
      nowMs: () => now,
      ttlMs: 0,
    });

    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    now = 2_000;
    assert.deepEqual(await resolver.resolve(OWNER, SENDER, SENDER_DEVICE), SOLID);
    assert.deepEqual(calls, [SENDER]);
  });
});
