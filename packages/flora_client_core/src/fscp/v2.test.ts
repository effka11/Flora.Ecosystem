import { describe, expect, it, vi } from "vitest";

import {
  FSCP_DECRYPT_ERROR_TEXT,
  type FscpTransportHandler,
  type FscpWasmGlue,
  type FscpWasmV2Handle,
} from "./wasm.js";
import {
  FSCP_V2_DECRYPT_ERROR_CODES,
  FSCP_V2_FACADE_ERROR_CODES,
  FscpV2FacadeError,
  clearFscpV2Store,
  fscpV2DecryptErrorText,
  initFscpV2,
  newFscpV2,
  type FscpV2ApproveDeviceRequest,
  type FscpV2ApproveDeviceRequestDto,
  type FscpV2BootstrapOutcome,
  type FscpV2BootstrapRequest,
  type FscpV2CheckedReceiveOutcome,
  type FscpV2D2dSendRequest,
  type FscpV2D2dTargetPrepared,
  type FscpV2D2dTargetRequest,
  type FscpV2DeviceRequestProof,
  type FscpV2Handshake,
  type FscpV2InboundRequest,
  type FscpV2MaterialSpec,
  type FscpV2ReceiveRequest,
  type FscpV2SendRequest,
  type FscpV2SendRetryAction,
} from "./v2.js";

const OWNER = "11111111-1111-4111-8111-111111111111";
const PROFILE_ID = "messaging.chat.flora-s.net.v1";

const MATERIAL_SPEC: FscpV2MaterialSpec = {
  ownerUserUuid: OWNER,
  deviceUuid: "00000000-0000-4000-8000-000000000002",
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  signedPreKeyId: "00000000-0000-4000-8000-000000000003",
  oneTimePreKeyIds: ["00000000-0000-4000-8000-000000000004"],
};

const PEER = "22222222-2222-4222-8222-222222222222";
const SELF_DEVICE = "55555555-5555-4555-8555-555555555555";
const PEER_DEVICE = "66666666-6666-4666-8666-666666666666";
const SESSION_ID = "c2Vzc2lvbi1pZA";

const HANDSHAKE: FscpV2Handshake = {
  recipientDeviceKeyId: "00000000-0000-4000-8000-0000000000b1",
  recipientSignedPreKeyId: "00000000-0000-4000-8000-0000000000b2",
  recipientOneTimePreKeyId: "00000000-0000-4000-8000-0000000000b3",
  ephemeralPublicKeyBase64Url: "ZXBoZW1lcmFsLXB1YmxpYw",
  mlKemCiphertextBase64Url: "bWwtY2tlbS1jaXBoZXJ0ZXh0",
};

const INBOUND_REQUEST: FscpV2InboundRequest = {
  senderUserUuid: PEER,
  senderDeviceUuid: "33333333-3333-4333-8333-333333333333",
  senderKeyEpochId: "44444444-4444-4444-8444-444444444444",
  senderIdentityDhPublicKeyBase64Url: "c2VuZGVyLWlkZW50aXR5LWRo",
  handshake: HANDSHAKE,
  receivedSessionId: SESSION_ID,
  initiatorRatchetDhPublicKeyBase64Url: "aW5pdGlhdG9yLXJhdGNoZXQtZGg",
};

const SEND_REQUEST: FscpV2SendRequest = {
  conversationUuid: "77777777-7777-4777-8777-777777777777",
  keyEpochId: "88888888-8888-4888-8888-888888888888",
  messageUuid: "99999999-9999-4999-8999-999999999999",
  messageKeyId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  senderUserUuid: OWNER,
  senderDeviceUuid: SELF_DEVICE,
  createdAt: "2026-01-02T03:04:05.000Z",
  plaintext: { body: "hello" },
  recipients: [
    {
      userUuid: PEER,
      deviceUuid: PEER_DEVICE,
      recipientDeviceKeyId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
      sessionId: SESSION_ID,
    },
  ],
  senderDevices: [
    {
      userUuid: OWNER,
      deviceUuid: SELF_DEVICE,
      deviceKeyId: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
    },
  ],
  receiverDevices: [
    {
      userUuid: PEER,
      deviceUuid: PEER_DEVICE,
      deviceKeyId: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
    },
  ],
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
type FakeStats = {
  constructed: string[];
  opened: Array<readonly [profileId: string, ownerUserUuid: string]>;
  persistCalls: number;
  freeCalls: number;
  bootstraps: string[];
  discards: number;
  ownUuidLookups: string[];
  ownWireLookups: string[];
  approveCalls: string[];
  signDeviceProofCalls: Array<readonly [method: string, pathAndQuery: string]>;
  prepareD2dCalls: string[];
  sendD2dCalls: string[];
  applyD2dCalls: string[];
};

type FakeOptions = {
  durable: boolean;
  material?: (specJson: string) => string;
  bundle?: (args: readonly unknown[]) => string;
  pendingBundle?: (args: readonly unknown[]) => string;
  activeBundle?: (args: readonly unknown[]) => string;
  applyD2d?: (requestJson: string) => string;
  persistError?: unknown;
  established?: (bundleJson: string, oneTimePreKeyId: string | null) => string;
  inbound?: (requestJson: string) => string;
  send?: (requestJson: string) => string;
  receive?: (requestJson: string) => string;
  checkedReceive?: (requestJson: string) => string;
  previewReceive?: (requestJson: string) => string;
  retry?: (
    messageUuid: string,
    outcome: string,
    regeneratedMessageUuid: string,
  ) => string;
  bootstrap?: (requestJson: string) => string;
  discardError?: unknown;
  ownUuid?: (messageUuid: string) => string | null | undefined;
  ownWire?: (wire: string) => string | null | undefined;
  approve?: (requestJson: string) => string;
  signDeviceProof?: (method: string, pathAndQuery: string) => string;
  prepareD2d?: (requestJson: string) => string;
  sendD2d?: (requestJson: string) => string;
};

/**
 * A fake `FscpV2Handle` class with a static `open`, mirroring the wasm-bindgen export surface the
 * wrapper drives. No real wasm is involved.
 */
function makeV2Class(stats: FakeStats, options: FakeOptions): FscpWasmGlue["FscpV2Handle"] {
  class FakeV2Handle implements FscpWasmV2Handle {
    private readonly durable: boolean;

    constructor(ownerUserUuid: string) {
      stats.constructed.push(ownerUserUuid);
      this.durable = options.durable;
    }

    static async open(profileId: string, ownerUserUuid: string): Promise<FakeV2Handle> {
      stats.opened.push([profileId, ownerUserUuid] as const);
      return new FakeV2Handle(ownerUserUuid);
    }

    is_durable(): boolean {
      return this.durable;
    }

    async persist(): Promise<void> {
      stats.persistCalls += 1;
      if (options.persistError !== undefined) throw options.persistError;
    }

    ensure_material(specJson: string): string {
      return options.material ? options.material(specJson) : "{}";
    }

    device_bundle(...args: unknown[]): string {
      return options.bundle ? options.bundle(args) : "{}";
    }

    pending_device_bundle(): string {
      return options.pendingBundle ? options.pendingBundle([]) : "{}";
    }

    active_device_bundle(): string {
      return options.activeBundle ? options.activeBundle([]) : "{}";
    }

    apply_d2d_envelope(requestJson: string): string {
      stats.applyD2dCalls.push(requestJson);
      if (!options.applyD2d) {
        throw new Error("apply_d2d_envelope is not exercised by this test");
      }
      return options.applyD2d(requestJson);
    }

    async establish_outbound(
      bundleJson: string,
      recipientOneTimePreKeyId?: string | null,
    ): Promise<string> {
      if (!options.established) return "{}";
      return options.established(bundleJson, recipientOneTimePreKeyId ?? null);
    }

    async establish_inbound(requestJson: string): Promise<string> {
      return options.inbound ? options.inbound(requestJson) : "{}";
    }

    async send_dm(requestJson: string): Promise<string> {
      return options.send ? options.send(requestJson) : "{}";
    }

    async receive_dm(requestJson: string): Promise<string> {
      return options.receive ? options.receive(requestJson) : "{}";
    }

    async receive_dm_checked(requestJson: string): Promise<string> {
      return options.checkedReceive ? options.checkedReceive(requestJson) : "{}";
    }

    async receive_dm_preview(requestJson: string): Promise<string> {
      return options.previewReceive ? options.previewReceive(requestJson) : "{}";
    }

    async retry_pending_send(
      messageUuid: string,
      outcome: string,
      regeneratedMessageUuid: string,
    ): Promise<string> {
      return options.retry
        ? options.retry(messageUuid, outcome, regeneratedMessageUuid)
        : "{}";
    }

    async bootstrap_epoch(requestJson: string): Promise<string> {
      stats.bootstraps.push(requestJson);
      if (!options.bootstrap) throw new Error("bootstrap_epoch is not exercised by this test");
      return options.bootstrap(requestJson);
    }

    async bootstrap_discard(): Promise<void> {
      stats.discards += 1;
      if (options.discardError !== undefined) throw options.discardError;
    }

    async own_plaintext(messageUuid: string): Promise<string | null> {
      stats.ownUuidLookups.push(messageUuid);
      if (!options.ownUuid) throw new Error("own_plaintext is not exercised by this test");
      return options.ownUuid(messageUuid) ?? null;
    }

    async own_plaintext_for_wire(wire: string): Promise<string | null> {
      stats.ownWireLookups.push(wire);
      if (!options.ownWire) throw new Error("own_plaintext_for_wire is not exercised by this test");
      return options.ownWire(wire) ?? null;
    }

    approve_device(requestJson: string): string {
      stats.approveCalls.push(requestJson);
      if (!options.approve) throw new Error("approve_device is not exercised by this test");
      return options.approve(requestJson);
    }

    sign_device_proof(method: string, pathAndQuery: string): string {
      stats.signDeviceProofCalls.push([method, pathAndQuery] as const);
      if (!options.signDeviceProof) {
        throw new Error("sign_device_proof is not exercised by this test");
      }
      return options.signDeviceProof(method, pathAndQuery);
    }

    async prepare_d2d_target(requestJson: string): Promise<string> {
      stats.prepareD2dCalls.push(requestJson);
      if (!options.prepareD2d) {
        throw new Error("prepare_d2d_target is not exercised by this test");
      }
      return options.prepareD2d(requestJson);
    }

    async send_d2d_recovery(requestJson: string): Promise<string> {
      stats.sendD2dCalls.push(requestJson);
      if (!options.sendD2d) {
        throw new Error("send_d2d_recovery is not exercised by this test");
      }
      return options.sendD2d(requestJson);
    }

    free(): void {
      stats.freeCalls += 1;
    }
  }
  return FakeV2Handle;
}

function freshStats(): FakeStats {
  return {
    constructed: [],
    opened: [],
    persistCalls: 0,
    freeCalls: 0,
    bootstraps: [],
    discards: 0,
    ownUuidLookups: [],
    ownWireLookups: [],
    approveCalls: [],
    signDeviceProofCalls: [],
    prepareD2dCalls: [],
    sendD2dCalls: [],
    applyD2dCalls: [],
  };
}

/**
 * Minimal `FscpWasmGlue` for the v2 wrapper: only `FscpV2Handle` is read, the rest stay inert so a
 * v1 call would be a test bug.
 */
function makeGlue(handle?: FscpWasmGlue["FscpV2Handle"]): FscpWasmGlue {
  return {
    default: vi.fn(async () => undefined),
    fscp_abi_version: vi.fn(() => 6),
    fscp_import_session_state: vi.fn(),
    fscp_open_dm_envelope: vi.fn(),
    fscp_safety_number: vi.fn(),
    fscp_safety_number_v2: vi.fn(),
    fscp_replay_gate_new: vi.fn(),
    fscp_profile_load: vi.fn(),
    fscp_profile_persist: vi.fn(),
    fscp_profile_clear: vi.fn(),
    fscp_profile_clear_all: vi.fn(),
    fscp_v2_store_clear: vi.fn(),
    fscp_create_key_backup: vi.fn(),
    fscp_restore_key_backup: vi.fn(),
    fscp_bootstrap_key_backup_plaintext: vi.fn(),
    fscp_create_recovery_backup: vi.fn(),
    fscp_restore_recovery_backup: vi.fn(),
    fscp_recovery_phrase_generate: vi.fn(),
    fscp_recovery_phrase_normalize: vi.fn(),
    fscp_recovery_phrase_validate: vi.fn(),
    fscp_build_dm_envelope: vi.fn(),
    fscp_open_dm_envelope_unpinned: vi.fn(),
    fscp_build_group_envelope: vi.fn(),
    fscp_open_group_envelope: vi.fn(),
    fscp_is_group_wire: vi.fn(),
    fscp_build_organizer_envelope: vi.fn(),
    fscp_open_organizer_envelope: vi.fn(),
    fscp_is_organizer_wire: vi.fn(),
    fscp_plaintext_preview: vi.fn(),
    fscp_dm_conversation_uuid: vi.fn(),
    fscp_is_dm_wire: vi.fn(),
    fscp_transport_set: vi.fn(),
    fscp_resolve_material: vi.fn(),
    fscp_sync_on_login: vi.fn(),
    fscp_ensure_key_backup: vi.fn(),
    fscp_check_epoch: vi.fn(),
    fscp_review_franking_disclosure: vi.fn(),
    FscpSessionState: {},
    FscpReplayGate: {},
    ...(handle ? { FscpV2Handle: handle } : {}),
  };
}

describe("initFscpV2 (durable handle)", () => {
  it("opens the durable handle on (profileId, owner) and reports isDurable() true", async () => {
    const stats = freshStats();
    const glue = makeGlue(makeV2Class(stats, { durable: true }));

    const facade = await initFscpV2(glue, { ownerUserUuid: OWNER, profileId: PROFILE_ID });

    expect(stats.opened).toEqual([[PROFILE_ID, OWNER]]);
    expect(facade.isDurable()).toBe(true);
  });
});

describe("clearFscpV2Store", () => {
  it("forwards the profile id to the wasm clear export", async () => {
    const glue = makeGlue();

    await expect(clearFscpV2Store(glue, PROFILE_ID)).resolves.toBeUndefined();

    expect(glue.fscp_v2_store_clear).toHaveBeenCalledWith(PROFILE_ID);
  });

  it("normalizes a wasm store failure into FscpV2FacadeError", async () => {
    const glue = makeGlue();
    vi.mocked(glue.fscp_v2_store_clear).mockRejectedValueOnce(
      FSCP_V2_FACADE_ERROR_CODES.store,
    );

    await expect(clearFscpV2Store(glue, PROFILE_ID)).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.store,
    });
  });
});

