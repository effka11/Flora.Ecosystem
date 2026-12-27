import assert from "node:assert/strict";
import test from "node:test";
import {
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  type FscpV2MaterialSpec,
  type FscpV2ReceiveRequest,
  type FscpV2SendAttemptOutcome,
  type FscpV2SendRequest,
  type FscpV2SendRetryAction,
} from "@flora/client-core/fscp/v2";
import type { FscpWasmGlue, FscpWasmV2Handle } from "@flora/client-core/fscp/wasm";
import { FscpFacadeProfileError } from "./facade.js";
import {
  FSCP_V2_PROFILE_ID,
  clearV2FacadeStore,
  drainV2IdentityWarnings,
  ensureV2Material,
  forgetV2Facades,
  getV2Facade,
  persistV2,
  receiveV2,
  receiveV2Preview,
  retryPendingSendV2,
  sendV2,
  setFscpV2FacadeHarnessForTests,
  v2UiDecryptText,
} from "./v2_facade.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const PEER = "22222222-2222-4222-8222-222222222222";
const SELF_DEVICE = "55555555-5555-4555-8555-555555555555";
const PEER_DEVICE = "66666666-6666-4666-8666-666666666666";

const MATERIAL_SPEC: FscpV2MaterialSpec = {
  ownerUserUuid: OWNER,
  deviceUuid: SELF_DEVICE,
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  signedPreKeyId: "00000000-0000-4000-8000-000000000003",
  oneTimePreKeyIds: ["00000000-0000-4000-8000-000000000004"],
};

const SEND_REQUEST: FscpV2SendRequest = {
  conversationUuid: "77777777-7777-4777-8777-777777777777",
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  messageUuid: "99999999-9999-4999-8999-999999999999",
  messageKeyId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  senderUserUuid: OWNER,
  senderDeviceUuid: SELF_DEVICE,
  createdAt: "2026-01-02T03:04:05.000Z",
  plaintext: { body: "hello" },
  recipients: [],
  senderDevices: [],
  receiverDevices: [],
  senderOtherEpochDevices: [],
};

const RECEIVE_REQUEST: FscpV2ReceiveRequest = {
  wire: "fscp2:AAAA",
  senderUserUuid: PEER,
  senderDeviceUuid: PEER_DEVICE,
  senderDeviceStatus: "active",
  senderEpochCurrent: true,
  senderBundleRevisionRetained: false,
  receivedAtUnixSeconds: 1_767_325_445,
};

/** Calls the fake handle records, asserted per test. */
type FakeCalls = {
  opened: Array<readonly [profileId: string, ownerUserUuid: string]>;
  cleared: string[];
  order: string[];
  persistCalls: number;
  freeCalls: number;
  retries: Array<
    readonly [messageUuid: string, outcome: FscpV2SendAttemptOutcome, regenerated: string]
  >;
};

type FakeOptions = Readonly<{
  /** Errors thrown by successive static `open` calls; an absent slot opens successfully. */
  openErrors?: ReadonlyArray<unknown>;
  material?: (specJson: string) => string;
  send?: (requestJson: string) => string | Promise<string>;
  receive?: (requestJson: string) => string;
  checkedReceive?: (requestJson: string) => string | Promise<string>;
  previewReceive?: (requestJson: string) => string;
  retry?: (
    messageUuid: string,
    outcome: FscpV2SendAttemptOutcome,
    regenerated: string,
  ) => FscpV2SendRetryAction;
}>;

/** One checked-receive answer of the closed six-key shape. */
function checkedReceiveOutcome(
  outcome: "opened" | "stored" | "dropped",
  plaintextJson: string | null,
  identity: "bound" | "firstContact" | null = null,
  keyChangeWarning = false,
): string {
  return JSON.stringify({
    outcome,
    plaintextJson,
    identity,
    keyChangeWarning,
    resetVerifiedState: false,
    resetSafetyNumber: false,
  });
}

function freshCalls(): FakeCalls {
  return { opened: [], cleared: [], order: [], persistCalls: 0, freeCalls: 0, retries: [] };
}

/** Predicate for the typed fail-closed error of a facade released by forget/clear. */
function isReleasedFacadeError(error: unknown): boolean {
  assert.ok(error instanceof FscpV2FacadeError);
  assert.equal(error.code, null);
  return true;
}

