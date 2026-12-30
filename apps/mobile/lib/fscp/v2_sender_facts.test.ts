import { describe, expect, it } from "vitest";

import type { V2ActiveDevices } from "./v2_approve_api";
import {
  createV2SenderFactsResolver,
  type V2SenderFacts,
} from "./v2_sender_facts";

const OWNER = "11111111-1111-4111-8111-111111111111";
const SENDER = "22222222-2222-4222-8222-222222222222";
const OTHER_SENDER = "44444444-4444-4444-8444-444444444444";
const SENDER_DEVICE = "33333333-3333-4333-8333-333333333333";
const OTHER_DEVICE = "55555555-5555-4555-8555-555555555555";

const SOLID: V2SenderFacts = { senderDeviceStatus: "active", senderEpochCurrent: true };
const UNKNOWN: V2SenderFacts = { senderDeviceStatus: "unknown", senderEpochCurrent: false };

const SENDER_DEVICES: V2ActiveDevices = {
  ok: true,
  primaryKeyEpochId: "epoch-1",
  devices: [{ deviceUuid: SENDER_DEVICE, deviceKeyId: "key-sender" }],
};

const OTHER_DEVICES: V2ActiveDevices = {
  ok: true,
  primaryKeyEpochId: "epoch-1",
  devices: [{ deviceUuid: OTHER_DEVICE, deviceKeyId: "key-other" }],
};

const UNAVAILABLE: V2ActiveDevices = { ok: false, status: 503, code: null };

type DeviceRead = (userUuid: string) => Promise<V2ActiveDevices>;

type ResolverHarness = Readonly<{
  resolver: ReturnType<typeof createV2SenderFactsResolver>;
  calls: string[];
}>;

/** Build the resolver over a recording registry read and an optional clock/TTL. */
function resolverOf(options: {
  read: DeviceRead;
  nowMs?: () => number;
  ttlMs?: number;
}): ResolverHarness {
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

function deferred<T>(): Readonly<{ promise: Promise<T>; resolve: (value: T) => void }> {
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

    await expect(
      resolver.resolve(` ${OWNER.toUpperCase()} `, OWNER, ` ${SENDER_DEVICE.toUpperCase()} `),
    ).resolves.toEqual(SOLID);

    expect(calls).toHaveLength(0);
  });

  it("reports an active, current device that is in the sender's registry", async () => {
    const { resolver, calls } = resolverOf({ read: async () => SENDER_DEVICES });

    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(SOLID);

    expect(calls).toEqual([SENDER]);
  });

  it("reports an unknown, non-current device that is absent from the registry", async () => {
    const { resolver } = resolverOf({ read: async () => OTHER_DEVICES });

    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(UNKNOWN);
  });

  it("falls open to solid facts on a non-ok registry response", async () => {
    const { resolver } = resolverOf({ read: async () => UNAVAILABLE });

    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(SOLID);
  });

  it("falls open to solid facts when the registry read rejects", async () => {
    const { resolver } = resolverOf({
      read: () => Promise.reject(new Error("network down")),
    });

    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(SOLID);
  });

  it("falls open to solid facts when the registry read throws synchronously", async () => {
    const { resolver } = resolverOf({
      read: () => {
        throw new Error("registry exploded");
      },
    });

    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(SOLID);
  });

  it("serves the second resolve of the same sender from the cache", async () => {
    const { resolver, calls } = resolverOf({ read: async () => SENDER_DEVICES });

    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);

    expect(calls).toHaveLength(1);
  });

  it("reuses the cached read until the ttl expires and refetches afterwards", async () => {
    let now = 1_000;
    const { resolver, calls } = resolverOf({
      read: async () => SENDER_DEVICES,
      nowMs: () => now,
      ttlMs: 5_000,
    });

    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    now = 5_999;
    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    expect(calls).toHaveLength(1);

    now = 6_000;
    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    expect(calls).toHaveLength(2);
  });

  it("shares one in-flight read between parallel resolves of the same sender", async () => {
    const response = deferred<V2ActiveDevices>();
    const { resolver, calls } = resolverOf({ read: () => response.promise });

    const first = resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    const second = resolver.resolve(OWNER, SENDER, SENDER_DEVICE);

    expect(calls).toHaveLength(1);

    response.resolve(SENDER_DEVICES);

    await expect(first).resolves.toEqual(SOLID);
    await expect(second).resolves.toEqual(SOLID);
    expect(calls).toHaveLength(1);
  });

  it("normalizes user and device ids for the registry lookup and the cache key", async () => {
    const { resolver, calls } = resolverOf({
      read: async () => ({
        ok: true,
        primaryKeyEpochId: "epoch-1",
        devices: [{ deviceUuid: ` ${SENDER_DEVICE.toUpperCase()} `, deviceKeyId: "key-sender" }],
      }),
    });

    await expect(
      resolver.resolve(` ${OWNER.toUpperCase()} `, `\t${SENDER.toUpperCase()} `, SENDER_DEVICE),
    ).resolves.toEqual(SOLID);
    await expect(resolver.resolve(OWNER, SENDER, ` ${SENDER_DEVICE.toUpperCase()} `)).resolves.toEqual(
      SOLID,
    );

    expect(calls).toHaveLength(1);
  });

  it("reads the registry separately for different sender users", async () => {
    const { resolver, calls } = resolverOf({ read: async () => SENDER_DEVICES });

    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    await resolver.resolve(OWNER, OTHER_SENDER, SENDER_DEVICE);

    expect(calls).toEqual([SENDER, OTHER_SENDER]);
  });

  it("caches a fail-open result instead of reading the registry per message", async () => {
    const { resolver, calls } = resolverOf({
      read: () => Promise.reject(new Error("registry offline")),
    });

    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(SOLID);
    await expect(resolver.resolve(OWNER, SENDER, SENDER_DEVICE)).resolves.toEqual(SOLID);

    expect(calls).toHaveLength(1);
  });

  it.each([0, -5_000])("falls back to the default ttl for a non-positive ttlMs=%i", async (ttlMs) => {
    let now = 1_000;
    const { resolver, calls } = resolverOf({
      read: async () => SENDER_DEVICES,
      nowMs: () => now,
      ttlMs,
    });

    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    now = 60_999;
    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    expect(calls).toHaveLength(1);

    now = 61_000;
    await resolver.resolve(OWNER, SENDER, SENDER_DEVICE);
    expect(calls).toHaveLength(2);
  });
});