describe("newFscpV2 (realm-local handle)", () => {
  it("constructs via new and reports isDurable() false", () => {
    const stats = freshStats();
    const glue = makeGlue(makeV2Class(stats, { durable: false }));

    const facade = newFscpV2(glue, OWNER);

    expect(stats.constructed).toEqual([OWNER]);
    expect(stats.opened).toEqual([]);
    expect(facade.isDurable()).toBe(false);
  });
});

describe("persist", () => {
  it("delegates to the handle and propagates a numeric code as FscpV2FacadeError.code", async () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, { durable: false, persistError: FSCP_V2_FACADE_ERROR_CODES.store }),
    );

    const facade = newFscpV2(glue, OWNER);

    await expect(facade.persist()).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.store,
    });
    expect(stats.persistCalls).toBe(1);
  });

  it("maps a non-numeric error to code null and keeps the message", async () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, { durable: false, persistError: new Error("vault sealed") }),
    );

    const facade = newFscpV2(glue, OWNER);

    const failure = await facade.persist().catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(FscpV2FacadeError);
    expect(failure).toMatchObject({ name: "FscpV2FacadeError", code: null, message: "vault sealed" });
  });
});

describe("ensureMaterial", () => {
  it("sends exactly the five camelCase fields and parses the material state", () => {
    const stats = freshStats();
    let sent = "";
    const state = {
      ownerUserUuid: OWNER,
      deviceUuid: MATERIAL_SPEC.deviceUuid,
      keyEpochId: MATERIAL_SPEC.keyEpochId,
      deviceKeyId: "00000000-0000-4000-8000-0000000000aa",
      hasMaterial: true,
    };
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        material: (specJson) => {
          sent = specJson;
          return JSON.stringify(state);
        },
      }),
    );

    const facade = newFscpV2(glue, OWNER);
    const result = facade.ensureMaterial(MATERIAL_SPEC);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(parsed).toEqual({
      ownerUserUuid: MATERIAL_SPEC.ownerUserUuid,
      deviceUuid: MATERIAL_SPEC.deviceUuid,
      keyEpochId: MATERIAL_SPEC.keyEpochId,
      signedPreKeyId: MATERIAL_SPEC.signedPreKeyId,
      oneTimePreKeyIds: MATERIAL_SPEC.oneTimePreKeyIds,
    });
    expect(Object.keys(parsed)).toEqual([
      "ownerUserUuid",
      "deviceUuid",
      "keyEpochId",
      "signedPreKeyId",
      "oneTimePreKeyIds",
    ]);
    expect(result).toEqual(state);
  });

  it("rejects a malformed material state with the malformed code", () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        material: () => JSON.stringify({ ownerUserUuid: OWNER, hasMaterial: "yes" }),
      }),
    );

    const facade = newFscpV2(glue, OWNER);

    expect(() => facade.ensureMaterial(MATERIAL_SPEC)).toThrowError(
      expect.objectContaining({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      }),
    );
  });
});

describe("deviceBundle", () => {
  const DEVICE_BUNDLE = {
    version: 2,
    bundleRevision: 1,
    deviceKeyId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc",
    userUuid: OWNER,
    deviceUuid: SELF_DEVICE,
    keyEpochId: MATERIAL_SPEC.keyEpochId,
  };

  it("parses the JSON object and calls device_bundle with no arguments", () => {
    const stats = freshStats();
    const calls: Array<readonly unknown[]> = [];
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        bundle: (args) => {
          calls.push(args);
          return JSON.stringify(DEVICE_BUNDLE);
        },
      }),
    );

    const result = newFscpV2(glue, OWNER).deviceBundle();

    expect(result).toEqual(DEVICE_BUNDLE);
    expect(calls).toEqual([[]]);
  });

  it("rejects a non-JSON or non-object answer with the malformed code", () => {
    for (const answer of ["not-json", "[]", "42", "null"]) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, bundle: () => answer }),
      );

      expect(() => newFscpV2(glue, OWNER).deviceBundle()).toThrowError(
        expect.objectContaining({
          name: "FscpV2FacadeError",
          code: FSCP_V2_FACADE_ERROR_CODES.malformed,
        }),
      );
    }
  });
});

describe("pendingDeviceBundle and activeDeviceBundle", () => {
  const BUNDLE = {
    version: 2,
    bundleRevision: 1,
    deviceKeyId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbc",
    userUuid: OWNER,
    deviceUuid: SELF_DEVICE,
    keyEpochId: MATERIAL_SPEC.keyEpochId,
  };

  it("parses the pending and active bundle objects from their wasm entries", () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        pendingBundle: () => JSON.stringify({ ...BUNDLE, oneTimePreKeys: [] }),
        activeBundle: () => JSON.stringify({ ...BUNDLE, accountIdentity: { a: 1 } }),
      }),
    );

    const facade = newFscpV2(glue, OWNER);
    expect(facade.pendingDeviceBundle()).toEqual({ ...BUNDLE, oneTimePreKeys: [] });
    expect(facade.activeDeviceBundle()).toEqual({ ...BUNDLE, accountIdentity: { a: 1 } });
  });

  it("rejects a non-object bundle answer with the malformed code", () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), { durable: false, pendingBundle: () => "[]" }),
    );
    expect(() => newFscpV2(glue, OWNER).pendingDeviceBundle()).toThrowError(
      expect.objectContaining({ code: FSCP_V2_FACADE_ERROR_CODES.malformed }),
    );
  });
});