/**
 * A fake `FscpV2Handle` class with the static `open` the durable wrapper drives; no wasm is
 * involved. Every call the wrapper makes is recorded on {@link FakeCalls}.
 */
function makeV2Class(calls: FakeCalls, options: FakeOptions): FscpWasmGlue["FscpV2Handle"] {
  class FakeV2Handle implements FscpWasmV2Handle {
    constructor(_ownerUserUuid: string) {}

    static async open(profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      calls.opened.push([profileId, ownerUserUuid] as const);
      const failure = options.openErrors?.[calls.opened.length - 1];
      if (failure !== undefined) throw failure;
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return true;
    }

    async persist(): Promise<void> {
      calls.order.push("persist");
      calls.persistCalls += 1;
    }

    ensure_material(specJson: string): string {
      calls.order.push("ensure");
      return options.material ? options.material(specJson) : "{}";
    }

    device_bundle(): string {
      throw new Error("device_bundle is not exercised by this test");
    }

    pending_device_bundle(): string {
      throw new Error("pending_device_bundle is not exercised by this test");
    }

    active_device_bundle(): string {
      throw new Error("active_device_bundle is not exercised by this test");
    }

    apply_d2d_envelope(): string {
      throw new Error("apply_d2d_envelope is not exercised by this test");
    }

    async establish_outbound(): Promise<string> {
      return "{}";
    }

    async establish_inbound(): Promise<string> {
      return "{}";
    }

    async send_dm(requestJson: string): Promise<string> {
      calls.order.push("send");
      return options.send ? options.send(requestJson) : "{}";
    }

    async receive_dm(requestJson: string): Promise<string> {
      calls.order.push("receive");
      return options.receive ? options.receive(requestJson) : "{}";
    }

    async receive_dm_checked(requestJson: string): Promise<string> {
      calls.order.push("receiveChecked");
      return options.checkedReceive ? options.checkedReceive(requestJson) : "{}";
    }

    async receive_dm_preview(requestJson: string): Promise<string> {
      calls.order.push("receivePreview");
      return options.previewReceive ? options.previewReceive(requestJson) : "{}";
    }

    async retry_pending_send(
      messageUuid: string,
      outcome: FscpV2SendAttemptOutcome,
      regenerated: string,
    ): Promise<string> {
      calls.order.push("retry");
      calls.retries.push([messageUuid, outcome, regenerated] as const);
      const decision = options.retry;
      if (decision === undefined) {
        throw new Error("retry_pending_send is not exercised by this test");
      }
      return JSON.stringify(decision(messageUuid, outcome, regenerated));
    }

    async bootstrap_epoch(_requestJson: string): Promise<string> {
      throw new Error("bootstrap_epoch is not exercised by this test");
    }

    async bootstrap_discard(): Promise<void> {
      throw new Error("bootstrap_discard is not exercised by this test");
    }

    async restore_key_backup(_requestJson: string): Promise<string> {
      throw new Error("restore_key_backup is not exercised by this test");
    }

    async rotate_key_backup_passphrase(_requestJson: string): Promise<string> {
      throw new Error("rotate_key_backup_passphrase is not exercised by this test");
    }

    async own_plaintext(): Promise<string | null> {
      throw new Error("own_plaintext is not exercised by this test");
    }

    async own_plaintext_for_wire(): Promise<string | null> {
      throw new Error("own_plaintext_for_wire is not exercised by this test");
    }

    approve_device(): string {
      throw new Error("approve_device is not exercised by this test");
    }

    sign_device_proof(): string {
      throw new Error("sign_device_proof is not exercised by this test");
    }

    async prepare_d2d_target(): Promise<string> {
      throw new Error("prepare_d2d_target is not exercised by this test");
    }

    async send_d2d_recovery(): Promise<string> {
      throw new Error("send_d2d_recovery is not exercised by this test");
    }

    free(): void {
      calls.freeCalls += 1;
    }
  }
  return FakeV2Handle;
}

/** Fail a call into a v1 glue entry; the v2 wrapper never touches these. */
function unused(): never {
  throw new Error("a v1 glue entry was called from a v2 test");
}

