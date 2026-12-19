import assert from "node:assert/strict";
import test from "node:test";
import type {
  FscpV2BootstrapOutcome,
  FscpV2BootstrapRequest,
  FscpV2Facade,
} from "@flora/client-core/fscp/v2";
import type { FscpTransportHandler } from "@flora/client-core/fscp/wasm";
import type { MsgE2EState } from "../messaging_api.js";
import {
  bootstrapV2Epoch,
  discardV2Bootstrap,
  mapV2BootstrapAccountState,
  V2BootstrapFlowError,
  type V2BootstrapDeps,
  type V2BootstrapParams,
} from "./v2_bootstrap.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const DEVICE = "33333333-3333-4333-8333-333333333333";
const CONFIRMATION = "44444444-4444-4444-8444-444444444444";
const NEW_EPOCH = "00000000-0000-4000-8000-0000000000e1";
const IDEMPOTENCY = "00000000-0000-4000-8000-0000000000e2";
const SIGNED_PRE_KEY = "00000000-0000-4000-8000-0000000000e3";
const BACKUP_KEY = "00000000-0000-4000-8000-0000000000e4";
const RECOVERY_SESSION = "55555555-5555-4555-8555-555555555555";
const STEP_UP_TOKEN = "step-up-token";
const ONE_TIME_A = "00000000-0000-4000-8000-0000000000e5";
const ONE_TIME_B = "00000000-0000-4000-8000-0000000000e6";
const SALT = "c2FsdC0xNi1ieXRlcw";
const NONCE = "bm9uY2UtMjQtYnl0ZXM";
const CREATED_AT = "2026-01-02T03:04:05.000Z";
const UPDATED_AT = "2026-01-02T03:05:06.000Z";
const PASSPHRASE = "bootstrap-passphrase-canary";

/** Sorted key set of the closed request the facade expects. */
const REQUEST_KEYS = [
  "accountRecoverySessionId",
  "accountState",
  "backupKeyId",
  "createdAt",
  "deviceUuid",
  "idempotencyKey",
  "newKeyEpochId",
  "nonceBase64Url",
  "oneTimePreKeyIds",
  "passphrase",
  "saltBase64Url",
  "signedPreKeyId",
  "stepUpToken",
  "updatedAt",
  "uxConfirmationId",
] as const;

function bootstrapParams(overrides: Partial<V2BootstrapParams> = {}): V2BootstrapParams {
  return {
    ownerUserUuid: OWNER,
    passphrase: PASSPHRASE,
    uxConfirmationId: CONFIRMATION,
    deviceUuid: DEVICE,
    ...overrides,
  };
}

function stateOf(state: MsgE2EState["state"]): MsgE2EState {
  return { state, freeze: false, updatedAt: CREATED_AT };
}

/** Deterministic UUID source; a call beyond the supplied list fails the test. */
function uuidSource(ids: readonly string[]): () => string {
  let index = 0;
  return () => {
    const id = ids[index];
    index += 1;
    if (id === undefined) throw new Error("test: unexpected newUuid call");
    return id;
  };
}

/** Deterministic salt/nonce source that records the requested lengths. */
function randomSource(calls: number[]): (length: number) => string {
  return (length) => {
    calls.push(length);
    if (length === 16) return SALT;
    if (length === 24) return NONCE;
    throw new Error(`test: unexpected random byte length ${String(length)}`);
  };
}

// ── fake facade ──────────────────────────────────────────────────────────────

type FacadeLog = {
  order: string[];
  transports: FscpTransportHandler[];
  bootstrapRequests: FscpV2BootstrapRequest[];
  persists: number;
  discards: number;
};

function freshFacadeLog(): FacadeLog {
  return { order: [], transports: [], bootstrapRequests: [], persists: 0, discards: 0 };
}

type FakeFacadeOptions = Readonly<{
  bootstrap?: (request: FscpV2BootstrapRequest) => Promise<FscpV2BootstrapOutcome>;
  discard?: () => Promise<void>;
}>;

function unexpected(name: string): never {
  throw new Error(`test facade: unexpected ${name}`);
}