describe("applyD2dEnvelope", () => {
  const REQUEST = {
    recoveryRequestId: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
    sourceDeviceUuid: PEER_DEVICE,
    expiresAtUnixSeconds: 1_800_000_000,
    nowUnixSeconds: 1_700_000_000,
    envelope: { version: 2 },
    sourceBundle: { version: 2 },
  };

  it("serializes the closed camelCase request and parses the applied answer", () => {
    const stats = freshStats();
    const sent: string[] = [];
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        applyD2d: (requestJson) => {
          sent.push(requestJson);
          return JSON.stringify({
            recoveryRequestId: REQUEST.recoveryRequestId,
            epochsApplied: 2,
          });
        },
      }),
    );

    return newFscpV2(glue, OWNER).applyD2dEnvelope(REQUEST).then((result) => {
      expect(result).toEqual({
        recoveryRequestId: REQUEST.recoveryRequestId,
        epochsApplied: 2,
      });
      expect(JSON.parse(sent[0] ?? "{}")).toEqual(REQUEST);
      expect(Object.keys(JSON.parse(sent[0] ?? "{}") as object)).toEqual([
        "recoveryRequestId",
        "sourceDeviceUuid",
        "expiresAtUnixSeconds",
        "nowUnixSeconds",
        "envelope",
        "sourceBundle",
      ]);
    });
  });

  it("rejects a malformed applied answer with the malformed code", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        applyD2d: () => JSON.stringify({ recoveryRequestId: REQUEST.recoveryRequestId }),
      }),
    );

    await expect(newFscpV2(glue, OWNER).applyD2dEnvelope(REQUEST)).rejects.toMatchObject({
      code: FSCP_V2_FACADE_ERROR_CODES.malformed,
    });
  });
});

describe("free", () => {
  it("releases the wasm handle", () => {
    const stats = freshStats();
    const glue = makeGlue(makeV2Class(stats, { durable: false }));

    const facade = newFscpV2(glue, OWNER);
    facade.free();

    expect(stats.freeCalls).toBe(1);
  });
});

describe("fscpV2DecryptErrorText", () => {
  it("maps receive and crypto onto the shared decrypt text", () => {
    for (const code of FSCP_V2_DECRYPT_ERROR_CODES) {
      expect(fscpV2DecryptErrorText(code)).toBe(FSCP_DECRYPT_ERROR_TEXT);
    }
    expect(fscpV2DecryptErrorText(FSCP_V2_FACADE_ERROR_CODES.receive)).toBe(
      FSCP_DECRYPT_ERROR_TEXT,
    );
    expect(fscpV2DecryptErrorText(FSCP_V2_FACADE_ERROR_CODES.crypto)).toBe(
      FSCP_DECRYPT_ERROR_TEXT,
    );
  });

  it("returns null for a typed flow, a load failure and an absent code", () => {
    expect(fscpV2DecryptErrorText(FSCP_V2_FACADE_ERROR_CODES.store)).toBeNull();
    expect(fscpV2DecryptErrorText(null)).toBeNull();
    expect(fscpV2DecryptErrorText(undefined)).toBeNull();
  });
});

describe("glue without FscpV2Handle", () => {
  it("fails newFscpV2 with a null-code error naming the missing fcs2 build", () => {
    const glue = makeGlue();

    expect(() => newFscpV2(glue, OWNER)).toThrowError(
      expect.objectContaining({
        name: "FscpV2FacadeError",
        code: null,
        message: expect.stringContaining("fcs2"),
      }),
    );
  });

  it("fails initFscpV2 with the same clear error", async () => {
    const glue = makeGlue();

    await expect(
      initFscpV2(glue, { ownerUserUuid: OWNER, profileId: PROFILE_ID }),
    ).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: null,
      message: expect.stringContaining("fcs2"),
    });
  });
});

describe("establishOutbound", () => {
  const RECIPIENT_BUNDLE = { userUuid: PEER, deviceKeyId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb" };

  it("sends the bundle JSON and a null one-time pre-key id, and parses the session", async () => {
    const stats = freshStats();
    let sentBundle = "";
    let sentOneTimePreKeyId: string | null = null;
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        established: (bundleJson, oneTimePreKeyId) => {
          sentBundle = bundleJson;
          sentOneTimePreKeyId = oneTimePreKeyId;
          return JSON.stringify({ sessionId: SESSION_ID, handshake: HANDSHAKE });
        },
      }),
    );

    const facade = newFscpV2(glue, OWNER);
    const result = await facade.establishOutbound(RECIPIENT_BUNDLE);

    expect(sentBundle).toBe(JSON.stringify(RECIPIENT_BUNDLE));
    expect(sentOneTimePreKeyId).toBeNull();
    expect(result).toEqual({ sessionId: SESSION_ID, handshake: HANDSHAKE });
  });

  it("passes an explicit one-time pre-key id through", async () => {
    const stats = freshStats();
    let oneTimePreKeyId: string | null = null;
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        established: (_bundleJson, id) => {
          oneTimePreKeyId = id;
          return JSON.stringify({ sessionId: SESSION_ID, handshake: HANDSHAKE });
        },
      }),
    );

    await newFscpV2(glue, OWNER).establishOutbound(RECIPIENT_BUNDLE, "otp-1");

    expect(oneTimePreKeyId).toBe("otp-1");
  });

  it("rejects a malformed established answer with the malformed code", async () => {
    const answers = [
      JSON.stringify({ handshake: HANDSHAKE }),
      JSON.stringify({ sessionId: SESSION_ID }),
      JSON.stringify({
        sessionId: SESSION_ID,
        handshake: { ...HANDSHAKE, recipientSignedPreKeyId: 7 },
      }),
      "not-json",
    ];
    for (const answer of answers) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, established: () => answer }),
      );

      await expect(
        newFscpV2(glue, OWNER).establishOutbound(RECIPIENT_BUNDLE),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("maps a numeric bundle failure onto FscpV2FacadeError.code", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        established: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.bundle;
        },
      }),
    );

    await expect(newFscpV2(glue, OWNER).establishOutbound(RECIPIENT_BUNDLE)).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.bundle,
    });
  });
});

describe("establishInbound", () => {
  it("sends exactly the seven camelCase fields and returns the session id as-is", async () => {
    const stats = freshStats();
    let sent = "";
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        inbound: (requestJson) => {
          sent = requestJson;
          return SESSION_ID;
        },
      }),
    );

    const result = await newFscpV2(glue, OWNER).establishInbound(INBOUND_REQUEST);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(Object.keys(parsed)).toEqual([
      "senderUserUuid",
      "senderDeviceUuid",
      "senderKeyEpochId",
      "senderIdentityDhPublicKeyBase64Url",
      "handshake",
      "receivedSessionId",
      "initiatorRatchetDhPublicKeyBase64Url",
    ]);
    expect(parsed).toEqual({
      senderUserUuid: INBOUND_REQUEST.senderUserUuid,
      senderDeviceUuid: INBOUND_REQUEST.senderDeviceUuid,
      senderKeyEpochId: INBOUND_REQUEST.senderKeyEpochId,
      senderIdentityDhPublicKeyBase64Url: INBOUND_REQUEST.senderIdentityDhPublicKeyBase64Url,
      handshake: HANDSHAKE,
      receivedSessionId: INBOUND_REQUEST.receivedSessionId,
      initiatorRatchetDhPublicKeyBase64Url:
        INBOUND_REQUEST.initiatorRatchetDhPublicKeyBase64Url,
    });
    expect(result).toBe(SESSION_ID);
  });

  it("maps a numeric session failure onto FscpV2FacadeError.code", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        inbound: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.session;
        },
      }),
    );

    await expect(newFscpV2(glue, OWNER).establishInbound(INBOUND_REQUEST)).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.session,
    });
  });
});

describe("sendDm", () => {
  it("sends the fourteen camelCase fields with null optionals and returns the wire", async () => {
    const stats = freshStats();
    const wire = "fscp2:WIRE";
    let sent = "";
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        send: (requestJson) => {
          sent = requestJson;
          return wire;
        },
      }),
    );

    const result = await newFscpV2(glue, OWNER).sendDm(SEND_REQUEST);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(Object.keys(parsed)).toEqual([
      "conversationUuid",
      "keyEpochId",
      "messageUuid",
      "messageKeyId",
      "senderUserUuid",
      "senderDeviceUuid",
      "createdAt",
      "plaintext",
      "recipients",
      "senderDeviceKeyBundle",
      "frankTagBase64Url",
      "senderDevices",
      "receiverDevices",
      "senderOtherEpochDevices",
    ]);
    expect(parsed).toEqual({
      conversationUuid: SEND_REQUEST.conversationUuid,
      keyEpochId: SEND_REQUEST.keyEpochId,
      messageUuid: SEND_REQUEST.messageUuid,
      messageKeyId: SEND_REQUEST.messageKeyId,
      senderUserUuid: SEND_REQUEST.senderUserUuid,
      senderDeviceUuid: SEND_REQUEST.senderDeviceUuid,
      createdAt: SEND_REQUEST.createdAt,
      plaintext: { body: "hello" },
      recipients: [
        {
          userUuid: PEER,
          deviceUuid: PEER_DEVICE,
          recipientDeviceKeyId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
          sessionId: SESSION_ID,
          handshake: null,
        },
      ],
      senderDeviceKeyBundle: null,
      frankTagBase64Url: null,
      senderDevices: SEND_REQUEST.senderDevices,
      receiverDevices: SEND_REQUEST.receiverDevices,
      senderOtherEpochDevices: [],
    });
    expect(result).toBe(wire);
  });

  it("serializes a recipient handshake, the sender bundle and the frank tag", async () => {
    const stats = freshStats();
    let sent = "";
    const senderDeviceKeyBundle = {
      userUuid: OWNER,
      deviceKeyId: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
    };
    const request: FscpV2SendRequest = {
      ...SEND_REQUEST,
      recipients: [{ ...SEND_REQUEST.recipients[0], handshake: HANDSHAKE }],
      senderDeviceKeyBundle,
      frankTagBase64Url: "ZnJhbms",
    };
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        send: (requestJson) => {
          sent = requestJson;
          return "fscp2:WIRE";
        },
      }),
    );

    await newFscpV2(glue, OWNER).sendDm(request);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(parsed.recipients).toEqual([
      {
        userUuid: PEER,
        deviceUuid: PEER_DEVICE,
        recipientDeviceKeyId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        sessionId: SESSION_ID,
        handshake: {
          recipientDeviceKeyId: HANDSHAKE.recipientDeviceKeyId,
          recipientSignedPreKeyId: HANDSHAKE.recipientSignedPreKeyId,
          recipientOneTimePreKeyId: HANDSHAKE.recipientOneTimePreKeyId,
          ephemeralPublicKeyBase64Url: HANDSHAKE.ephemeralPublicKeyBase64Url,
          mlKemCiphertextBase64Url: HANDSHAKE.mlKemCiphertextBase64Url,
        },
      },
    ]);
    expect(parsed.senderDeviceKeyBundle).toEqual(senderDeviceKeyBundle);
    expect(parsed.frankTagBase64Url).toBe("ZnJhbms");
  });

  it("maps a numeric send failure onto FscpV2FacadeError.code", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        send: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.send;
        },
      }),
    );

    await expect(newFscpV2(glue, OWNER).sendDm(SEND_REQUEST)).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.send,
    });
  });
});