/** Minimal `FscpWasmGlue` exposing only the v2 handle class the wrapper reads. */
function makeGlue(handle: FscpWasmGlue["FscpV2Handle"], calls: FakeCalls): FscpWasmGlue {
  return {
    default: unused,
    fscp_abi_version: unused,
    fscp_import_session_state: unused,
    fscp_open_dm_envelope: unused,
    fscp_safety_number: unused,
    fscp_safety_number_v2: unused,
    fscp_v2_store_clear: async (profileId: string) => {
      calls.cleared.push(profileId);
    },
    fscp_replay_gate_new: unused,
    fscp_profile_load: unused,
    fscp_profile_persist: unused,
    fscp_profile_clear: unused,
    fscp_profile_clear_all: unused,
    fscp_create_key_backup: unused,
    fscp_restore_key_backup: unused,
    fscp_bootstrap_key_backup_plaintext: unused,
    fscp_create_recovery_backup: unused,
    fscp_restore_recovery_backup: unused,
    fscp_recovery_phrase_generate: unused,
    fscp_recovery_phrase_normalize: unused,
    fscp_recovery_phrase_validate: unused,
    fscp_build_dm_envelope: unused,
    fscp_open_dm_envelope_unpinned: unused,
    fscp_build_group_envelope: unused,
    fscp_open_group_envelope: unused,
    fscp_is_group_wire: unused,
    fscp_build_organizer_envelope: unused,
    fscp_open_organizer_envelope: unused,
    fscp_is_organizer_wire: unused,
    fscp_plaintext_preview: unused,
    fscp_dm_conversation_uuid: unused,
    fscp_is_dm_wire: unused,
    fscp_transport_set: unused,
    fscp_resolve_material: unused,
    fscp_sync_on_login: unused,
    fscp_ensure_key_backup: unused,
    fscp_check_epoch: unused,
    fscp_review_franking_disclosure: unused,
    FscpSessionState: {},
    FscpReplayGate: {},
    FscpV2Handle: handle,
  };
}

/** Install a fresh harness and return its call log. */
function install(calls: FakeCalls, options: FakeOptions = {}): FakeCalls {
  const glue = makeGlue(makeV2Class(calls, options), calls);
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });
  return calls;
}

test("getV2Facade normalizes the owner and opens one facade on social.web.v2", async () => {
  const calls = install(freshCalls());

  const first = getV2Facade(`  ${OWNER.toUpperCase()}  `);
  const second = getV2Facade(OWNER);

  assert.equal(first, second);
  const facade = await first;
  assert.equal(await second, facade);

  assert.equal(FSCP_V2_PROFILE_ID, "social.web.v2");
  assert.deepEqual(calls.opened, [[FSCP_V2_PROFILE_ID, OWNER]]);
});

test("getV2Facade clears and retries once when the durable store holds a foreign envelope", async () => {
  const calls = install(freshCalls(), { openErrors: [FSCP_V2_FACADE_ERROR_CODES.store] });

  const facade = await getV2Facade(OWNER);

  assert.equal(facade.isDurable(), true);
  assert.deepEqual(calls.opened, [
    [FSCP_V2_PROFILE_ID, OWNER],
    [FSCP_V2_PROFILE_ID, OWNER],
  ]);
  assert.deepEqual(calls.cleared, [FSCP_V2_PROFILE_ID]);
});

test("getV2Facade keeps a non-store open failure and does not clear the store", async () => {
  const calls = install(freshCalls(), {
    openErrors: [FSCP_V2_FACADE_ERROR_CODES.material],
  });

  await assert.rejects(getV2Facade(OWNER), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.material);
    return true;
  });
  assert.equal(calls.opened.length, 1);
  assert.deepEqual(calls.cleared, []);
});

test("getV2Facade keeps a transient StoreUnavailable failure and does not clear the store", async () => {
  const calls = install(freshCalls(), {
    openErrors: [FSCP_V2_FACADE_ERROR_CODES.storeUnavailable],
  });

  await assert.rejects(getV2Facade(OWNER), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.storeUnavailable);
    return true;
  });
  assert.equal(calls.opened.length, 1);
  assert.deepEqual(calls.cleared, []);
});

