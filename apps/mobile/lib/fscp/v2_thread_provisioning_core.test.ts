import { describe, expect, it } from "vitest";

import type { V2DeviceProvisioningResult } from "./v2_device_provisioning_core";
import {
  createV2ThreadProvisioningRetry,
  createV2ThreadProvisioningRetryGate,
  v2ThreadProvisioningRetryKey,
  V2_THREAD_PROVISIONING_RETRY_COOLDOWN_MS,
  type V2ThreadProvisioningRetryParams,
} from "./v2_thread_provisioning_core";

const BASE_PARAMS: V2ThreadProvisioningRetryParams = {
  ownerUserUuid: "owner-1",
  conversationUuid: "conv-1",
  isGroupChat: false,
  activeDeviceUuid: null,
};

const BASE_GATE_INPUT = {
  ...BASE_PARAMS,
  runtimeAvailable: true,
};

describe("v2ThreadProvisioningRetryKey", () => {
  it("builds a normalized owner+conversation key for an eligible trigger", () => {
    expect(
      v2ThreadProvisioningRetryKey({
        ...BASE_GATE_INPUT,
        ownerUserUuid: "  Owner-1 ",
        conversationUuid: "\tConv-1\n",
      }),
    ).toBe("owner-1|conv-1");
  });

  it("closes group chats, unavailable runtime, blank ids and a known active device", () => {
    expect(v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, isGroupChat: true })).toBeNull();
    expect(v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, runtimeAvailable: false })).toBeNull();
    expect(v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, ownerUserUuid: "  " })).toBeNull();
    expect(v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, ownerUserUuid: null })).toBeNull();
    expect(v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, conversationUuid: "" })).toBeNull();
    expect(
      v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, conversationUuid: undefined }),
    ).toBeNull();
    expect(
      v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, activeDeviceUuid: "device-1" }),
    ).toBeNull();
  });

  it("allows a whitespace-only active device value as unknown", () => {
    expect(v2ThreadProvisioningRetryKey({ ...BASE_GATE_INPUT, activeDeviceUuid: " \t " })).toBe(
      "owner-1|conv-1",
    );
  });
});

describe("createV2ThreadProvisioningRetryGate", () => {
  it("admits one attempt per key and blocks until the cooldown elapses", () => {
    let now = 1_000;
    const gate = createV2ThreadProvisioningRetryGate({
      now: () => now,
      cooldownMs: 100,
    });

    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBe("owner-1|conv-1");
    now = 1_099;
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBeNull();
    now = 1_100;
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBe("owner-1|conv-1");
  });

  it("keeps different owner+conversation keys independent and resets explicitly", () => {
    let now = 5_000;
    const gate = createV2ThreadProvisioningRetryGate({
      now: () => now,
      cooldownMs: 100,
    });

    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBe("owner-1|conv-1");
    expect(gate.tryAcquire({ ...BASE_GATE_INPUT, conversationUuid: "conv-2" })).toBe(
      "owner-1|conv-2",
    );
    expect(gate.tryAcquire({ ...BASE_GATE_INPUT, ownerUserUuid: "owner-2" })).toBe(
      "owner-2|conv-1",
    );
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBeNull();

    gate.reset();
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBe("owner-1|conv-1");
  });

  it("does not record rejected triggers and uses the configured default cooldown", () => {
    let now = 0;
    const gate = createV2ThreadProvisioningRetryGate({ now: () => now });
    expect(gate.tryAcquire({ ...BASE_GATE_INPUT, isGroupChat: true })).toBeNull();
    expect(gate.tryAcquire({ ...BASE_GATE_INPUT, runtimeAvailable: false })).toBeNull();
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBe("owner-1|conv-1");
    now = V2_THREAD_PROVISIONING_RETRY_COOLDOWN_MS - 1;
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBeNull();
    now = V2_THREAD_PROVISIONING_RETRY_COOLDOWN_MS;
    expect(gate.tryAcquire(BASE_GATE_INPUT)).toBe("owner-1|conv-1");
  });
});