describe("receiveDm", () => {
  it("sends exactly the seven receive fields and parses all three outcomes", async () => {
    const cases = [
      { outcome: "opened", plaintextJson: '{"body":"hi"}' },
      { outcome: "stored", plaintextJson: '{"body":"hi"}' },
      { outcome: "dropped", plaintextJson: null },
    ] as const;

    for (const answer of cases) {
      let sent = "";
      const glue = makeGlue(
        makeV2Class(freshStats(), {
          durable: false,
          receive: (requestJson) => {
            sent = requestJson;
            return JSON.stringify(answer);
          },
        }),
      );

      const result = await newFscpV2(glue, OWNER).receiveDm(RECEIVE_REQUEST);

      const parsed = JSON.parse(sent) as Record<string, unknown>;
      expect(Object.keys(parsed)).toEqual([
        "wire",
        "senderUserUuid",
        "senderDeviceUuid",
        "senderDeviceStatus",
        "senderEpochCurrent",
        "senderBundleRevisionRetained",
        "receivedAtUnixSeconds",
      ]);
      expect(parsed).toEqual({
        wire: RECEIVE_REQUEST.wire,
        senderUserUuid: RECEIVE_REQUEST.senderUserUuid,
        senderDeviceUuid: RECEIVE_REQUEST.senderDeviceUuid,
        senderDeviceStatus: RECEIVE_REQUEST.senderDeviceStatus,
        senderEpochCurrent: RECEIVE_REQUEST.senderEpochCurrent,
        senderBundleRevisionRetained: RECEIVE_REQUEST.senderBundleRevisionRetained,
        receivedAtUnixSeconds: RECEIVE_REQUEST.receivedAtUnixSeconds,
      });
      expect(result).toEqual(answer);
    }
  });

  it("keeps a null plaintextJson for dropped", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        receive: () => JSON.stringify({ outcome: "dropped", plaintextJson: null }),
      }),
    );

    await expect(newFscpV2(glue, OWNER).receiveDm(RECEIVE_REQUEST)).resolves.toEqual({
      outcome: "dropped",
      plaintextJson: null,
    });
  });

  it("rejects an unknown outcome or a mistyped plaintextJson with the malformed code", async () => {
    const answers = [
      JSON.stringify({ outcome: "openedx", plaintextJson: null }),
      JSON.stringify({ outcome: "opened" }),
      JSON.stringify({ outcome: "opened", plaintextJson: 7 }),
      JSON.stringify(["opened"]),
      "not-json",
    ];
    for (const answer of answers) {
      const glue = makeGlue(makeV2Class(freshStats(), { durable: false, receive: () => answer }));

      await expect(newFscpV2(glue, OWNER).receiveDm(RECEIVE_REQUEST)).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("maps a numeric receive failure onto FscpV2FacadeError.code", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        receive: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.receive;
        },
      }),
    );

    await expect(newFscpV2(glue, OWNER).receiveDm(RECEIVE_REQUEST)).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.receive,
    });
  });
});

describe("receiveDmPreview", () => {
  it("sends exactly the seven receive fields and returns the checked answer shape", async () => {
    let sent = "";
    const answer: FscpV2CheckedReceiveOutcome = {
      outcome: "opened",
      plaintextJson: '{"body":"hi"}',
      identity: null,
      keyChangeWarning: false,
      resetVerifiedState: false,
      resetSafetyNumber: false,
    };
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        previewReceive: (requestJson) => {
          sent = requestJson;
          return JSON.stringify(answer);
        },
      }),
    );

    const result = await newFscpV2(glue, OWNER).receiveDmPreview(RECEIVE_REQUEST);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(Object.keys(parsed)).toEqual([
      "wire",
      "senderUserUuid",
      "senderDeviceUuid",
      "senderDeviceStatus",
      "senderEpochCurrent",
      "senderBundleRevisionRetained",
      "receivedAtUnixSeconds",
    ]);
    expect(parsed).toEqual({
      wire: RECEIVE_REQUEST.wire,
      senderUserUuid: RECEIVE_REQUEST.senderUserUuid,
      senderDeviceUuid: RECEIVE_REQUEST.senderDeviceUuid,
      senderDeviceStatus: RECEIVE_REQUEST.senderDeviceStatus,
      senderEpochCurrent: RECEIVE_REQUEST.senderEpochCurrent,
      senderBundleRevisionRetained: RECEIVE_REQUEST.senderBundleRevisionRetained,
      receivedAtUnixSeconds: RECEIVE_REQUEST.receivedAtUnixSeconds,
    });
    expect(result).toEqual(answer);
  });
});

describe("receiveDmChecked", () => {
  it("sends exactly the seven receive fields and parses opened, stored and dropped", async () => {
    const cases: readonly FscpV2CheckedReceiveOutcome[] = [
      {
        outcome: "opened",
        plaintextJson: '{"body":"hi"}',
        identity: null,
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      },
      {
        outcome: "stored",
        plaintextJson: '{"body":"hi"}',
        identity: null,
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      },
      {
        outcome: "dropped",
        plaintextJson: null,
        identity: null,
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      },
    ];

    for (const answer of cases) {
      let sent = "";
      const glue = makeGlue(
        makeV2Class(freshStats(), {
          durable: false,
          checkedReceive: (requestJson) => {
            sent = requestJson;
            return JSON.stringify(answer);
          },
        }),
      );

      const result = await newFscpV2(glue, OWNER).receiveDmChecked(RECEIVE_REQUEST);

      const parsed = JSON.parse(sent) as Record<string, unknown>;
      expect(Object.keys(parsed)).toEqual([
        "wire",
        "senderUserUuid",
        "senderDeviceUuid",
        "senderDeviceStatus",
        "senderEpochCurrent",
        "senderBundleRevisionRetained",
        "receivedAtUnixSeconds",
      ]);
      expect(parsed).toEqual({
        wire: RECEIVE_REQUEST.wire,
        senderUserUuid: RECEIVE_REQUEST.senderUserUuid,
        senderDeviceUuid: RECEIVE_REQUEST.senderDeviceUuid,
        senderDeviceStatus: RECEIVE_REQUEST.senderDeviceStatus,
        senderEpochCurrent: RECEIVE_REQUEST.senderEpochCurrent,
        senderBundleRevisionRetained: RECEIVE_REQUEST.senderBundleRevisionRetained,
        receivedAtUnixSeconds: RECEIVE_REQUEST.receivedAtUnixSeconds,
      });
      expect(result).toEqual(answer);
    }
  });

  it("parses bound, firstContact and absent identity with the flags each verdict implies", async () => {
    const cases: readonly FscpV2CheckedReceiveOutcome[] = [
      {
        outcome: "opened",
        plaintextJson: '{"body":"hi"}',
        identity: "bound",
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      },
      {
        outcome: "opened",
        plaintextJson: '{"body":"hi"}',
        identity: "firstContact",
        keyChangeWarning: true,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      },
      {
        outcome: "opened",
        plaintextJson: '{"body":"hi"}',
        identity: null,
        keyChangeWarning: false,
        resetVerifiedState: false,
        resetSafetyNumber: false,
      },
    ];

    for (const answer of cases) {
      const glue = makeGlue(
        makeV2Class(freshStats(), {
          durable: false,
          checkedReceive: () => JSON.stringify(answer),
        }),
      );

      await expect(
        newFscpV2(glue, OWNER).receiveDmChecked(RECEIVE_REQUEST),
      ).resolves.toEqual(answer);
    }
  });

  it("rejects a missing/extra key, a wrong type, an unknown verdict and inconsistent flags", async () => {
    const base = {
      outcome: "opened",
      plaintextJson: '{"body":"hi"}',
      identity: "bound",
      keyChangeWarning: false,
      resetVerifiedState: false,
      resetSafetyNumber: false,
    };
    const answers = [
      JSON.stringify({ ...base, extra: true }),
      JSON.stringify({
        outcome: base.outcome,
        plaintextJson: base.plaintextJson,
        identity: base.identity,
        keyChangeWarning: base.keyChangeWarning,
        resetVerifiedState: base.resetVerifiedState,
      }),
      JSON.stringify({ ...base, outcome: "closed" }),
      JSON.stringify({ ...base, plaintextJson: 7 }),
      JSON.stringify({ ...base, identity: "rebound" }),
      JSON.stringify({ ...base, keyChangeWarning: "false" }),
      JSON.stringify({ ...base, resetVerifiedState: 0 }),
      JSON.stringify({ ...base, resetSafetyNumber: null }),
      JSON.stringify({ ...base, identity: null, keyChangeWarning: true }),
      JSON.stringify({ ...base, identity: "bound", resetSafetyNumber: true }),
      JSON.stringify({ ...base, identity: "firstContact" }),
      JSON.stringify({
        ...base,
        identity: "firstContact",
        keyChangeWarning: true,
        resetVerifiedState: true,
      }),
      JSON.stringify({
        ...base,
        identity: "firstContact",
        keyChangeWarning: true,
        resetSafetyNumber: true,
      }),
      "not-json",
      "[]",
    ];

    for (const answer of answers) {
      const glue = makeGlue(
        makeV2Class(freshStats(), {
          durable: false,
          checkedReceive: () => answer,
        }),
      );

      await expect(
        newFscpV2(glue, OWNER).receiveDmChecked(RECEIVE_REQUEST),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("maps the rebind glue error onto code 11 and keeps it off the decrypt text", async () => {
    expect(FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind).toBe(11);

    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        checkedReceive: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind;
        },
      }),
    );

    await expect(newFscpV2(glue, OWNER).receiveDmChecked(RECEIVE_REQUEST)).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: 11,
    });
    expect(fscpV2DecryptErrorText(FSCP_V2_FACADE_ERROR_CODES.senderIdentityRebind)).toBeNull();
  });

  it("keeps the other numeric codes unchanged", async () => {
    for (const code of [FSCP_V2_FACADE_ERROR_CODES.receive, FSCP_V2_FACADE_ERROR_CODES.malformed]) {
      const glue = makeGlue(
        makeV2Class(freshStats(), {
          durable: false,
          checkedReceive: () => {
            throw code;
          },
        }),
      );

      await expect(
        newFscpV2(glue, OWNER).receiveDmChecked(RECEIVE_REQUEST),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code,
      });
    }
  });
});