/** A typed facade whose only real behaviour is the shape under test. */
function fakeFacade(log: FacadeLog, options: FakeFacadeOptions = {}): FscpV2Facade {
  return {
    isDurable: () => true,
    persist: async () => {
      log.order.push("persist");
      log.persists += 1;
    },
    ensureMaterial: () => unexpected("ensureMaterial"),
    deviceBundle: () => unexpected("deviceBundle"),
    pendingDeviceBundle: () => unexpected("pendingDeviceBundle"),
    activeDeviceBundle: () => unexpected("activeDeviceBundle"),
    applyD2dEnvelope: async () => unexpected("applyD2dEnvelope"),
    establishOutbound: async () => unexpected("establishOutbound"),
    establishInbound: async () => unexpected("establishInbound"),
    sendDm: async () => unexpected("sendDm"),
    receiveDm: async () => unexpected("receiveDm"),
    receiveDmChecked: async () => unexpected("receiveDmChecked"),
    receiveDmPreview: async () => unexpected("receiveDmPreview"),
    retryPendingSend: async () => unexpected("retryPendingSend"),
    approveDevice: () => unexpected("approveDevice"),
    signDeviceProof: () => unexpected("signDeviceProof"),
    prepareD2dTarget: async () => unexpected("prepareD2dTarget"),
    sendD2dRecovery: async () => unexpected("sendD2dRecovery"),
    setTransport: (handler) => {
      log.order.push("transport");
      log.transports.push(handler);
    },
    bootstrapEpoch: async (request) => {
      log.order.push("bootstrap");
      log.bootstrapRequests.push(request);
      return options.bootstrap === undefined
        ? { status: "bootstrapped", newKeyEpochId: request.newKeyEpochId }
        : await options.bootstrap(request);
    },
    discardPendingBootstrap: async () => {
      log.order.push("discard");
      log.discards += 1;
      await options.discard?.();
    },
    restoreKeyBackup: async () => unexpected("restoreKeyBackup"),
    rotateKeyBackupPassphrase: async () => unexpected("rotateKeyBackupPassphrase"),
    ownPlaintext: async () => unexpected("ownPlaintext"),
    ownPlaintextForWire: async () => unexpected("ownPlaintextForWire"),
    free: () => undefined,
  };
}

/** Deps with a fixed facade and an injectable state source; everything else is a test default. */
function fixedDeps(
  facade: FscpV2Facade,
  readState: () => Promise<MsgE2EState>,
  extra: V2BootstrapDeps = {},
): V2BootstrapDeps {
  return {
    getFacade: async () => facade,
    readState,
    newUuid: uuidSource([NEW_EPOCH, IDEMPOTENCY, SIGNED_PRE_KEY, BACKUP_KEY]),
    nowIso: () => CREATED_AT,
    randomBytesBase64Url: randomSource([]),
    ...extra,
  };
}

// ── mapping ──────────────────────────────────────────────────────────────────

test("maps the four bootstrap account states", () => {
  assert.equal(mapV2BootstrapAccountState("not_initialized"), "notInitialized");
  assert.equal(mapV2BootstrapAccountState("locked"), "locked");
  assert.equal(mapV2BootstrapAccountState("active_new_epoch"), "activeNewEpoch");
  assert.equal(mapV2BootstrapAccountState("active"), "active");
});

test("refuses every other account state with the frozen code", () => {
  for (const state of ["recovering", "rotating", "frozen"] as const) {
    assert.throws(
      () => mapV2BootstrapAccountState(state),
      (error: unknown) => {
        assert.ok(error instanceof V2BootstrapFlowError);
        assert.equal(error.code, "unsupported-state");
        return true;
      },
    );
  }

  const forged: string = "bogus";
  assert.throws(
    () => mapV2BootstrapAccountState(forged as MsgE2EState["state"]),
    (error: unknown) => {
      assert.ok(error instanceof V2BootstrapFlowError);
      assert.equal(error.code, "unsupported-state");
      return true;
    },
  );
});

// ── bootstrap request ────────────────────────────────────────────────────────