test("getV2Facade rejects without retrying when clearing the foreign envelope fails", async () => {
  const calls = freshCalls();
  const glue = makeGlue(makeV2Class(calls, { openErrors: [1] }), calls);
  const clearing = {
    ...glue,
    fscp_v2_store_clear: async () => {
      throw 1;
    },
  };
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => clearing });

  await assert.rejects(getV2Facade(OWNER), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.store);
    return true;
  });
  assert.equal(calls.opened.length, 1);
});

test("getV2Facade rejects an empty owner with invalid-owner", async () => {
  const calls = install(freshCalls());

  await assert.rejects(getV2Facade("   "), (error: unknown) => {
    assert.ok(error instanceof FscpFacadeProfileError);
    assert.equal(error.code, "invalid-owner");
    return true;
  });
  assert.equal(calls.opened.length, 0);
});

test("ensureV2Material generates the material then persists it", async () => {
  const calls = freshCalls();
  const state = {
    ownerUserUuid: OWNER,
    deviceUuid: SELF_DEVICE,
    keyEpochId: MATERIAL_SPEC.keyEpochId,
    deviceKeyId: "00000000-0000-4000-8000-0000000000c1",
    hasMaterial: true,
  };
  install(calls, { material: () => JSON.stringify(state) });

  const result = await ensureV2Material(OWNER, MATERIAL_SPEC);

  assert.deepEqual(result, state);
  assert.deepEqual(calls.order, ["ensure", "persist"]);
  assert.equal(calls.persistCalls, 1);
});

test("sendV2 returns the wire and persists after the send", async () => {
  const calls = install(freshCalls(), { send: () => "fscp2:AAAA" });

  const wire = await sendV2(OWNER, SEND_REQUEST);

  assert.equal(wire, "fscp2:AAAA");
  assert.deepEqual(calls.order, ["send", "persist"]);
  assert.equal(calls.persistCalls, 1);
});

test("sendV2 skips persist and rethrows a send failure as FscpV2FacadeError", async () => {
  const calls = install(freshCalls(), {
    send: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.send;
    },
  });

  await assert.rejects(sendV2(OWNER, SEND_REQUEST), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.send);
    return true;
  });
  assert.deepEqual(calls.order, ["send"]);
  assert.equal(calls.persistCalls, 0);
});

test("receiveV2 returns the plain outcome for opened, stored and dropped and persists", async () => {
  const cases = [
    ["opened", '{"body":"hi"}'],
    ["stored", '{"body":"hi"}'],
    ["dropped", null],
  ] as const;
  for (const [outcome, plaintextJson] of cases) {
    const calls = install(freshCalls(), {
      checkedReceive: () => checkedReceiveOutcome(outcome, plaintextJson),
    });

    const result = await receiveV2(OWNER, RECEIVE_REQUEST);

    assert.deepEqual(result, { outcome, plaintextJson });
    assert.deepEqual(calls.order, ["receiveChecked", "persist"]);
    assert.equal(calls.persistCalls, 1);
  }
});

test("receiveV2 ignores a first-contact identity verdict and persists", async () => {
  const calls = install(freshCalls(), {
    checkedReceive: () =>
      checkedReceiveOutcome("opened", '{"body":"hi"}', "firstContact", true),
  });

  const result = await receiveV2(` ${OWNER.toUpperCase()} `, RECEIVE_REQUEST);
  await receiveV2(OWNER, RECEIVE_REQUEST);

  assert.deepEqual(result, { outcome: "opened", plaintextJson: '{"body":"hi"}' });
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
  assert.deepEqual(calls.order, ["receiveChecked", "persist", "receiveChecked", "persist"]);
});

test("receiveV2 queues nothing for bound, first-contact and absent identities", async () => {
  for (const identity of ["bound", "firstContact", null] as const) {
    install(freshCalls(), {
      checkedReceive: () =>
        checkedReceiveOutcome(
          "opened",
          '{"body":"hi"}',
          identity,
          identity === "firstContact",
        ),
    });

    await receiveV2(OWNER, RECEIVE_REQUEST);

    assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
  }
});