describe("retryPendingSend", () => {
  const MESSAGE_UUID = "99999999-9999-4999-8999-999999999999";
  const REGENERATED_MESSAGE_UUID = "99999999-9999-4999-8999-999999999998";
  const EXACT_WIRE = "fscp2:exact-stored-wire";

  it("passes (messageUuid, outcome, regeneratedMessageUuid) in order and parses a resend", async () => {
    const calls: Array<readonly [string, string, string]> = [];
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        retry: (messageUuid, outcome, regeneratedMessageUuid) => {
          calls.push([messageUuid, outcome, regeneratedMessageUuid] as const);
          return JSON.stringify({
            action: "retryPersistedWire",
            messageUuid,
            newMessageUuid: null,
            wire: EXACT_WIRE,
            code: null,
          });
        },
      }),
    );

    const action = await newFscpV2(glue, OWNER).retryPendingSend(
      MESSAGE_UUID,
      "transportFailure",
      REGENERATED_MESSAGE_UUID,
    );

    expect(calls).toEqual([[MESSAGE_UUID, "transportFailure", REGENERATED_MESSAGE_UUID]]);
    expect(action).toEqual({
      action: "retryPersistedWire",
      messageUuid: MESSAGE_UUID,
      newMessageUuid: null,
      wire: EXACT_WIRE,
      code: null,
    });
  });

  it("parses all four actions into their closed shape", async () => {
    const cases: ReadonlyArray<readonly [FscpV2SendRetryAction, FscpV2SendRetryAction]> = [
      [
        { action: "clearStored", messageUuid: MESSAGE_UUID, newMessageUuid: null, wire: null, code: null },
        { action: "clearStored", messageUuid: MESSAGE_UUID, newMessageUuid: null, wire: null, code: null },
      ],
      [
        {
          action: "retryPersistedWire",
          messageUuid: MESSAGE_UUID,
          newMessageUuid: null,
          wire: EXACT_WIRE,
          code: null,
        },
        {
          action: "retryPersistedWire",
          messageUuid: MESSAGE_UUID,
          newMessageUuid: null,
          wire: EXACT_WIRE,
          code: null,
        },
      ],
      [
        {
          action: "rebuild",
          messageUuid: MESSAGE_UUID,
          newMessageUuid: REGENERATED_MESSAGE_UUID,
          wire: null,
          code: null,
        },
        {
          action: "rebuild",
          messageUuid: MESSAGE_UUID,
          newMessageUuid: REGENERATED_MESSAGE_UUID,
          wire: null,
          code: null,
        },
      ],
      [
        {
          action: "fail",
          messageUuid: MESSAGE_UUID,
          newMessageUuid: null,
          wire: null,
          code: "message_uuid_conflict",
        },
        {
          action: "fail",
          messageUuid: MESSAGE_UUID,
          newMessageUuid: null,
          wire: null,
          code: "message_uuid_conflict",
        },
      ],
    ];

    for (const [answer, expected] of cases) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, retry: () => JSON.stringify(answer) }),
      );

      await expect(
        newFscpV2(glue, OWNER).retryPendingSend(
          MESSAGE_UUID,
          "transportFailure",
          REGENERATED_MESSAGE_UUID,
        ),
      ).resolves.toEqual(expected);
    }
  });

  it("rejects a malformed answer with the malformed code", async () => {
    const answers = [
      "not-json",
      JSON.stringify({
        action: "unknownAction",
        messageUuid: MESSAGE_UUID,
        newMessageUuid: null,
        wire: null,
        code: null,
      }),
      JSON.stringify({
        action: "retryPersistedWire",
        messageUuid: MESSAGE_UUID,
        newMessageUuid: null,
        wire: null,
        code: null,
      }),
      JSON.stringify({
        action: "rebuild",
        messageUuid: MESSAGE_UUID,
        newMessageUuid: null,
        wire: null,
        code: null,
      }),
      JSON.stringify({
        action: "fail",
        messageUuid: MESSAGE_UUID,
        newMessageUuid: null,
        wire: null,
        code: null,
      }),
      JSON.stringify({
        action: "clearStored",
        messageUuid: MESSAGE_UUID,
        newMessageUuid: null,
        wire: null,
        code: null,
        extra: true,
      }),
      JSON.stringify({ action: "clearStored", messageUuid: MESSAGE_UUID }),
      JSON.stringify({ action: "clearStored", messageUuid: 7, newMessageUuid: null, wire: null, code: null }),
    ];

    for (const answer of answers) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, retry: () => answer }),
      );

      await expect(
        newFscpV2(glue, OWNER).retryPendingSend(
          MESSAGE_UUID,
          "acked",
          REGENERATED_MESSAGE_UUID,
        ),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("maps a numeric outbox failure onto FscpV2FacadeError.code", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        retry: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.store;
        },
      }),
    );

    await expect(
      newFscpV2(glue, OWNER).retryPendingSend(
        MESSAGE_UUID,
        "transportFailure",
        REGENERATED_MESSAGE_UUID,
      ),
    ).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.store,
    });
  });
});

const NEW_PRIMARY_EPOCH = "00000000-0000-4000-8000-000000000101";
const IDEMPOTENCY_KEY = "00000000-0000-4000-8000-000000000102";
const UX_CONFIRMATION_ID = "00000000-0000-4000-8000-000000000103";
const RECOVERY_SESSION_ID = "00000000-0000-4000-8000-000000000104";
const STEP_UP_TOKEN = "step-up-token";
const GENESIS_DEVICE = "00000000-0000-4000-8000-000000000105";
const SIGNED_PRE_KEY = "00000000-0000-4000-8000-000000000106";
const ONE_TIME_PRE_KEY_A = "00000000-0000-4000-8000-000000000107";
const ONE_TIME_PRE_KEY_B = "00000000-0000-4000-8000-000000000108";
const BACKUP_KEY_ID = "00000000-0000-4000-8000-000000000109";
const CREATED_AT = "2026-12-05T00:00:00.000Z";
const UPDATED_AT = "2026-12-05T00:00:01.000Z";

/** The three optional-free shape: the serializer must emit `null` for both optionals. */
const BOOTSTRAP_REQUEST: FscpV2BootstrapRequest = {
  accountState: "notInitialized",
  newKeyEpochId: NEW_PRIMARY_EPOCH,
  idempotencyKey: IDEMPOTENCY_KEY,
  uxConfirmationId: UX_CONFIRMATION_ID,
  deviceUuid: GENESIS_DEVICE,
  signedPreKeyId: SIGNED_PRE_KEY,
  oneTimePreKeyIds: [ONE_TIME_PRE_KEY_A, ONE_TIME_PRE_KEY_B],
  passphrase: "correct horse battery staple",
  saltBase64Url: "c2FsdA",
  nonceBase64Url: "bm9uY2U",
  backupKeyId: BACKUP_KEY_ID,
  createdAt: CREATED_AT,
  updatedAt: UPDATED_AT,
};