test("builds the closed fifteen-key request with defaults", async () => {
  const log = freshFacadeLog();
  const facade = fakeFacade(log);
  const randomCalls: number[] = [];

  const outcome = await bootstrapV2Epoch(bootstrapParams(), {
    getFacade: async (owner) => {
      assert.equal(owner, OWNER);
      return facade;
    },
    readState: async () => {
      log.order.push("state");
      return stateOf("not_initialized");
    },
    newUuid: uuidSource([NEW_EPOCH, IDEMPOTENCY, SIGNED_PRE_KEY, BACKUP_KEY]),
    nowIso: () => CREATED_AT,
    randomBytesBase64Url: randomSource(randomCalls),
  });

  assert.deepEqual(outcome, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
  assert.equal(log.transports.length, 1);
  assert.equal(typeof log.transports[0], "function");
  assert.deepEqual(log.order, ["transport", "state", "bootstrap", "persist"]);
  assert.equal(log.bootstrapRequests.length, 1);

  const request = log.bootstrapRequests[0];
  assert.ok(request !== undefined);
  assert.deepEqual(Object.keys(request).sort(), [...REQUEST_KEYS]);
  assert.deepEqual(request, {
    accountState: "notInitialized",
    newKeyEpochId: NEW_EPOCH,
    idempotencyKey: IDEMPOTENCY,
    uxConfirmationId: CONFIRMATION,
    accountRecoverySessionId: null,
    stepUpToken: null,
    deviceUuid: DEVICE,
    signedPreKeyId: SIGNED_PRE_KEY,
    oneTimePreKeyIds: [],
    passphrase: PASSPHRASE,
    saltBase64Url: SALT,
    nonceBase64Url: NONCE,
    backupKeyId: BACKUP_KEY,
    createdAt: CREATED_AT,
    updatedAt: CREATED_AT,
  });
  assert.deepEqual(randomCalls, [16, 24]);
});

test("honours every caller override without inventing ids, bytes or time", async () => {
  const log = freshFacadeLog();
  const facade = fakeFacade(log);
  let uuidCalls = 0;
  let nowCalls = 0;
  let randomCalls = 0;

  const outcome = await bootstrapV2Epoch(
    bootstrapParams({
      accountRecoverySessionId: RECOVERY_SESSION,
      stepUpToken: STEP_UP_TOKEN,
      newKeyEpochId: NEW_EPOCH,
      signedPreKeyId: SIGNED_PRE_KEY,
      oneTimePreKeyIds: [ONE_TIME_A, ONE_TIME_B],
      backupKeyId: BACKUP_KEY,
      idempotencyKey: IDEMPOTENCY,
      saltBase64Url: SALT,
      nonceBase64Url: NONCE,
      createdAt: CREATED_AT,
      updatedAt: UPDATED_AT,
    }),
    {
      getFacade: async () => facade,
      readState: async () => stateOf("active"),
      newUuid: () => {
        uuidCalls += 1;
        return "unexpected";
      },
      nowIso: () => {
        nowCalls += 1;
        return "unexpected";
      },
      randomBytesBase64Url: () => {
        randomCalls += 1;
        return "unexpected";
      },
    },
  );

  assert.deepEqual(outcome, { status: "bootstrapped", newKeyEpochId: NEW_EPOCH });
  assert.deepEqual(log.bootstrapRequests[0], {
    accountState: "active",
    newKeyEpochId: NEW_EPOCH,
    idempotencyKey: IDEMPOTENCY,
    uxConfirmationId: CONFIRMATION,
    accountRecoverySessionId: RECOVERY_SESSION,
    stepUpToken: STEP_UP_TOKEN,
    deviceUuid: DEVICE,
    signedPreKeyId: SIGNED_PRE_KEY,
    oneTimePreKeyIds: [ONE_TIME_A, ONE_TIME_B],
    passphrase: PASSPHRASE,
    saltBase64Url: SALT,
    nonceBase64Url: NONCE,
    backupKeyId: BACKUP_KEY,
    createdAt: CREATED_AT,
    updatedAt: UPDATED_AT,
  });
  assert.equal(uuidCalls, 0);
  assert.equal(nowCalls, 0);
  assert.equal(randomCalls, 0);
});

// ── settle semantics ─────────────────────────────────────────────────────────

test("persists once after a rejected outcome", async () => {
  const log = freshFacadeLog();
  const facade = fakeFacade(log, {
    bootstrap: async () => ({ status: "rejected", code: "stepUpRequired" }),
  });

  const outcome = await bootstrapV2Epoch(
    bootstrapParams(),
    fixedDeps(facade, async () => stateOf("active")),
  );

  assert.deepEqual(outcome, { status: "rejected", code: "stepUpRequired" });
  assert.equal(log.persists, 1);
});

test("propagates a thrown bootstrap without a follow-up persist", async () => {
  const log = freshFacadeLog();
  const failure = new Error("kernel bootstrap failed");
  const facade = fakeFacade(log, {
    bootstrap: async () => {
      throw failure;
    },
  });

  await assert.rejects(
    bootstrapV2Epoch(
      bootstrapParams(),
      fixedDeps(facade, async () => {
        log.order.push("state");
        return stateOf("active");
      }),
    ),
    (error: unknown) => {
      assert.equal(error, failure);
      return true;
    },
  );

  assert.deepEqual(log.order, ["transport", "state", "bootstrap"]);
  assert.equal(log.persists, 0);
});

test("an unsupported state throws without touching the passphrase or the kernel", async () => {
  const log = freshFacadeLog();
  const facade = fakeFacade(log);
  const passphrase = "bootstrap-passphrase-canary";

  await assert.rejects(
    bootstrapV2Epoch(
      bootstrapParams({ passphrase }),
      fixedDeps(facade, async () => stateOf("recovering")),
    ),
    (error: unknown) => {
      assert.ok(error instanceof V2BootstrapFlowError);
      assert.equal(error.code, "unsupported-state");
      assert.equal(error.message.includes(passphrase), false);
      return true;
    },
  );

  assert.equal(log.bootstrapRequests.length, 0);
});

// ── discard ──────────────────────────────────────────────────────────────────

test("discard drops the pending bootstrap and persists without transport or state read", async () => {
  const log = freshFacadeLog();
  const facade = fakeFacade(log);
  let stateReads = 0;

  await discardV2Bootstrap(OWNER, {
    getFacade: async (owner) => {
      assert.equal(owner, OWNER);
      return facade;
    },
    readState: async () => {
      stateReads += 1;
      return stateOf("active");
    },
  });

  assert.deepEqual(log.order, ["discard", "persist"]);
  assert.equal(log.discards, 1);
  assert.equal(log.persists, 1);
  assert.equal(log.transports.length, 0);
  assert.equal(stateReads, 0);
});