test("receiveV2 queues a rebind warning and rethrows the same error without persist", async () => {
  const rebind = new FscpV2FacadeError("rebind", FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind);
  let mode: "firstContact" | "rebind" = "firstContact";
  const calls = install(freshCalls(), {
    checkedReceive: () => {
      if (mode === "rebind") throw rebind;
      return checkedReceiveOutcome("opened", '{"body":"hi"}', "firstContact", true);
    },
  });

  await receiveV2(OWNER, RECEIVE_REQUEST);
  mode = "rebind";
  await assert.rejects(receiveV2(OWNER, RECEIVE_REQUEST), (error: unknown) => error === rebind);

  assert.deepEqual(drainV2IdentityWarnings(OWNER), [
    { peerUserUuid: PEER, senderDeviceUuid: PEER_DEVICE, kind: "rebind" },
  ]);
  assert.deepEqual(calls.order, ["receiveChecked", "persist", "receiveChecked"]);
  assert.equal(calls.persistCalls, 1);
});

test("receiveV2 queues nothing for another facade error", async () => {
  const calls = install(freshCalls(), {
    checkedReceive: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.receive;
    },
  });

  await assert.rejects(receiveV2(OWNER, RECEIVE_REQUEST), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.receive);
    return true;
  });

  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
  assert.deepEqual(calls.order, ["receiveChecked"]);
  assert.equal(calls.persistCalls, 0);
});

test("receiveV2Preview decrypts through the preview handle without persist or warnings", async () => {
  const calls = install(freshCalls(), {
    previewReceive: () =>
      checkedReceiveOutcome("opened", '{"body":"hi"}', "firstContact", true),
  });

  const result = await receiveV2Preview(OWNER, RECEIVE_REQUEST);

  assert.deepEqual(result, { outcome: "opened", plaintextJson: '{"body":"hi"}' });
  assert.deepEqual(calls.order, ["receivePreview"]);
  assert.equal(calls.persistCalls, 0);
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
});

test("receiveV2Preview propagates a rebind error without persist or warning", async () => {
  const rebind = new FscpV2FacadeError("rebind", FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind);
  const calls = install(freshCalls(), {
    previewReceive: () => {
      throw rebind;
    },
  });

  await assert.rejects(receiveV2Preview(OWNER, RECEIVE_REQUEST), (error: unknown) => error === rebind);

  assert.deepEqual(calls.order, ["receivePreview"]);
  assert.equal(calls.persistCalls, 0);
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
});

test("drainV2IdentityWarnings isolates owners and ignores a blank owner", async () => {
  const other = "33333333-3333-4333-8333-333333333333";
  const rebind = new FscpV2FacadeError("rebind", FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind);
  install(freshCalls(), {
    checkedReceive: () => {
      throw rebind;
    },
  });

  await assert.rejects(receiveV2(OWNER, RECEIVE_REQUEST), (error: unknown) => error === rebind);
  await assert.rejects(receiveV2(other, RECEIVE_REQUEST), (error: unknown) => error === rebind);

  assert.deepEqual(drainV2IdentityWarnings(OWNER), [
    { peerUserUuid: PEER, senderDeviceUuid: PEER_DEVICE, kind: "rebind" },
  ]);
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
  assert.equal(drainV2IdentityWarnings(other).length, 1);
  assert.deepEqual(drainV2IdentityWarnings("   "), []);
});

test("the identity warning queue keeps the newest 100 entries", async () => {
  const rebind = new FscpV2FacadeError("rebind", FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind);
  install(freshCalls(), {
    checkedReceive: () => {
      throw rebind;
    },
  });

  for (let index = 0; index <= 100; index += 1) {
    await assert.rejects(
      receiveV2(OWNER, { ...RECEIVE_REQUEST, senderDeviceUuid: `device-${index}` }),
      (error: unknown) => error === rebind,
    );
  }

  const warnings = drainV2IdentityWarnings(OWNER);
  assert.equal(warnings.length, 100);
  assert.equal(warnings[0]?.senderDeviceUuid, "device-1");
  assert.equal(warnings[99]?.senderDeviceUuid, "device-100");
});

test("clearV2FacadeStore frees a cached handle and clears the durable namespace", async () => {
  const calls = install(freshCalls());

  await getV2Facade(OWNER);
  await clearV2FacadeStore();
  await Promise.resolve();

  assert.deepEqual(calls.cleared, [FSCP_V2_PROFILE_ID]);
  assert.equal(calls.freeCalls, 1, "the cached handle is freed");

  // The cache is dropped: a later open creates a fresh handle.
  await getV2Facade(OWNER);
  assert.equal(calls.opened.length, 2);
});