describe("bootstrapEpoch", () => {
  it("sends exactly the fifteen closed fields with null optionals", async () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        bootstrap: () => JSON.stringify({ status: "bootstrapped", newKeyEpochId: NEW_PRIMARY_EPOCH }),
      }),
    );

    await newFscpV2(glue, OWNER).bootstrapEpoch(BOOTSTRAP_REQUEST);

    expect(stats.bootstraps[0]).toBe(
      '{"accountState":"notInitialized","newKeyEpochId":"00000000-0000-4000-8000-000000000101",' +
        '"idempotencyKey":"00000000-0000-4000-8000-000000000102",' +
        '"uxConfirmationId":"00000000-0000-4000-8000-000000000103",' +
        '"accountRecoverySessionId":null,"stepUpToken":null,' +
        '"deviceUuid":"00000000-0000-4000-8000-000000000105",' +
        '"signedPreKeyId":"00000000-0000-4000-8000-000000000106",' +
        '"oneTimePreKeyIds":["00000000-0000-4000-8000-000000000107",' +
        '"00000000-0000-4000-8000-000000000108"],' +
        '"passphrase":"correct horse battery staple","saltBase64Url":"c2FsdA",' +
        '"nonceBase64Url":"bm9uY2U",' +
        '"backupKeyId":"00000000-0000-4000-8000-000000000109",' +
        '"createdAt":"2026-12-05T00:00:00.000Z","updatedAt":"2026-12-05T00:00:01.000Z"}',
    );
  });

  it("keeps provided optionals and the one-time pre-key order", async () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        bootstrap: () => JSON.stringify({ status: "bootstrapped", newKeyEpochId: NEW_PRIMARY_EPOCH }),
      }),
    );
    const request: FscpV2BootstrapRequest = {
      ...BOOTSTRAP_REQUEST,
      accountState: "locked",
      accountRecoverySessionId: RECOVERY_SESSION_ID,
      stepUpToken: STEP_UP_TOKEN,
      oneTimePreKeyIds: [ONE_TIME_PRE_KEY_B, ONE_TIME_PRE_KEY_A],
    };

    await newFscpV2(glue, OWNER).bootstrapEpoch(request);

    const sent = stats.bootstraps[0];
    if (sent === undefined) throw new Error("expected one bootstrap request");
    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(Object.keys(parsed)).toHaveLength(15);
    expect(parsed.accountState).toBe("locked");
    expect(parsed.accountRecoverySessionId).toBe(RECOVERY_SESSION_ID);
    expect(parsed.stepUpToken).toBe(STEP_UP_TOKEN);
    expect(parsed.oneTimePreKeyIds).toEqual([ONE_TIME_PRE_KEY_B, ONE_TIME_PRE_KEY_A]);
  });

  it("parses a bootstrapped outcome", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        bootstrap: () => JSON.stringify({ status: "bootstrapped", newKeyEpochId: NEW_PRIMARY_EPOCH }),
      }),
    );

    const outcome: FscpV2BootstrapOutcome = await newFscpV2(glue, OWNER).bootstrapEpoch(
      BOOTSTRAP_REQUEST,
    );

    expect(outcome).toEqual({ status: "bootstrapped", newKeyEpochId: NEW_PRIMARY_EPOCH });
  });

  it("parses every rejected outcome code", async () => {
    const codes = [
      "notAllowed",
      "stepUpRequired",
      "revisionConflict",
      "epochMismatch",
      "identityConflict",
      "unsupportedVersion",
      "kdfNotAllowed",
      "unknown",
    ] as const;
    for (const code of codes) {
      const glue = makeGlue(
        makeV2Class(freshStats(), {
          durable: false,
          bootstrap: () => JSON.stringify({ status: "rejected", code }),
        }),
      );

      await expect(
        newFscpV2(glue, OWNER).bootstrapEpoch(BOOTSTRAP_REQUEST),
      ).resolves.toEqual({ status: "rejected", code });
    }
  });

  it("rejects anything outside the two closed outcome shapes with the malformed code", async () => {
    const answers = [
      "not-json",
      "null",
      "[]",
      JSON.stringify(["bootstrapped"]),
      JSON.stringify({ status: "done" }),
      JSON.stringify({ status: "bootstrapped" }),
      JSON.stringify({ status: "bootstrapped", newKeyEpochId: 7 }),
      JSON.stringify({ status: "bootstrapped", newKeyEpochId: NEW_PRIMARY_EPOCH, extra: true }),
      JSON.stringify({ status: "bootstrapped", newKeyEpochId: NEW_PRIMARY_EPOCH, code: "unknown" }),
      JSON.stringify({ status: "rejected" }),
      JSON.stringify({ status: "rejected", code: 7 }),
      JSON.stringify({ status: "rejected", code: "nope" }),
      JSON.stringify({ status: "rejected", code: "unknown", newKeyEpochId: NEW_PRIMARY_EPOCH }),
      JSON.stringify({ status: "rejected", code: "unknown", extra: true }),
    ];
    for (const answer of answers) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, bootstrap: () => answer }),
      );

      await expect(
        newFscpV2(glue, OWNER).bootstrapEpoch(BOOTSTRAP_REQUEST),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("maps the numeric bootstrap failure onto code 10", async () => {
    expect(FSCP_V2_FACADE_ERROR_CODES.bootstrap).toBe(10);
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        bootstrap: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.bootstrap;
        },
      }),
    );

    await expect(
      newFscpV2(glue, OWNER).bootstrapEpoch(BOOTSTRAP_REQUEST),
    ).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: 10,
    });
  });
});

describe("setTransport and discardPendingBootstrap", () => {
  it("installs the transport bridge through the glue", async () => {
    const glue = makeGlue(makeV2Class(freshStats(), { durable: false }));
    const facade = newFscpV2(glue, OWNER);
    const handler: FscpTransportHandler = async () => ({
      ok: true,
      body: { state: "ready" },
    });

    facade.setTransport(handler);

    const install = vi.mocked(glue.fscp_transport_set);
    expect(install).toHaveBeenCalledTimes(1);
    const bridge = install.mock.calls[0]?.[0];
    if (bridge === undefined) throw new Error("expected setTransport to install a callback");
    const answer = await bridge('{"op":"getE2eState"}');
    expect(JSON.parse(answer)).toEqual({ ok: true, body: { state: "ready" } });
  });

  it("forwards discardPendingBootstrap to the handle", async () => {
    const stats = freshStats();
    const facade = newFscpV2(makeGlue(makeV2Class(stats, { durable: false })), OWNER);

    await facade.discardPendingBootstrap();

    expect(stats.discards).toBe(1);
  });
});

/** Closed record the store answers for an own send; `wirePrefix` stays internal. */
const OWN_RECORD = {
  messageUuid: "99999999-9999-4999-8999-999999999999",
  conversationUuid: "77777777-7777-4777-8777-777777777777",
  wirePrefix: `fscp2:${"A".repeat(90)}`,
  createdAt: "2026-01-02T03:04:05.000Z",
  plaintext: {
    type: "blocks",
    version: 2,
    frankingKeyBase64Url: null,
    blocks: [{ kind: "text", body: "own hello" }],
    clientCreatedAt: "2026-01-02T03:04:05.000Z",
  },
};

describe("ownPlaintext", () => {
  it("parses the closed stored record from the uuid lookup and drops wirePrefix", async () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, { durable: false, ownUuid: () => JSON.stringify(OWN_RECORD) }),
    );

    const facade = newFscpV2(glue, OWNER);

    await expect(facade.ownPlaintext(OWN_RECORD.messageUuid)).resolves.toEqual({
      messageUuid: OWN_RECORD.messageUuid,
      conversationUuid: OWN_RECORD.conversationUuid,
      createdAt: OWN_RECORD.createdAt,
      plaintext: OWN_RECORD.plaintext,
    });
    expect(stats.ownUuidLookups).toEqual([OWN_RECORD.messageUuid]);
    expect(stats.ownWireLookups).toEqual([]);
  });

  it("reads the wire form through own_plaintext_for_wire", async () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, { durable: false, ownWire: () => JSON.stringify(OWN_RECORD) }),
    );

    const parsed = await newFscpV2(glue, OWNER).ownPlaintextForWire("fscp2:WIRE");

    expect(parsed?.messageUuid).toBe(OWN_RECORD.messageUuid);
    expect(stats.ownWireLookups).toEqual(["fscp2:WIRE"]);
    expect(stats.ownUuidLookups).toEqual([]);
  });

  it("returns null for the wasm None, crossing as null or undefined", async () => {
    for (const answer of [null, undefined]) {
      const stats = freshStats();
      const glue = makeGlue(
        makeV2Class(stats, { durable: false, ownUuid: () => answer, ownWire: () => answer }),
      );

      const facade = newFscpV2(glue, OWNER);

      await expect(facade.ownPlaintext(OWN_RECORD.messageUuid)).resolves.toBeNull();
      await expect(facade.ownPlaintextForWire("fscp2:WIRE")).resolves.toBeNull();
    }
  });

  it("rejects an extra or missing field, a non-array plaintext and a non-string id", async () => {
    const malformed = [
      JSON.stringify({ ...OWN_RECORD, extra: 1 }),
      JSON.stringify({
        messageUuid: OWN_RECORD.messageUuid,
        conversationUuid: OWN_RECORD.conversationUuid,
        createdAt: OWN_RECORD.createdAt,
        plaintext: OWN_RECORD.plaintext,
      }),
      JSON.stringify({ ...OWN_RECORD, messageUuid: 7 }),
      JSON.stringify({ ...OWN_RECORD, conversationUuid: null }),
      JSON.stringify({ ...OWN_RECORD, createdAt: undefined }),
      JSON.stringify({ ...OWN_RECORD, wirePrefix: 96 }),
      JSON.stringify({ ...OWN_RECORD, plaintext: [] }),
      JSON.stringify({ ...OWN_RECORD, plaintext: "blocks" }),
      JSON.stringify({ ...OWN_RECORD, plaintext: null }),
      "not-json",
    ];
    for (const answer of malformed) {
      const glue = makeGlue(makeV2Class(freshStats(), { durable: false, ownUuid: () => answer }));

      await expect(
        newFscpV2(glue, OWNER).ownPlaintext(OWN_RECORD.messageUuid),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("keeps the numeric store failure on the typed flow", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        ownUuid: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.store;
        },
      }),
    );

    await expect(
      newFscpV2(glue, OWNER).ownPlaintext(OWN_RECORD.messageUuid),
    ).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: FSCP_V2_FACADE_ERROR_CODES.store,
    });
  });
});

const APPROVE_REQUEST: FscpV2ApproveDeviceRequest = {
  userUuid: OWNER,
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  approverStatus: "active",
  newDeviceUuid: "00000000-0000-4000-8000-000000000002",
  newDeviceKeyId: "00000000-0000-4000-8000-000000000003",
  newDeviceSigningEd25519PublicKeyBase64Url: "bmV3LWVkMjU1MTk",
  newDeviceSigningMlDsa65PublicKeyBase64Url: "bmV3LW1sZHNhNjU",
};

