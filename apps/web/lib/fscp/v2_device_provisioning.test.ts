import assert from "node:assert/strict";
import test from "node:test";
import type { MsgE2EState } from "@/lib/messaging_api";
import type { V2BootstrapSubmitResult } from "./v2_bootstrap_gate.js";
import type { V2ProvisioningCoreResult } from "./v2_device_provisioning_core.js";
import {
  createV2WebProvisioningRuntime,
  type V2WebProvisioningRuntimeDeps,
} from "./v2_device_provisioning.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const EPOCH = "22222222-2222-4222-8222-222222222222";
const PENDING: V2ProvisioningCoreResult = {
  kind: "pending",
  keyEpochId: EPOCH,
  consent: "registered",
};

type State = MsgE2EState["state"];

function runtime(
  state: State | (() => Promise<never>),
  core: V2ProvisioningCoreResult = { kind: "active" },
  overrides: Partial<V2WebProvisioningRuntimeDeps> = {},
) {
  const events: Array<{ owner: string; event: string }> = [];
  const created = createV2WebProvisioningRuntime({
    readState: async () => {
      if (typeof state === "function") return state();
      return { state };
    },
    provisionOnce: async () => core,
    bootstrapInitial: async (): Promise<V2BootstrapSubmitResult> => ({
      status: "bootstrapped",
      newKeyEpochId: EPOCH,
    }),
    getAccountPassword: () => "account-password",
    hasLocalMaterial: async () => false,
    peekStepUpToken: () => "token",
    emit: (owner, event) => events.push({ owner, event }),
    ...overrides,
  });
  return { ...created, events };
}

test("blank owner fails params without reading state", async () => {
  let reads = 0;
  const r = runtime("active", { kind: "active" }, {
    readState: async () => {
      reads += 1;
      return { state: "active" };
    },
  });
  assert.deepEqual(await r.provisionV2DeviceForOwner("   "), {
    kind: "failed",
    stage: "params",
    code: null,
  });
  assert.equal(reads, 0);
});

test("account FSM states outside the v2 lifecycle map to wait, frozen and unsupported", async () => {
  assert.deepEqual(await runtime("recovering").provisionV2DeviceForOwner(OWNER), {
    kind: "wait",
  });
  assert.deepEqual(await runtime("rotating").provisionV2DeviceForOwner(OWNER), {
    kind: "wait",
  });
  assert.deepEqual(await runtime("frozen").provisionV2DeviceForOwner(OWNER), {
    kind: "frozen",
  });
});

test("locked always needs account recovery even with local material", async () => {
  for (const hasLocal of [false, true]) {
    let coreCalls = 0;
    const r = runtime("locked", { kind: "active" }, {
      hasLocalMaterial: async () => hasLocal,
      provisionOnce: async () => {
        coreCalls += 1;
        return { kind: "active" };
      },
    });
    assert.deepEqual(await r.provisionV2DeviceForOwner(OWNER), {
      kind: "recovery-required",
    });
    assert.equal(coreCalls, 0);
  }
});

test("active_new_epoch runs the provisioning core; no v2 primary epoch needs recovery", async () => {
  const active = runtime("active_new_epoch", { kind: "active" });
  assert.deepEqual(await active.provisionV2DeviceForOwner(OWNER), { kind: "active" });

  const noEpoch = runtime("active_new_epoch", { kind: "needs-bootstrap" });
  assert.deepEqual(await noEpoch.provisionV2DeviceForOwner(OWNER), {
    kind: "recovery-required",
  });
});

test("a core password-required outcome surfaces its purpose", async () => {
  const r = runtime("active", { kind: "password-required", purpose: "restore" });
  assert.deepEqual(await r.provisionV2DeviceForOwner(OWNER), {
    kind: "password-required",
    purpose: "restore",
  });
  assert.deepEqual(r.events, []);
});

test("active and pending core outcomes emit their events", async () => {
  const active = runtime("active", { kind: "active" });
  assert.deepEqual(await active.provisionV2DeviceForOwner(OWNER), { kind: "active" });
  assert.deepEqual(active.events, [{ owner: OWNER, event: "active" }]);

  const pending = runtime("active", PENDING);
  assert.deepEqual(await pending.provisionV2DeviceForOwner(OWNER), PENDING);
  assert.deepEqual(pending.events, [{ owner: OWNER, event: "pending" }]);
});