test("clearV2FacadeStore propagates a failed namespace clear as a typed error", async () => {
  const calls = freshCalls();
  const glue = {
    ...makeGlue(makeV2Class(calls, {}), calls),
    fscp_v2_store_clear: async () => {
      throw 1;
    },
  };
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });

  await getV2Facade(OWNER);
  await assert.rejects(clearV2FacadeStore(), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.store);
    return true;
  });
  await Promise.resolve();
  assert.equal(calls.freeCalls, 1, "the cached handle is freed even when the clear fails");
});

test("a rebind settling after forgetV2Facades does not queue a warning", async () => {
  const rebind = new FscpV2FacadeError("rebind", FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind);
  let rejectReceive!: (error: unknown) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install(freshCalls(), {
    checkedReceive: () => {
      markStarted();
      return new Promise<string>((_resolve, reject) => {
        rejectReceive = reject;
      });
    },
  });

  const receiving = receiveV2(OWNER, RECEIVE_REQUEST);
  await started;
  forgetV2Facades();
  rejectReceive(rebind);

  await assert.rejects(receiving, (error: unknown) => error === rebind);
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
  assert.equal(calls.freeCalls, 1);
});

test("repeated forget with queued opens never deadlocks the clear", async () => {
  let releaseSend!: (wire: string) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install(freshCalls(), {
    send: () => {
      markStarted();
      return new Promise<string>((resolve) => {
        releaseSend = resolve;
      });
    },
  });

  const sending = sendV2(OWNER, SEND_REQUEST);
  await started;
  forgetV2Facades();
  const openingA = getV2Facade(OWNER);
  const openingARejection = assert.rejects(openingA, isReleasedFacadeError);
  await new Promise((resolve) => setImmediate(resolve));
  forgetV2Facades();
  const openingC = getV2Facade(OWNER);
  const openingCRejection = assert.rejects(openingC, isReleasedFacadeError);
  await new Promise((resolve) => setImmediate(resolve));
  forgetV2Facades();
  const clearing = clearV2FacadeStore();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls.freeCalls, 0, "nothing is freed while the first call is in flight");

  releaseSend("fscp2:AAAA");
  await assert.rejects(sending, isReleasedFacadeError);
  await openingARejection;
  await openingCRejection;
  await clearing;

  assert.deepEqual(calls.cleared, [FSCP_V2_PROFILE_ID]);
  assert.equal(calls.freeCalls, 1);
  const afterClear = await getV2Facade(OWNER);
  assert.equal(afterClear.isDurable(), true);
  assert.equal(calls.opened.length, 2, "the store opens again after the clear");
});

