import assert from "node:assert/strict";
import test from "node:test";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2BootstrapOutcome,
} from "@flora/client-core/fscp/v2";
import type { StepUpResult } from "../auth.js";
import type { V2BootstrapParams } from "./v2_bootstrap.js";
import {
  decideV2BootstrapGate,
  probeLocalV2Material,
  submitV2Bootstrap,
  type V2BootstrapGateAction,
  type V2BootstrapGateState,
  type V2BootstrapSubmitDeps,
  type V2BootstrapSubmitInput,
  type V2BootstrapSubmitResult,
  type V2MaterialFacade,
} from "./v2_bootstrap_gate.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const CONFIRMATION = "44444444-4444-4444-8444-444444444444";
const NEW_EPOCH = "00000000-0000-4000-8000-0000000000f1";
const STEP_UP_TOKEN = "step-up-token";
const PASSPHRASE = "bootstrap-passphrase-canary";
const PASSWORD = "account-password-canary";
const TWO_FACTOR_CODE = "123456";
const RECOVERY_SESSION = "66666666-6666-4666-8666-666666666666";

/** The 16 genesis OPK ids {@link sequentialPreKeyIdSource} produces, in pool order. */
function expectedGenesisPreKeyIds(): string[] {
  return Array.from(
    { length: 16 },
    (_, index) => `00000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
  );
}

/** Deterministic genesis OPK id source for the recorded bootstrap calls. */
function sequentialPreKeyIdSource(): () => string {
  let next = 0;
  return () => {
    next += 1;
    return `00000000-0000-4000-8000-${String(next).padStart(12, "0")}`;
  };
}

// ── decision matrix ──────────────────────────────────────────────────────────

const DECISION_MATRIX: ReadonlyArray<
  readonly [state: V2BootstrapGateState, withoutMaterial: V2BootstrapGateAction, withMaterial: V2BootstrapGateAction]
> = [
  ["not_initialized", "bootstrap-new", "bootstrap-new"],
  ["active", "bootstrap-step-up", "none"],
  ["locked", "recovery-required", "none"],
  ["active_new_epoch", "recovery-required", "none"],
  ["recovering", "wait", "wait"],
  ["rotating", "wait", "wait"],
  ["frozen", "frozen", "frozen"],
];

test("maps every account state with and without local material", () => {
  for (const [state, withoutMaterial, withMaterial] of DECISION_MATRIX) {
    assert.equal(decideV2BootstrapGate(state, false), withoutMaterial, state);
    assert.equal(decideV2BootstrapGate(state, true), withMaterial, state);
  }
});

test("a missing account state has no gate action", () => {
  assert.equal(decideV2BootstrapGate(null, false), "none");
  assert.equal(decideV2BootstrapGate(null, true), "none");
  assert.equal(decideV2BootstrapGate(undefined, false), "none");
  assert.equal(decideV2BootstrapGate(undefined, true), "none");
});

// ── material probe ───────────────────────────────────────────────────────────

type ProbeRecord = { calls: string[]; owners: string[] };

function freshProbeRecord(): ProbeRecord {
  return { calls: [], owners: [] };
}

/** A facade-shaped target that logs every call and never creates material. */
function probeTarget(record: ProbeRecord, answer: "bundle" | Error) {
  const facade = {
    deviceBundle: (): Record<string, unknown> => {
      record.calls.push("deviceBundle");
      if (answer instanceof Error) throw answer;
      return { deviceUuid: DEVICE };
    },
    ensureMaterial: (): never => {
      record.calls.push("ensureMaterial");
      throw new Error("the probe must not create material");
    },
    persist: async (): Promise<void> => {
      record.calls.push("persist");
    },
  };
  const getFacade = async (ownerUserUuid: string): Promise<V2MaterialFacade> => {
    record.owners.push(ownerUserUuid);
    return facade;
  };
  return getFacade;
}

test("a present device bundle reports material and only reads", async () => {
  const record = freshProbeRecord();

  const found = await probeLocalV2Material(OWNER, probeTarget(record, "bundle"));

  assert.equal(found, true);
  assert.deepEqual(record.owners, [OWNER]);
  assert.deepEqual(record.calls, ["deviceBundle"]);
});

test("missing device material reports no material", async () => {
  const record = freshProbeRecord();
  const missing = new FscpV2FacadeError(
    "no v2 material",
    FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial,
  );

  const found = await probeLocalV2Material(OWNER, probeTarget(record, missing));

  assert.equal(found, false);
  assert.deepEqual(record.calls, ["deviceBundle"]);
});

test("another facade failure propagates unchanged", async () => {
  const record = freshProbeRecord();
  const failure = new FscpV2FacadeError("store failed", FSCP_V2_FACADE_ERROR_CODES.store);

  await assert.rejects(probeLocalV2Material(OWNER, probeTarget(record, failure)), (error: unknown) => {
    assert.equal(error, failure);
    return true;
  });
});

test("a non-facade failure propagates unchanged", async () => {
  const record = freshProbeRecord();
  const failure = new TypeError("wasm missing");

  await assert.rejects(probeLocalV2Material(OWNER, probeTarget(record, failure)), (error: unknown) => {
    assert.equal(error, failure);
    return true;
  });
});

// ── submit orchestration ─────────────────────────────────────────────────────

type SubmitCalls = {
  order: string[];
  stepUp: Array<readonly [password: string, code: string | undefined]>;
  bootstrap: V2BootstrapParams[];
};

type RecordingOutcomes = Readonly<{
  stepUp?: StepUpResult;
  bootstrap?: FscpV2BootstrapOutcome;
}>;

function freshSubmitCalls(): SubmitCalls {
  return { order: [], stepUp: [], bootstrap: [] };
}

function recordingDeps(
  calls: SubmitCalls,
  outcomes: RecordingOutcomes = {},
): V2BootstrapSubmitDeps {
  return {
    newPreKeyId: sequentialPreKeyIdSource(),
    requestStepUp: async (password, code) => {
      calls.order.push("step-up");
      calls.stepUp.push([password, code]);
      return outcomes.stepUp ?? { stepUpToken: STEP_UP_TOKEN, expiresInSeconds: 300 };
    },
    bootstrap: async (params) => {
      calls.order.push("bootstrap");
      calls.bootstrap.push(params);
      return outcomes.bootstrap ?? { status: "bootstrapped", newKeyEpochId: NEW_EPOCH };
    },
  };
}

/** Deps that fail the test when either seam is reached. */
function forbiddenDeps(calls: SubmitCalls): V2BootstrapSubmitDeps {
  return {
    requestStepUp: async (password, code) => {
      calls.stepUp.push([password, code]);
      throw new Error("test: unexpected step-up");
    },
    bootstrap: async (params) => {
      calls.bootstrap.push(params);
      throw new Error("test: unexpected bootstrap");
    },
  };
}

function submitInput(overrides: Partial<V2BootstrapSubmitInput> = {}): V2BootstrapSubmitInput {
  return {
    state: "active",
    ownerUserUuid: OWNER,
    deviceUuid: DEVICE,
    passphrase: PASSPHRASE,
    uxConfirmationId: CONFIRMATION,
    password: PASSWORD,
    twoFactorCode: TWO_FACTOR_CODE,
    ...overrides,
  };
}

function expectNoDependencyCalls(calls: SubmitCalls): void {
  assert.deepEqual(calls.order, []);
  assert.equal(calls.stepUp.length, 0);
  assert.equal(calls.bootstrap.length, 0);
}

test("not_initialized bootstraps once with a null step-up token and no step-up call", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput({ state: "not_initialized" }),
    recordingDeps(calls),
  );

  assert.deepEqual(result, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
  assert.deepEqual(calls.order, ["bootstrap"]);
  assert.equal(calls.stepUp.length, 0);
  assert.deepEqual(calls.bootstrap, [
    {
      ownerUserUuid: OWNER,
      passphrase: PASSPHRASE,
      uxConfirmationId: CONFIRMATION,
      deviceUuid: DEVICE,
      oneTimePreKeyIds: expectedGenesisPreKeyIds(),
      stepUpToken: null,
    },
  ]);
});

test("active exchanges the password for a token, then bootstraps with it", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(submitInput(), recordingDeps(calls));

  assert.deepEqual(result, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
  assert.deepEqual(calls.order, ["step-up", "bootstrap"]);
  assert.deepEqual(calls.stepUp, [[PASSWORD, TWO_FACTOR_CODE]]);
  assert.equal(calls.bootstrap.length, 1);
  assert.equal(calls.bootstrap[0]?.stepUpToken, STEP_UP_TOKEN);
});

test("active forwards the credentials verbatim", async () => {
  const calls = freshSubmitCalls();
  const passphrase = "  pass phrase with spaces  ";
  const password = "  account password with spaces  ";

  await submitV2Bootstrap(
    submitInput({ passphrase, password }),
    recordingDeps(calls),
  );

  assert.deepEqual(calls.stepUp, [[password, TWO_FACTOR_CODE]]);
  assert.equal(calls.bootstrap[0]?.passphrase, passphrase);
});

test("active uses a pre-acquired step-up token without exchanging a password", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput({ password: undefined, stepUpToken: "  stored-step-up  " }),
    recordingDeps(calls),
  );

  assert.deepEqual(result, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
  assert.deepEqual(calls.order, ["bootstrap"]);
  assert.equal(calls.stepUp.length, 0);
  assert.equal(calls.bootstrap[0]?.stepUpToken, "stored-step-up");
});

test("active without a token yet stops at the 2FA challenge", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput(),
    recordingDeps(calls, {
      stepUp: { requiresTwoFactor: true, error: "Требуется код подтверждения." },
    }),
  );

  assert.deepEqual(result, {
    status: "requiresTwoFactor",
    error: "Требуется код подтверждения.",
  });
  assert.deepEqual(calls.order, ["step-up"]);
  assert.equal(calls.bootstrap.length, 0);
});

test("a 2FA challenge without a server message carries no error field", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput(),
    recordingDeps(calls, { stepUp: { requiresTwoFactor: true } }),
  );

  assert.deepEqual(result, { status: "requiresTwoFactor" });
  assert.equal("error" in result, false);
  assert.equal(calls.bootstrap.length, 0);
});

test("active without a usable password fails before any dependency call", async () => {
  for (const password of [undefined, "", "   "]) {
    const calls = freshSubmitCalls();

    const result = await submitV2Bootstrap(
      submitInput({ password }),
      forbiddenDeps(calls),
    );

    assert.equal(result.status, "invalid-input");
    expectNoDependencyCalls(calls);
  }
});

test("locked and active_new_epoch need account recovery without dependency calls", async () => {
  for (const state of ["locked", "active_new_epoch"] as const) {
    const calls = freshSubmitCalls();

    const result = await submitV2Bootstrap(
      submitInput({ state }),
      forbiddenDeps(calls),
    );

    assert.deepEqual(result, { status: "recovery-required" });
    expectNoDependencyCalls(calls);
  }
});

test("locked and active_new_epoch bootstrap with a recovery session and no step-up", async () => {
  for (const state of ["locked", "active_new_epoch"] as const) {
    const calls = freshSubmitCalls();

    const result = await submitV2Bootstrap(
      submitInput({ state, accountRecoverySessionId: RECOVERY_SESSION }),
      recordingDeps(calls),
    );

    assert.deepEqual(result, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
    assert.deepEqual(calls.order, ["bootstrap"]);
    assert.equal(calls.stepUp.length, 0);
    assert.deepEqual(calls.bootstrap, [
      {
        ownerUserUuid: OWNER,
        passphrase: PASSPHRASE,
        uxConfirmationId: CONFIRMATION,
        deviceUuid: DEVICE,
        oneTimePreKeyIds: expectedGenesisPreKeyIds(),
        accountRecoverySessionId: RECOVERY_SESSION,
        stepUpToken: null,
      },
    ]);
  }
});

test("a padded recovery session reaches the kernel trimmed", async () => {
  const calls = freshSubmitCalls();

  await submitV2Bootstrap(
    submitInput({ state: "locked", accountRecoverySessionId: `  ${RECOVERY_SESSION}  ` }),
    recordingDeps(calls),
  );

  assert.equal(calls.bootstrap[0]?.accountRecoverySessionId, RECOVERY_SESSION);
});

test("a blank recovery session keeps both recovery states on recovery-required", async () => {
  for (const state of ["locked", "active_new_epoch"] as const) {
    for (const accountRecoverySessionId of [undefined, "", "   "]) {
      const calls = freshSubmitCalls();

      const result = await submitV2Bootstrap(
        submitInput({ state, accountRecoverySessionId }),
        forbiddenDeps(calls),
      );

      assert.deepEqual(result, { status: "recovery-required" });
      expectNoDependencyCalls(calls);
    }
  }
});

test("every bootstrap branch publishes a non-empty unique genesis OPK pool", async () => {
  const branches: V2BootstrapSubmitInput[] = [
    submitInput({ state: "not_initialized" }),
    submitInput(),
    submitInput({ state: "locked", accountRecoverySessionId: RECOVERY_SESSION }),
  ];

  for (const input of branches) {
    const calls = freshSubmitCalls();

    await submitV2Bootstrap(input, recordingDeps(calls));

    const ids = calls.bootstrap[0]?.oneTimePreKeyIds ?? [];
    assert.equal(ids.length, 16, input.state);
    assert.equal(new Set(ids).size, ids.length, input.state);
  }
});

test("a rejected recovery bootstrap preserves its code", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput({ state: "locked", accountRecoverySessionId: RECOVERY_SESSION }),
    recordingDeps(calls, { bootstrap: { status: "rejected", code: "stepUpRequired" } }),
  );

  assert.deepEqual(result, { status: "rejected", code: "stepUpRequired" });
});

test("recovering, rotating and frozen are outside the flow without dependency calls", async () => {
  for (const state of ["recovering", "rotating", "frozen"] as const) {
    const calls = freshSubmitCalls();

    const result = await submitV2Bootstrap(
      submitInput({ state }),
      forbiddenDeps(calls),
    );

    assert.deepEqual(result, { status: "unsupported-state" });
    expectNoDependencyCalls(calls);
  }
});

test("blank identity fields and passphrase fail as invalid input without dependency calls", async () => {
  const overrides: Array<Partial<V2BootstrapSubmitInput>> = [
    { ownerUserUuid: "" },
    { ownerUserUuid: "   " },
    { deviceUuid: "" },
    { deviceUuid: " \t " },
    { uxConfirmationId: "" },
    { uxConfirmationId: "  " },
    { passphrase: "" },
    { passphrase: "   " },
  ];

  for (const override of overrides) {
    const calls = freshSubmitCalls();

    const result: V2BootstrapSubmitResult = await submitV2Bootstrap(
      submitInput({ ...override, state: "not_initialized" }),
      forbiddenDeps(calls),
    );

    assert.equal(result.status, "invalid-input");
    if (result.status === "invalid-input") {
      assert.ok(result.error.length > 0);
    }
    expectNoDependencyCalls(calls);
  }
});

test("a rejected kernel outcome preserves its code", async () => {
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput(),
    recordingDeps(calls, { bootstrap: { status: "rejected", code: "stepUpRequired" } }),
  );

  assert.deepEqual(result, { status: "rejected", code: "stepUpRequired" });
});

test("a thrown step-up propagates and skips the bootstrap", async () => {
  const calls = freshSubmitCalls();
  const failure = new Error("step-up failed");
  const deps: V2BootstrapSubmitDeps = {
    requestStepUp: async () => {
      calls.order.push("step-up");
      throw failure;
    },
    bootstrap: async (params) => {
      calls.order.push("bootstrap");
      calls.bootstrap.push(params);
      return { status: "bootstrapped", newKeyEpochId: NEW_EPOCH };
    },
  };

  await assert.rejects(submitV2Bootstrap(submitInput(), deps), (error: unknown) => {
    assert.equal(error, failure);
    return true;
  });
  assert.deepEqual(calls.order, ["step-up"]);
  assert.equal(calls.bootstrap.length, 0);
});

test("a thrown bootstrap propagates unchanged", async () => {
  const calls = freshSubmitCalls();
  const failure = new Error("kernel bootstrap failed");
  const deps: V2BootstrapSubmitDeps = {
    requestStepUp: async () => {
      calls.order.push("step-up");
      return { stepUpToken: STEP_UP_TOKEN, expiresInSeconds: 300 };
    },
    bootstrap: async () => {
      calls.order.push("bootstrap");
      throw failure;
    },
  };

  await assert.rejects(submitV2Bootstrap(submitInput(), deps), (error: unknown) => {
    assert.equal(error, failure);
    return true;
  });
  assert.deepEqual(calls.order, ["step-up", "bootstrap"]);
});

test("no returned message echoes a credential", async () => {
  const passwordCanary = "pw-canary-never-echoed";
  const passphraseCanary = "pp-canary-never-echoed";
  const calls = freshSubmitCalls();

  const result = await submitV2Bootstrap(
    submitInput({ state: "not_initialized", passphrase: "", password: passwordCanary }),
    forbiddenDeps(calls),
  );

  assert.equal(result.status, "invalid-input");
  if (result.status === "invalid-input") {
    assert.equal(result.error.includes(passwordCanary), false);
    assert.equal(result.error.includes(passphraseCanary), false);
  }

  const passwordResult = await submitV2Bootstrap(
    submitInput({ password: "" }),
    forbiddenDeps(calls),
  );
  assert.equal(passwordResult.status, "invalid-input");
  if (passwordResult.status === "invalid-input") {
    assert.equal(passwordResult.error.includes(PASSPHRASE), false);
  }
});
