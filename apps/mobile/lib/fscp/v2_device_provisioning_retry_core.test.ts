import { describe, expect, it } from "vitest";

import type { V2DeviceProvisioningResult } from "./v2_device_provisioning_core";
import { createV2DeviceProvisioningRunner } from "./v2_device_provisioning_retry_core";

const UNEXPECTED: V2DeviceProvisioningResult = {
  kind: "failed",
  stage: "unexpected",
  code: null,
};

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("createV2DeviceProvisioningRunner", () => {
  it("shares one in-flight attempt per owner across overlapping triggers", async () => {
    const gate = deferred<V2DeviceProvisioningResult>();
    const owners: string[] = [];
    const runner = createV2DeviceProvisioningRunner(async (owner) => {
      owners.push(owner);
      return gate.promise;
    });

    const first = runner.provisionForOwner("owner-1");
    const second = runner.provisionForOwner(" OWNER-1 ");
    const third = runner.retryForOwner("owner-1");

    expect(owners).toEqual(["owner-1"]);
    gate.resolve({ kind: "active" });

    const [a, b, c] = await Promise.all([first, second, third]);
    expect(a).toEqual({ kind: "active" });
    expect(b).toBe(a);
    expect(c).toBe(a);
    expect(owners).toHaveLength(1);
  });

  it("clears the in-flight entry on settle so a later trigger starts a new attempt", async () => {
    let calls = 0;
    const runner = createV2DeviceProvisioningRunner(async () => {
      calls += 1;
      return calls === 1 ? { kind: "pending" } : { kind: "active" };
    });

    await expect(runner.provisionForOwner("owner-1")).resolves.toEqual({ kind: "pending" });
    await expect(runner.retryForOwner("owner-1")).resolves.toEqual({ kind: "active" });
    expect(calls).toBe(2);
  });

  it("keeps different owners independent", async () => {
    const gates = [
      deferred<V2DeviceProvisioningResult>(),
      deferred<V2DeviceProvisioningResult>(),
    ];
    const seen: string[] = [];
    const runner = createV2DeviceProvisioningRunner(async (owner) => {
      seen.push(owner);
      const gate = gates[seen.length - 1]!;
      return gate.promise;
    });

    const first = runner.provisionForOwner("owner-1");
    const second = runner.provisionForOwner("owner-2");
    expect(seen).toEqual(["owner-1", "owner-2"]);

    gates[0]!.resolve({ kind: "pending" });
    gates[1]!.resolve({ kind: "active" });
    await expect(first).resolves.toEqual({ kind: "pending" });
    await expect(second).resolves.toEqual({ kind: "active" });
  });

  it("maps a rejected attempt to failed unexpected for every joined caller", async () => {
    const gate = deferred<V2DeviceProvisioningResult>();
    let calls = 0;
    const runner = createV2DeviceProvisioningRunner(async () => {
      calls += 1;
      return gate.promise;
    });

    const first = runner.provisionForOwner("owner-1");
    const second = runner.retryForOwner("owner-1");
    gate.reject(new Error("transport down"));

    const [a, b] = await Promise.all([first, second]);
    expect(a).toEqual(UNEXPECTED);
    expect(b).toBe(a);
    expect(calls).toBe(1);
  });

  it("clears the in-flight entry after a rejection so retry runs again", async () => {
    let calls = 0;
    const runner = createV2DeviceProvisioningRunner(async () => {
      calls += 1;
      if (calls === 1) throw new Error("transport down");
      return { kind: "active" };
    });

    await expect(runner.retryForOwner("owner-1")).resolves.toEqual(UNEXPECTED);
    await expect(runner.retryForOwner("owner-1")).resolves.toEqual({ kind: "active" });
    expect(calls).toBe(2);
  });

  it("maps a synchronous attempt throw to failed unexpected", async () => {
    const runner = createV2DeviceProvisioningRunner(
      (): Promise<V2DeviceProvisioningResult> => {
        throw new Error("boom");
      },
    );

    await expect(runner.retryForOwner("owner-1")).resolves.toEqual(UNEXPECTED);
  });

  it("does not keep a blank owner in the in-flight map", async () => {
    let calls = 0;
    const runner = createV2DeviceProvisioningRunner(async () => {
      calls += 1;
      return { kind: "failed", stage: "params", code: null };
    });

    await runner.provisionForOwner("   ");
    await runner.provisionForOwner("");
    expect(calls).toBe(2);
  });
});