const APPROVE_ANSWER: FscpV2ApproveDeviceRequestDto = {
  approvingDeviceUuid: SELF_DEVICE,
  newDeviceKeyId: APPROVE_REQUEST.newDeviceKeyId,
  newDeviceSigningEd25519PublicKeyBase64Url:
    APPROVE_REQUEST.newDeviceSigningEd25519PublicKeyBase64Url,
  newDeviceSigningMlDsa65PublicKeyBase64Url:
    APPROVE_REQUEST.newDeviceSigningMlDsa65PublicKeyBase64Url,
  approvalSignatureBase64Url: "YXBwcm92YWwtZWQyNTUxOQ",
  approvalMlDsa65SignatureBase64Url: "YXBwcm92YWwtbWxkc2E2NQ",
};

const D2D_TARGET_REQUEST: FscpV2D2dTargetRequest = {
  userUuid: OWNER,
  keyEpochId: "00000000-0000-4000-8000-000000000001",
  targetDeviceUuid: "00000000-0000-4000-8000-000000000002",
  targetDeviceKeyId: "00000000-0000-4000-8000-000000000003",
  targetBundle: {
    bundleRevision: 4,
    deviceKeyId: "00000000-0000-4000-8000-000000000003",
  },
  targetStatus: "pending",
  approveRecord: null,
  approverBundle: null,
  approverStatus: null,
};

const D2D_FILLED_TARGET_REQUEST: FscpV2D2dTargetRequest = {
  ...D2D_TARGET_REQUEST,
  approveRecord: { approvalSignatureBase64Url: APPROVE_ANSWER.approvalSignatureBase64Url },
  approverBundle: { deviceKeyId: "00000000-0000-4000-8000-0000000000ab" },
  approverStatus: "active",
};

const D2D_TARGET_PREPARED: FscpV2D2dTargetPrepared = {
  deviceUuid: D2D_TARGET_REQUEST.targetDeviceUuid,
  deviceKeyId: D2D_TARGET_REQUEST.targetDeviceKeyId,
  fingerprintHex: "0123456789abcdef",
};

const D2D_SEND_REQUEST: FscpV2D2dSendRequest = {
  ...D2D_TARGET_REQUEST,
  recoveryRequestId: "00000000-0000-4000-8000-000000000009",
  confirmationHex: "fedcba9876543210",
  trustedDeviceApprovalToken: null,
};

const D2D_ENVELOPE = {
  version: 2,
  recoveryRequestId: D2D_SEND_REQUEST.recoveryRequestId,
  envelopeId: "00000000-0000-4000-8000-0000000000aa",
  payload: { wrappedKey: "d3JhcHBlZC1rZXk" },
};

describe("approveDevice", () => {
  it("freezes the additive approve 12 and d2d 13 codes", () => {
    expect(FSCP_V2_FACADE_ERROR_CODES.approve).toBe(12);
    expect(FSCP_V2_FACADE_ERROR_CODES.d2d).toBe(13);
  });

  it("sends exactly the seven camelCase fields and parses the closed answer", () => {
    const stats = freshStats();
    let sent = "";
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        approve: (requestJson) => {
          sent = requestJson;
          return JSON.stringify(APPROVE_ANSWER);
        },
      }),
    );

    const result = newFscpV2(glue, OWNER).approveDevice(APPROVE_REQUEST);
    const parsed = JSON.parse(sent) as Record<string, unknown>;

    expect(Object.keys(parsed)).toEqual([
      "userUuid",
      "keyEpochId",
      "approverStatus",
      "newDeviceUuid",
      "newDeviceKeyId",
      "newDeviceSigningEd25519PublicKeyBase64Url",
      "newDeviceSigningMlDsa65PublicKeyBase64Url",
    ]);
    expect(parsed).toEqual({
      userUuid: APPROVE_REQUEST.userUuid,
      keyEpochId: APPROVE_REQUEST.keyEpochId,
      approverStatus: APPROVE_REQUEST.approverStatus,
      newDeviceUuid: APPROVE_REQUEST.newDeviceUuid,
      newDeviceKeyId: APPROVE_REQUEST.newDeviceKeyId,
      newDeviceSigningEd25519PublicKeyBase64Url:
        APPROVE_REQUEST.newDeviceSigningEd25519PublicKeyBase64Url,
      newDeviceSigningMlDsa65PublicKeyBase64Url:
        APPROVE_REQUEST.newDeviceSigningMlDsa65PublicKeyBase64Url,
    });
    expect(Object.keys(result)).toEqual([
      "approvingDeviceUuid",
      "newDeviceKeyId",
      "newDeviceSigningEd25519PublicKeyBase64Url",
      "newDeviceSigningMlDsa65PublicKeyBase64Url",
      "approvalSignatureBase64Url",
      "approvalMlDsa65SignatureBase64Url",
    ]);
    expect(result).toEqual(APPROVE_ANSWER);
    expect(stats.approveCalls).toEqual([sent]);
  });

  it("rejects a malformed, extra or missing answer field with the malformed code", () => {
    const missing = {
      approvingDeviceUuid: APPROVE_ANSWER.approvingDeviceUuid,
      newDeviceKeyId: APPROVE_ANSWER.newDeviceKeyId,
      newDeviceSigningEd25519PublicKeyBase64Url:
        APPROVE_ANSWER.newDeviceSigningEd25519PublicKeyBase64Url,
      newDeviceSigningMlDsa65PublicKeyBase64Url:
        APPROVE_ANSWER.newDeviceSigningMlDsa65PublicKeyBase64Url,
      approvalSignatureBase64Url: APPROVE_ANSWER.approvalSignatureBase64Url,
    };
    const answers = [
      "not-json",
      "[]",
      "null",
      "42",
      JSON.stringify({ ...APPROVE_ANSWER, extra: 1 }),
      JSON.stringify(missing),
      JSON.stringify({ ...APPROVE_ANSWER, newDeviceKeyId: 7 }),
      JSON.stringify({ ...APPROVE_ANSWER, approvalMlDsa65SignatureBase64Url: null }),
    ];
    for (const answer of answers) {
      const glue = makeGlue(makeV2Class(freshStats(), { durable: false, approve: () => answer }));

      expect(() => newFscpV2(glue, OWNER).approveDevice(APPROVE_REQUEST)).toThrowError(
        expect.objectContaining({
          name: "FscpV2FacadeError",
          code: FSCP_V2_FACADE_ERROR_CODES.malformed,
        }),
      );
    }
  });

  it("maps the numeric approve failure onto code 12", () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        approve: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.approve;
        },
      }),
    );

    expect(() => newFscpV2(glue, OWNER).approveDevice(APPROVE_REQUEST)).toThrowError(
      expect.objectContaining({
        name: "FscpV2FacadeError",
        code: 12,
      }),
    );
  });
});

describe("signDeviceProof", () => {
  const PROOF: FscpV2DeviceRequestProof = {
    deviceUuid: SELF_DEVICE,
    timestampUnixSeconds: 1_767_325_445,
    nonceBase64Url: "bm9uY2UtMTYtYnl0ZXM",
    ed25519SignatureBase64Url: "cHJvb2YtZWQyNTUxOQ",
    mlDsa65SignatureBase64Url: "cHJvb2YtbWxkc2E2NQ",
  };

  it("forwards method and pathAndQuery and parses the closed answer", () => {
    const stats = freshStats();
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        signDeviceProof: () => JSON.stringify(PROOF),
      }),
    );

    const result = newFscpV2(glue, OWNER).signDeviceProof(
      "GET",
      "/api/messaging/fscp/v2/devices/me?deviceUuid=abc",
    );

    expect(stats.signDeviceProofCalls).toEqual([
      ["GET", "/api/messaging/fscp/v2/devices/me?deviceUuid=abc"],
    ]);
    expect(Object.keys(result)).toEqual([
      "deviceUuid",
      "timestampUnixSeconds",
      "nonceBase64Url",
      "ed25519SignatureBase64Url",
      "mlDsa65SignatureBase64Url",
    ]);
    expect(result).toEqual(PROOF);
  });

  it("rejects a malformed, extra or missing answer field with the malformed code", () => {
    const missing = {
      deviceUuid: PROOF.deviceUuid,
      timestampUnixSeconds: PROOF.timestampUnixSeconds,
      nonceBase64Url: PROOF.nonceBase64Url,
      ed25519SignatureBase64Url: PROOF.ed25519SignatureBase64Url,
    };
    const answers = [
      "not-json",
      "[]",
      "null",
      "42",
      JSON.stringify({ ...PROOF, extra: 1 }),
      JSON.stringify(missing),
      JSON.stringify({ ...PROOF, deviceUuid: 7 }),
      JSON.stringify({ ...PROOF, timestampUnixSeconds: "1767325445" }),
      JSON.stringify({ ...PROOF, timestampUnixSeconds: 1.5 }),
      JSON.stringify({ ...PROOF, nonceBase64Url: null }),
      JSON.stringify({ ...PROOF, ed25519SignatureBase64Url: null }),
      JSON.stringify({ ...PROOF, mlDsa65SignatureBase64Url: 7 }),
    ];
    for (const answer of answers) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, signDeviceProof: () => answer }),
      );

      expect(() => newFscpV2(glue, OWNER).signDeviceProof("POST", "/api/messaging/x")).toThrowError(
        expect.objectContaining({
          name: "FscpV2FacadeError",
          code: FSCP_V2_FACADE_ERROR_CODES.malformed,
        }),
      );
    }
  });

  it("maps the numeric missing-material failure onto code 9", () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        signDeviceProof: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.missingDeviceMaterial;
        },
      }),
    );

    expect(() => newFscpV2(glue, OWNER).signDeviceProof("POST", "/api/messaging/x")).toThrowError(
      expect.objectContaining({
        name: "FscpV2FacadeError",
        code: 9,
      }),
    );
  });
});