test("forgetV2Facades defers free until an in-flight call settles", async () => {
  let releaseSend!: (wire: string) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install(freshCalls(), {
    send: () => {
      markStarted();
      return new Promise<string>((resolve) => {
        releaseSend = resolve;
      });
    },
  });

  const sending = sendV2(OWNER, SEND_REQUEST);
  await started;
  forgetV2Facades();
  assert.equal(calls.freeCalls, 0, "the handle stays alive while the send is in flight");

  releaseSend("fscp2:AAAA");
  await assert.rejects(sending, (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  assert.equal(calls.freeCalls, 1, "the retired handle is freed after the call settled");
  assert.deepEqual(calls.order, ["send"], "the persist follow-up is refused on the retired handle");
  assert.equal(calls.persistCalls, 0);
});

test("a dropped facade fails closed and is freed once", async () => {
  const calls = install(freshCalls(), { send: () => "fscp2:AAAA" });
  const facade = await getV2Facade(OWNER);

  forgetV2Facades();
  forgetV2Facades();
  assert.equal(calls.freeCalls, 1, "repeated forget frees the handle exactly once");

  await assert.rejects(facade.persist(), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  await assert.rejects(facade.sendDm(SEND_REQUEST), (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  assert.throws(
    () => facade.isDurable(),
    (error: unknown) => error instanceof FscpV2FacadeError && error.code === null,
  );
  facade.free();
  assert.deepEqual(calls.order, [], "no call reached the released handle");
  assert.equal(calls.freeCalls, 1);
});

test("forgetV2Facades during a pending open frees the fresh handle after it resolves", async () => {
  const calls = freshCalls();
  const glue = makeGlue(makeV2Class(calls, {}), calls);
  let releaseLoad!: () => void;
  let markLoadStarted!: () => void;
  const loadStarted = new Promise<void>((resolve) => {
    markLoadStarted = resolve;
  });
  const loadGate = new Promise<void>((resolve) => {
    releaseLoad = resolve;
  });
  setFscpV2FacadeHarnessForTests({
    loadGlue: async () => {
      markLoadStarted();
      await loadGate;
      return glue;
    },
  });

  const pending = getV2Facade(OWNER);
  await loadStarted;
  forgetV2Facades();
  releaseLoad();

  await assert.rejects(pending, (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  assert.equal(calls.opened.length, 1, "the open finished before the release");
  assert.equal(calls.freeCalls, 1, "the fresh handle is freed once after the open resolved");
});

test("a new open waits for a retired handle with an in-flight call to settle", async () => {
  let releaseSend!: (wire: string) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install(freshCalls(), {
    send: () => {
      markStarted();
      return new Promise<string>((resolve) => {
        releaseSend = resolve;
      });
    },
  });

  const sending = sendV2(OWNER, SEND_REQUEST);
  await started;
  forgetV2Facades();
  const opening = getV2Facade(OWNER);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls.opened.length, 1, "the new open waits for the retired handle to settle");

  releaseSend("fscp2:AAAA");
  await assert.rejects(sending, (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  const facade = await opening;
  assert.equal(facade.isDurable(), true);
  assert.equal(calls.opened.length, 2, "the queued open runs after the retired handle released");
});

test("clearV2FacadeStore waits for an in-flight call before wiping the namespace", async () => {
  let releaseSend!: (wire: string) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install(freshCalls(), {
    send: () => {
      markStarted();
      return new Promise<string>((resolve) => {
        releaseSend = resolve;
      });
    },
  });

  const sending = sendV2(OWNER, SEND_REQUEST);
  await started;
  const clearing = clearV2FacadeStore();
  await new Promise((resolve) => setImmediate(resolve));

  assert.equal(calls.freeCalls, 0, "the handle is not freed under the in-flight send");
  assert.deepEqual(calls.cleared, [], "the namespace is not wiped before the call settles");

  releaseSend("fscp2:AAAA");
  await assert.rejects(sending, (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  await clearing;

  assert.deepEqual(calls.cleared, [FSCP_V2_PROFILE_ID]);
  assert.equal(calls.freeCalls, 1, "the retired handle is freed once after the call settled");
});

test("clearV2FacadeStore also waits for a handle dropped while its call was in flight", async () => {
  let releaseSend!: (wire: string) => void;
  let markStarted!: () => void;
  const started = new Promise<void>((resolve) => {
    markStarted = resolve;
  });
  const calls = install(freshCalls(), {
    send: () => {
      markStarted();
      return new Promise<string>((resolve) => {
        releaseSend = resolve;
      });
    },
  });

  const sending = sendV2(OWNER, SEND_REQUEST);
  await started;
  forgetV2Facades();
  const clearing = clearV2FacadeStore();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls.freeCalls, 0, "the dropped handle is not freed under the in-flight send");
  assert.deepEqual(calls.cleared, [], "the namespace is not wiped before the call settles");

  releaseSend("fscp2:AAAA");
  await assert.rejects(sending, (error: unknown) => {
    assert.ok(error instanceof FscpV2FacadeError);
    assert.equal(error.code, null);
    return true;
  });
  await clearing;

  assert.deepEqual(calls.cleared, [FSCP_V2_PROFILE_ID]);
  assert.equal(calls.freeCalls, 1);
});

test("clearV2FacadeStore holds a new open until the namespace wipe finishes", async () => {
  const calls = freshCalls();
  let releaseClear!: () => void;
  const clearGate = new Promise<void>((resolve) => {
    releaseClear = resolve;
  });
  const glue = {
    ...makeGlue(makeV2Class(calls, {}), calls),
    fscp_v2_store_clear: async (profileId: string) => {
      await clearGate;
      calls.cleared.push(profileId);
    },
  };
  setFscpV2FacadeHarnessForTests({ loadGlue: async () => glue });

  await getV2Facade(OWNER);
  const clearing = clearV2FacadeStore();
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls.freeCalls, 1, "the cached handle is freed before the wipe");

  const opening = getV2Facade(OWNER);
  await new Promise((resolve) => setImmediate(resolve));
  assert.equal(calls.opened.length, 1, "no handle opens while the wipe is in flight");

  releaseClear();
  await clearing;
  const facade = await opening;
  assert.equal(facade.isDurable(), true);
  assert.equal(calls.opened.length, 2, "the queued open runs after the wipe");
  assert.deepEqual(calls.cleared, [FSCP_V2_PROFILE_ID]);
});

test("forgetV2Facades and the harness reset clear queued identity warnings", async () => {
  const rebind = new FscpV2FacadeError("rebind", FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind);
  install(freshCalls(), {
    checkedReceive: () => {
      throw rebind;
    },
  });

  await assert.rejects(receiveV2(OWNER, RECEIVE_REQUEST), (error: unknown) => error === rebind);
  forgetV2Facades();
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);

  await assert.rejects(receiveV2(OWNER, RECEIVE_REQUEST), (error: unknown) => error === rebind);
  setFscpV2FacadeHarnessForTests(null);
  assert.deepEqual(drainV2IdentityWarnings(OWNER), []);
});

test("retryPendingSendV2 forwards the attempt, persists and returns the kernel action", async () => {
  const calls = install(freshCalls(), {
    retry: (messageUuid, outcome, regenerated) => ({
      action: "retryPersistedWire",
      messageUuid,
      newMessageUuid: null,
      wire: `fscp2:${outcome}:${regenerated}`,
      code: null,
    }),
  });

  const action = await retryPendingSendV2(OWNER, "/9999/", "transportFailure", "regen-1");

  assert.deepEqual(action, {
    action: "retryPersistedWire",
    messageUuid: "/9999/",
    newMessageUuid: null,
    wire: "fscp2:transportFailure:regen-1",
    code: null,
  });
  assert.deepEqual(calls.retries, [["/9999/", "transportFailure", "regen-1"]]);
  assert.deepEqual(calls.order, ["retry", "persist"]);
  assert.equal(calls.persistCalls, 1);
});

test("retryPendingSendV2 rethrows a kernel failure and skips persist", async () => {
  const calls = install(freshCalls(), {
    retry: () => {
      throw FSCP_V2_FACADE_ERROR_CODES.store;
    },
  });

  await assert.rejects(
    retryPendingSendV2(OWNER, "/9999/", "acked", "regen-1"),
    (error: unknown) => {
      assert.ok(error instanceof FscpV2FacadeError);
      assert.equal(error.code, FSCP_V2_FACADE_ERROR_CODES.store);
      return true;
    },
  );
  assert.deepEqual(calls.order, ["retry"]);
  assert.equal(calls.persistCalls, 0);
});

test("persistV2 persists the owner store without other calls", async () => {
  const calls = install(freshCalls());

  await persistV2(OWNER);

  assert.deepEqual(calls.order, ["persist"]);
  assert.equal(calls.persistCalls, 1);
});

test("v2UiDecryptText maps only v2 decrypt codes onto the canonical text", () => {
  const text = "Не удалось расшифровать";

  assert.equal(
    v2UiDecryptText(new FscpV2FacadeError("x", FSCP_V2_FACADE_ERROR_CODES.receive)),
    text,
  );
  assert.equal(
    v2UiDecryptText(new FscpV2FacadeError("x", FSCP_V2_FACADE_ERROR_CODES.crypto)),
    text,
  );
  assert.equal(v2UiDecryptText(new FscpV2FacadeError("x", FSCP_V2_FACADE_ERROR_CODES.send)), null);
  assert.equal(v2UiDecryptText(new FscpV2FacadeError("x", null)), null);
  assert.equal(v2UiDecryptText(new Error("boom")), null);
  assert.equal(v2UiDecryptText(FSCP_V2_FACADE_ERROR_CODES.receive), null);
});