describe("createV2ThreadProvisioningRetry", () => {
  it("runs provisioning then re-resolves the active device with the trimmed owner", async () => {
    const events: string[] = [];
    const retry = createV2ThreadProvisioningRetry({
      isAvailable: () => true,
      provision: async (owner) => {
        events.push(`provision:${owner}`);
        return { kind: "active" };
      },
      resolveActiveDeviceUuid: async (owner) => {
        events.push(`resolve:${owner}`);
        return " device-1 ";
      },
    });

    const outcome = await retry.retry({
      ...BASE_PARAMS,
      ownerUserUuid: " Owner-1 ",
      conversationUuid: " Conv-1 ",
    });

    expect(outcome).toEqual({
      kind: "settled",
      result: { kind: "active" },
      activeDeviceUuid: "device-1",
    });
    expect(events).toEqual(["provision:Owner-1", "resolve:Owner-1"]);
  });

  it("coalesces mount/foreground triggers by owner+conversation cooldown", async () => {
    let now = 0;
    let provisionCalls = 0;
    const retry = createV2ThreadProvisioningRetry({
      isAvailable: () => true,
      provision: async () => {
        provisionCalls += 1;
        return { kind: "pending" };
      },
      resolveActiveDeviceUuid: async () => null,
      now: () => now,
      cooldownMs: 1_000,
    });

    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({
      kind: "settled",
      result: { kind: "pending" },
      activeDeviceUuid: null,
    });
    now = 999;
    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({ kind: "skipped" });
    await expect(
      retry.retry({ ...BASE_PARAMS, conversationUuid: "conv-2" }),
    ).resolves.toEqual({
      kind: "settled",
      result: { kind: "pending" },
      activeDeviceUuid: null,
    });
    now = 1_000;
    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({
      kind: "settled",
      result: { kind: "pending" },
      activeDeviceUuid: null,
    });
    expect(provisionCalls).toBe(3);
  });

  it("reset releases the cooldown key", async () => {
    let provisionCalls = 0;
    const retry = createV2ThreadProvisioningRetry({
      isAvailable: () => true,
      provision: async () => {
        provisionCalls += 1;
        return { kind: "pending" };
      },
      resolveActiveDeviceUuid: async () => null,
      now: () => 0,
      cooldownMs: 10_000,
    });

    await retry.retry(BASE_PARAMS);
    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({ kind: "skipped" });
    retry.reset();
    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({
      kind: "settled",
      result: { kind: "pending" },
      activeDeviceUuid: null,
    });
    expect(provisionCalls).toBe(2);
  });

  it("skips unavailable runtime, known active device, group chats and blank ids", async () => {
    let provisionCalls = 0;
    let resolveCalls = 0;
    let available = false;
    const retry = createV2ThreadProvisioningRetry({
      isAvailable: () => available,
      provision: async () => {
        provisionCalls += 1;
        return { kind: "active" };
      },
      resolveActiveDeviceUuid: async () => {
        resolveCalls += 1;
        return null;
      },
      now: () => 0,
      cooldownMs: 0,
    });

    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({ kind: "skipped" });
    available = true;
    await expect(
      retry.retry({ ...BASE_PARAMS, activeDeviceUuid: "device-1" }),
    ).resolves.toEqual({ kind: "skipped" });
    await expect(
      retry.retry({ ...BASE_PARAMS, isGroupChat: true }),
    ).resolves.toEqual({ kind: "skipped" });
    await expect(
      retry.retry({ ...BASE_PARAMS, ownerUserUuid: " " }),
    ).resolves.toEqual({ kind: "skipped" });
    expect(provisionCalls).toBe(0);
    expect(resolveCalls).toBe(0);
  });

  it("maps a rejected provision to failed unexpected and still re-resolves", async () => {
    const events: string[] = [];
    const retry = createV2ThreadProvisioningRetry({
      isAvailable: () => true,
      provision: async () => {
        events.push("provision");
        throw new Error("network down");
      },
      resolveActiveDeviceUuid: async () => {
        events.push("resolve");
        return "device-1";
      },
    });

    await expect(retry.retry(BASE_PARAMS)).resolves.toEqual({
      kind: "settled",
      result: { kind: "failed", stage: "unexpected", code: null },
      activeDeviceUuid: "device-1",
    });
    expect(events).toEqual(["provision", "resolve"]);
  });

  it("never rejects when availability or the active-device probe throws", async () => {
    const availabilityRetry = createV2ThreadProvisioningRetry({
      isAvailable: () => {
        throw new Error("bridge probe failed");
      },
      provision: async () => ({ kind: "active" }),
      resolveActiveDeviceUuid: async () => "device-1",
    });
    await expect(availabilityRetry.retry(BASE_PARAMS)).resolves.toEqual({ kind: "skipped" });

    const probeRetry = createV2ThreadProvisioningRetry({
      isAvailable: () => true,
      provision: async (): Promise<V2DeviceProvisioningResult> => {
        throw new Error("unexpected");
      },
      resolveActiveDeviceUuid: async () => {
        throw new Error("material missing");
      },
    });
    await expect(probeRetry.retry(BASE_PARAMS)).resolves.toEqual({
      kind: "settled",
      result: { kind: "failed", stage: "unexpected", code: null },
      activeDeviceUuid: null,
    });
  });
});