describe("prepareD2dTarget", () => {
  it("sends exactly the nine camelCase fields with explicit nulls and parses the answer", async () => {
    const stats = freshStats();
    let sent = "";
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        prepareD2d: (requestJson) => {
          sent = requestJson;
          return JSON.stringify(D2D_TARGET_PREPARED);
        },
      }),
    );

    const result = await newFscpV2(glue, OWNER).prepareD2dTarget(D2D_TARGET_REQUEST);
    const parsed = JSON.parse(sent) as Record<string, unknown>;

    expect(Object.keys(parsed)).toEqual([
      "userUuid",
      "keyEpochId",
      "targetDeviceUuid",
      "targetDeviceKeyId",
      "targetBundle",
      "targetStatus",
      "approveRecord",
      "approverBundle",
      "approverStatus",
    ]);
    expect(parsed).toEqual({
      userUuid: D2D_TARGET_REQUEST.userUuid,
      keyEpochId: D2D_TARGET_REQUEST.keyEpochId,
      targetDeviceUuid: D2D_TARGET_REQUEST.targetDeviceUuid,
      targetDeviceKeyId: D2D_TARGET_REQUEST.targetDeviceKeyId,
      targetBundle: D2D_TARGET_REQUEST.targetBundle,
      targetStatus: D2D_TARGET_REQUEST.targetStatus,
      approveRecord: null,
      approverBundle: null,
      approverStatus: null,
    });
    expect(Object.keys(result)).toEqual(["deviceUuid", "deviceKeyId", "fingerprintHex"]);
    expect(result).toEqual(D2D_TARGET_PREPARED);
    expect(stats.prepareD2dCalls).toEqual([sent]);
  });

  it("keeps provided approve record, approver bundle and approver status", async () => {
    let sent = "";
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        prepareD2d: (requestJson) => {
          sent = requestJson;
          return JSON.stringify(D2D_TARGET_PREPARED);
        },
      }),
    );

    await newFscpV2(glue, OWNER).prepareD2dTarget(D2D_FILLED_TARGET_REQUEST);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(Object.keys(parsed)).toHaveLength(9);
    expect(parsed).toEqual({
      userUuid: D2D_FILLED_TARGET_REQUEST.userUuid,
      keyEpochId: D2D_FILLED_TARGET_REQUEST.keyEpochId,
      targetDeviceUuid: D2D_FILLED_TARGET_REQUEST.targetDeviceUuid,
      targetDeviceKeyId: D2D_FILLED_TARGET_REQUEST.targetDeviceKeyId,
      targetBundle: D2D_FILLED_TARGET_REQUEST.targetBundle,
      targetStatus: D2D_FILLED_TARGET_REQUEST.targetStatus,
      approveRecord: D2D_FILLED_TARGET_REQUEST.approveRecord,
      approverBundle: D2D_FILLED_TARGET_REQUEST.approverBundle,
      approverStatus: D2D_FILLED_TARGET_REQUEST.approverStatus,
    });
  });

  it("rejects a non-plain target or nullable object before calling the handle", async () => {
    const invalidRequests: unknown[] = [
      { ...D2D_TARGET_REQUEST, targetBundle: [] },
      { ...D2D_TARGET_REQUEST, targetBundle: null },
      { ...D2D_TARGET_REQUEST, targetBundle: "bundle" },
      { ...D2D_TARGET_REQUEST, approveRecord: [] },
      { ...D2D_TARGET_REQUEST, approveRecord: "record" },
      { ...D2D_TARGET_REQUEST, approverBundle: [] },
      { ...D2D_TARGET_REQUEST, approverBundle: undefined },
    ];
    for (const invalid of invalidRequests) {
      const stats = freshStats();
      const glue = makeGlue(
        makeV2Class(stats, {
          durable: false,
          prepareD2d: () => JSON.stringify(D2D_TARGET_PREPARED),
        }),
      );

      await expect(
        newFscpV2(glue, OWNER).prepareD2dTarget(invalid as FscpV2D2dTargetRequest),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
      expect(stats.prepareD2dCalls).toEqual([]);
    }
  });

  it("rejects a malformed, extra or missing answer field with the malformed code", async () => {
    const answers = [
      "not-json",
      "[]",
      "null",
      "42",
      JSON.stringify({ ...D2D_TARGET_PREPARED, extra: 1 }),
      JSON.stringify({ deviceUuid: D2D_TARGET_PREPARED.deviceUuid }),
      JSON.stringify({ ...D2D_TARGET_PREPARED, fingerprintHex: null }),
      JSON.stringify({ ...D2D_TARGET_PREPARED, deviceKeyId: 9 }),
    ];
    for (const answer of answers) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, prepareD2d: () => answer }),
      );

      await expect(
        newFscpV2(glue, OWNER).prepareD2dTarget(D2D_TARGET_REQUEST),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("maps the numeric d2d failure onto code 13", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        prepareD2d: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.d2d;
        },
      }),
    );

    await expect(
      newFscpV2(glue, OWNER).prepareD2dTarget(D2D_TARGET_REQUEST),
    ).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: 13,
    });
  });
});

describe("sendD2dRecovery", () => {
  it("sends exactly the twelve camelCase fields with an explicit null token and parses the envelope", async () => {
    const stats = freshStats();
    let sent = "";
    const glue = makeGlue(
      makeV2Class(stats, {
        durable: false,
        sendD2d: (requestJson) => {
          sent = requestJson;
          return JSON.stringify(D2D_ENVELOPE);
        },
      }),
    );

    const result = await newFscpV2(glue, OWNER).sendD2dRecovery(D2D_SEND_REQUEST);
    const parsed = JSON.parse(sent) as Record<string, unknown>;

    expect(Object.keys(parsed)).toEqual([
      "userUuid",
      "keyEpochId",
      "targetDeviceUuid",
      "targetDeviceKeyId",
      "targetBundle",
      "targetStatus",
      "approveRecord",
      "approverBundle",
      "approverStatus",
      "recoveryRequestId",
      "confirmationHex",
      "trustedDeviceApprovalToken",
    ]);
    expect(parsed).toEqual({
      userUuid: D2D_SEND_REQUEST.userUuid,
      keyEpochId: D2D_SEND_REQUEST.keyEpochId,
      targetDeviceUuid: D2D_SEND_REQUEST.targetDeviceUuid,
      targetDeviceKeyId: D2D_SEND_REQUEST.targetDeviceKeyId,
      targetBundle: D2D_SEND_REQUEST.targetBundle,
      targetStatus: D2D_SEND_REQUEST.targetStatus,
      approveRecord: null,
      approverBundle: null,
      approverStatus: null,
      recoveryRequestId: D2D_SEND_REQUEST.recoveryRequestId,
      confirmationHex: D2D_SEND_REQUEST.confirmationHex,
      trustedDeviceApprovalToken: null,
    });
    expect(result).toEqual(D2D_ENVELOPE);
    expect(Object.keys(result)).toEqual(Object.keys(D2D_ENVELOPE));
    expect(stats.sendD2dCalls).toEqual([sent]);
  });

  it("emits a provided approval token and the provided nullable fields", async () => {
    let sent = "";
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        sendD2d: (requestJson) => {
          sent = requestJson;
          return JSON.stringify(D2D_ENVELOPE);
        },
      }),
    );
    const request: FscpV2D2dSendRequest = {
      ...D2D_FILLED_TARGET_REQUEST,
      recoveryRequestId: D2D_SEND_REQUEST.recoveryRequestId,
      confirmationHex: D2D_SEND_REQUEST.confirmationHex,
      trustedDeviceApprovalToken: "approval-token",
    };

    await newFscpV2(glue, OWNER).sendD2dRecovery(request);

    const parsed = JSON.parse(sent) as Record<string, unknown>;
    expect(Object.keys(parsed)).toHaveLength(12);
    expect(parsed).toEqual({
      userUuid: request.userUuid,
      keyEpochId: request.keyEpochId,
      targetDeviceUuid: request.targetDeviceUuid,
      targetDeviceKeyId: request.targetDeviceKeyId,
      targetBundle: request.targetBundle,
      targetStatus: request.targetStatus,
      approveRecord: request.approveRecord,
      approverBundle: request.approverBundle,
      approverStatus: request.approverStatus,
      recoveryRequestId: request.recoveryRequestId,
      confirmationHex: request.confirmationHex,
      trustedDeviceApprovalToken: "approval-token",
    });
  });

  it("rejects a non-object envelope with the malformed code", async () => {
    for (const answer of ["not-json", "[]", "null", "42", '"fscp2:WIRE"']) {
      const glue = makeGlue(
        makeV2Class(freshStats(), { durable: false, sendD2d: () => answer }),
      );

      await expect(
        newFscpV2(glue, OWNER).sendD2dRecovery(D2D_SEND_REQUEST),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
    }
  });

  it("rejects a non-plain target object or absent token before calling the handle", async () => {
    const invalidRequests: unknown[] = [
      { ...D2D_SEND_REQUEST, targetBundle: [] },
      { ...D2D_SEND_REQUEST, approveRecord: [] },
      { ...D2D_SEND_REQUEST, trustedDeviceApprovalToken: undefined },
    ];
    for (const invalid of invalidRequests) {
      const stats = freshStats();
      const glue = makeGlue(
        makeV2Class(stats, { durable: false, sendD2d: () => JSON.stringify(D2D_ENVELOPE) }),
      );

      await expect(
        newFscpV2(glue, OWNER).sendD2dRecovery(invalid as FscpV2D2dSendRequest),
      ).rejects.toMatchObject({
        name: "FscpV2FacadeError",
        code: FSCP_V2_FACADE_ERROR_CODES.malformed,
      });
      expect(stats.sendD2dCalls).toEqual([]);
    }
  });

  it("maps the numeric d2d failure onto code 13", async () => {
    const glue = makeGlue(
      makeV2Class(freshStats(), {
        durable: false,
        sendD2d: () => {
          throw FSCP_V2_FACADE_ERROR_CODES.d2d;
        },
      }),
    );

    await expect(
      newFscpV2(glue, OWNER).sendD2dRecovery(D2D_SEND_REQUEST),
    ).rejects.toMatchObject({
      name: "FscpV2FacadeError",
      code: 13,
    });
  });
});