test("needs-bootstrap on not_initialized auto-bootstraps silently with the stored password", async () => {
  let bootstraps = 0;
  let receivedPassword: string | null = null;
  const r = runtime("not_initialized", { kind: "needs-bootstrap" }, {
    getAccountPassword: () => "secret-account-password",
    bootstrapInitial: async (_owner, password) => {
      bootstraps += 1;
      receivedPassword = password;
      return { status: "bootstrapped", newKeyEpochId: EPOCH };
    },
  });
  assert.deepEqual(await r.provisionV2DeviceForOwner(OWNER), { kind: "active" });
  assert.equal(bootstraps, 1);
  assert.equal(receivedPassword, "secret-account-password");
  assert.deepEqual(r.events, [{ owner: OWNER, event: "active" }]);
});

test("not_initialized without a stored password asks for it before bootstrapping", async () => {
  let bootstraps = 0;
  const r = runtime("not_initialized", { kind: "needs-bootstrap" }, {
    getAccountPassword: () => null,
    bootstrapInitial: async () => {
      bootstraps += 1;
      return { status: "bootstrapped", newKeyEpochId: EPOCH };
    },
  });
  assert.deepEqual(await r.provisionV2DeviceForOwner(OWNER), {
    kind: "password-required",
    purpose: "bootstrap",
  });
  assert.equal(bootstraps, 0);
});

test("a rejected silent bootstrap surfaces its code", async () => {
  const r = runtime("not_initialized", { kind: "needs-bootstrap" }, {
    bootstrapInitial: async () => ({ status: "rejected", code: "identityConflict" }),
  });
  assert.deepEqual(await r.provisionV2DeviceForOwner(OWNER), {
    kind: "failed",
    stage: "bootstrap",
    code: "identityConflict",
  });
});

test("needs-bootstrap on active asks for explicit confirmation and reports step-up availability", async () => {
  const withToken = runtime("active", { kind: "needs-bootstrap" });
  assert.deepEqual(await withToken.provisionV2DeviceForOwner(OWNER), {
    kind: "bootstrap-required",
    state: "active",
    requiresStepUp: false,
  });

  const withoutToken = runtime("active", { kind: "needs-bootstrap" }, {
    peekStepUpToken: () => null,
  });
  assert.deepEqual(await withoutToken.provisionV2DeviceForOwner(OWNER), {
    kind: "bootstrap-required",
    state: "active",
    requiresStepUp: true,
  });
});

test("core failures keep their stage and code", async () => {
  const r = runtime("active", { kind: "failed", stage: "enroll", code: "conflict" });
  assert.deepEqual(await r.provisionV2DeviceForOwner(OWNER), {
    kind: "failed",
    stage: "enroll",
    code: "conflict",
  });
});

test("a thrown state read or provisioning call becomes a failed verdict", async () => {
  const state = runtime(async () => {
    throw new Error("offline");
  });
  assert.deepEqual(await state.provisionV2DeviceForOwner(OWNER), {
    kind: "failed",
    stage: "state",
    code: null,
  });

  const core = runtime("active", { kind: "active" }, {
    provisionOnce: async () => {
      throw new Error("boom");
    },
  });
  assert.deepEqual(await core.provisionV2DeviceForOwner(OWNER), {
    kind: "failed",
    stage: "unexpected",
    code: null,
  });
});

test("overlapping calls for the same owner share one in-flight pass", async () => {
  let release: () => void = () => undefined;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  let calls = 0;
  const r = runtime("active", { kind: "active" }, {
    readState: async () => {
      calls += 1;
      await gate;
      return { state: "active" };
    },
  });
  const first = r.provisionV2DeviceForOwner(OWNER);
  const second = r.provisionV2DeviceForOwner(` ${OWNER.toUpperCase()} `);
  assert.equal(first, second);
  release();
  assert.deepEqual(await first, { kind: "active" });
  assert.equal(calls, 1);
});
