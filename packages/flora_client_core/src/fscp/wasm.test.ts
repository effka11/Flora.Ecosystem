import { describe, expect, it, vi } from "vitest";

import {
  FSCP_DECRYPT_ERROR_CODES,
  FSCP_DECRYPT_ERROR_TEXT,
  FSCP_FACADE_ABI_VERSION,
  FSCP_FACADE_ERROR_CODES,
  FSCP_REPLAY_VERDICTS,
  FSCP_WASM_MODULE_PATH,
  FscpFacadeError,
  fscpDecryptErrorText,
  initFscpFacade,
  type FscpOpenedPlaintext,
  type FscpReplayIdentity,
  type FscpSessionState,
  type FscpWasmGlue,
  type FscpWasmReplayGate,
} from "./wasm.js";

/**
 * Frozen v1 DM wire produced by the Rust facade builder
 * (`flora_client_web/src/web/fscp_facade.rs`, test `the_builder_produces_the_frozen_v1_wire`:
 * counter RNG, sender/receiver ids above, body `golden`). The wrapper must never rewrite a wire.
 */
const FSCP_GOLDEN_DM_WIRE_V1 = "fscp1:eyJ2ZXJzaW9uIjoxLCJtZXNzYWdlVXVpZCI6IjQ0NDQ0NDQ0LTQ0NDQtNDQ0NC04NDQ0LTQ0NDQ0NDQ0NDQ0NCIsImNvbnZlcnNhdGlvblV1aWQiOiI1MmFiZmYyYy0wMDY0LTU3NDAtODA2Mi1lNGQ3MmE3ZjZjNWYiLCJrZXlFcG9jaElkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIiwic2VuZGVyVXNlclV1aWQiOiIxMTExMTExMS0xMTExLTQxMTEtODExMS0xMTExMTExMTExMTEiLCJzZW5kZXJEZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwibWVzc2FnZUtleUlkIjoiNTU1NTU1NTUtNTU1NS00NTU1LTg1NTUtNTU1NTU1NTU1NTU1IiwiY3JlYXRlZEF0IjoiMjAyNi0xMS0yOVQxMjowMDowMC4wMDBaIiwiY2lwaGVydGV4dEJhc2U2NFVybCI6IldKY1BEVFRQbEJiR25FN3dlbmZaa04wRFRrNVk0WVItOG4wQTBabFo3UEtjWm1qZ3hhMDI0VVd1YldISlVBRExGNDFlX1YyLWhVQmZUMkRlUlRuWkduYUJHSkkxYTdVaDdNUVNGdk40d3VkLTBRcGtFREljalNvcTdlWmxOZlQ2LW1WclFfZE13cUNidkNiaWNQWE9BVVVFd0o5N3hHU0RMSnFHZmhPRXlfMVNISWR1TU5RV0ctaUlUZnBpMUJFcWxDcGxaTGpwSDN5YjVLVHU5RDVGbjhNQWQ3U3l3UzdMVjdvTTItWUoyQ1c5TmI0V2xMOVVJTjFmTGlyQmVJTlB5YXJ1ck1lRjdGREZlSlBSdlYzX2FMc1J5ODEzWGJkVVdZN0piQjR3N2tKWlVZQkNjOVJ2bFVNOGlPWEFIb3NUTVViN2ZSbXgwUG83bEROOWhMYlVMRS1LSTBzeDYyWmg0eWViNm5lZ3hFcyIsImFlYWQiOnsibmFtZSI6InhjaGFjaGEyMC1wb2x5MTMwNSIsIm5vbmNlQmFzZTY0VXJsIjoicGdzZEV4bGI1R2g5bHlBaUxPaGdvRkpLZEY0TkhGckwifSwicmVjaXBpZW50cyI6W3sidXNlclV1aWQiOiIxMTExMTExMS0xMTExLTQxMTEtODExMS0xMTExMTExMTExMTEiLCJkZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwicmVjaXBpZW50S2V5RW52ZWxvcGUiOnsidmVyc2lvbiI6MSwiYWxnb3JpdGhtIjoieDI1NTE5LWhrZGYteGNoYWNoYTIwcG9seTEzMDUiLCJlcGhlbWVyYWxQdWJsaWNLZXlCYXNlNjRVcmwiOiJJN0NNbWtlQlFUa2hNLTZGNGNwQjZtTGN6c2FmdFJGdG9IRTRBYlJiaEhVIiwicmVjaXBpZW50QWdyZWVtZW50UHVibGljS2V5SWQiOiI0NDYxODg0MC0zMWMzLTU0YWItOWRhMS1iMmYwMDFhYjEwZDAiLCJwcmVLZXlJZCI6bnVsbCwic2FsdEJhc2U2NFVybCI6ImJpQkJ3ZmdWQXlFR3JlNWNKY2d6a0F5d2R2ZGFwNWFhX0VXMXNLblNuLXciLCJhZWFkIjp7Im5hbWUiOiJ4Y2hhY2hhMjAtcG9seTEzMDUiLCJub25jZUJhc2U2NFVybCI6IkhwV3VVblN0QXlBVnBRVXh2ZUFYRVl6VkxyVEdvY1hzIn0sImNpcGhlcnRleHRCYXNlNjRVcmwiOiJFQXM5SWEtSFo3T1VlRkE2cTdkT2ZhZW5oY0llaEoydmg0dnNBcy1sRGd2SklUVlduNmhsdU5pOHN5NWRKNi1wIn19LHsidXNlclV1aWQiOiIyMjIyMjIyMi0yMjIyLTQyMjItODIyMi0yMjIyMjIyMjIyMjIiLCJkZXZpY2VVdWlkIjoiMDAwMDAwMDAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAyIiwicmVjaXBpZW50S2V5RW52ZWxvcGUiOnsidmVyc2lvbiI6MSwiYWxnb3JpdGhtIjoieDI1NTE5LWhrZGYteGNoYWNoYTIwcG9seTEzMDUiLCJlcGhlbWVyYWxQdWJsaWNLZXlCYXNlNjRVcmwiOiJyOHZwSENZcUlGTTdtRzVxWVo5ejQ3aG5RdnVyMVFqM2dySmNScUFrY1RZIiwicmVjaXBpZW50QWdyZWVtZW50UHVibGljS2V5SWQiOiIzNmE1MzlmNy00NTA3LTVmYWMtOTZjNy1kODJhNmQ5OTY4MjYiLCJwcmVLZXlJZCI6bnVsbCwic2FsdEJhc2U2NFVybCI6InJ3TzlvVjFDV0FaajdCMWZ3SGFsWEVPNzgxZzIxeUVqTlBqdDNnTDlKamMiLCJhZWFkIjp7Im5hbWUiOiJ4Y2hhY2hhMjAtcG9seTEzMDUiLCJub25jZUJhc2U2NFVybCI6IjU2NEtIcUo4NEhvUkVhb2w5Nkh4UjFsVE9WcEl4RENyIn0sImNpcGhlcnRleHRCYXNlNjRVcmwiOiJBSFNOVno5eEctSVZsSVFpQ2stMUlYUF80ajkwb2d4XzQ4VGpBLXB4aGd1blVRck9lSUtSVTU4ZWlaLVV1empzIn19XSwic2VuZGVyU2lnbmluZ1B1YmxpY0tleUJhc2U2NFVybCI6Inp6Vkhmck55SEI4Ylp4Z1k2WDdmUDVya1dDeVllcVFBVjdIQ2pBUUNLeVEiLCJzZW5kZXJTaWduYXR1cmVCYXNlNjRVcmwiOiJpU0JtVUktTzNuUzNwYU1KR09CVURJYXBxeGRicXV0TWJKZ2VKTUlkQ25ocHcxMjd0ZkdFdkN5N2M4ZXBqaEVnNzQzVXctTEtsZGYxTnlpWWtoU1lCdyJ9";

const PLAINTEXT_FIXTURE = '{"type":"blocks","version":1,"blocks":[]}';

const IDENTITY: FscpReplayIdentity = {
  senderDeviceUuid: "00000000-0000-4000-8000-000000000002",
  messageUuid: "44444444-4444-4444-8444-444444444444",
  sessionId: "66666666-6666-4666-8666-666666666666",
  dhPublicBase64Url: "Wg8lBhcfAbWkQ5bYZUVBnYqRVNbkOkFXEfoV95IiNIc",
  ratchetN: 0,
};

type StateCalls = {
  open: unknown[][];
  build: unknown[][];
  persist: unknown[][];
  gated: unknown[][];
};

type StateOverrides = {
  open?: (wire: string) => string;
  build?: () => string;
  persist?: () => Promise<number>;
  gated?: () => string;
};

function fakeState(overrides: StateOverrides = {}): {
  state: FscpSessionState;
  calls: StateCalls;
} {
  const calls: StateCalls = { open: [], build: [], persist: [], gated: [] };
  const state = {
    free: () => undefined,
    openDmEnvelope: (...args: unknown[]) => {
      calls.open.push(args);
      return (overrides.open ?? (() => PLAINTEXT_FIXTURE))(args[0] as string);
    },
    buildDmEnvelope: (...args: unknown[]) => {
      calls.build.push(args);
      return (overrides.build ?? (() => FSCP_GOLDEN_DM_WIRE_V1))();
    },
    persistSessionState: (...args: unknown[]) => {
      calls.persist.push(args);
      return (overrides.persist ?? (async () => 1))();
    },
    openDmEnvelopeGated: (...args: unknown[]) => {
      calls.gated.push(args);
      return (
        overrides.gated ??
        (() => JSON.stringify({ verdict: "fresh", verdictCode: 0, plaintext: JSON.parse(PLAINTEXT_FIXTURE) }))
      )();
    },
  } as unknown as FscpSessionState;
  return { state, calls };
}

type GateCalls = {
  check: unknown[];
  stored: unknown[];
  record: unknown[];
};

function fakeGate(
  options: { check?: number; stored?: string | null; version?: number } = {},
): { gate: FscpWasmReplayGate; calls: GateCalls } {
  const calls: GateCalls = { check: [], stored: [], record: [] };
  const gate: FscpWasmReplayGate = {
    free: () => undefined,
    checkReplay: (replayIdentityJson: string) => {
      calls.check.push(replayIdentityJson);
      return options.check ?? FSCP_REPLAY_VERDICTS.fresh;
    },
    storedPlaintext: (replayIdentityJson: string) => {
      calls.stored.push(replayIdentityJson);
      return options.stored === undefined ? null : options.stored;
    },
    recordRatchetPosition: (replayIdentityJson: string) => {
      calls.record.push(replayIdentityJson);
    },
    version: () => options.version ?? 0,
  };
  return { gate, calls };
}

function glue(overrides: Partial<FscpWasmGlue> = {}): FscpWasmGlue {
  return {
    default: async () => undefined,
    fscp_abi_version: () => 2,
    fscp_import_session_state: () => fakeState().state,
    fscp_open_dm_envelope: () => PLAINTEXT_FIXTURE,
    fscp_safety_number: () => "hex",
    fscp_safety_number_v2: () => "hex",
    fscp_replay_gate_new: () => fakeGate().gate,
    FscpSessionState: function FscpSessionState() {},
    FscpReplayGate: function FscpReplayGate() {},
    ...overrides,
  };
}

describe("initFscpFacade", () => {
  it("loads the fscp artifact path and checks ABI v2", async () => {
    const loadModule = vi.fn(async () => glue());
    const facade = await initFscpFacade({ loadModule });

    expect(loadModule).toHaveBeenCalledWith(FSCP_WASM_MODULE_PATH);
    expect(FSCP_WASM_MODULE_PATH).toBe("/flora-client/fscp/flora_client_web.js");
    expect(FSCP_FACADE_ABI_VERSION).toBe(2);
    expect(facade.fscpAbiVersion()).toBe(2);
  });

  it("rejects an artifact that is not the fscp profile", async () => {
    await expect(
      initFscpFacade({
        loadModule: async () => ({ default: async () => undefined }) as unknown as FscpWasmGlue,
      }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });

  it("rejects an artifact without the replay gate export", async () => {
    const withoutGate = glue();
    const candidate = { ...withoutGate } as Record<string, unknown>;
    delete candidate.fscp_replay_gate_new;

    await expect(
      initFscpFacade({ loadModule: async () => candidate as unknown as FscpWasmGlue }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });

  it("rejects a fscp artifact built without the fcs2 feature", async () => {
    const withoutV2 = glue();
    const candidate = { ...withoutV2 } as Record<string, unknown>;
    delete candidate.fscp_safety_number_v2;

    await expect(
      initFscpFacade({ loadModule: async () => candidate as unknown as FscpWasmGlue }),
    ).rejects.toThrowError(/fcs2/);
  });

  it("rejects an unsupported ABI", async () => {
    await expect(
      initFscpFacade({ loadModule: async () => glue({ fscp_abi_version: () => 3 }) }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });
});

describe("session state", () => {
  it("imports the opaque state and exposes the v2 surface", async () => {
    const { state } = fakeState();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_import_session_state: () => state }),
    });

    expect(facade.importSessionState("profile-record")).toBe(state);
    expect(Object.keys(facade).sort()).toEqual([
      "buildDmEnvelope",
      "createReplayGate",
      "fscpAbiVersion",
      "importSessionState",
      "openDmEnvelope",
      "persistSessionState",
      "safetyNumber",
      "safetyNumberV2",
    ]);
    expect(Object.keys(state).sort()).toEqual([
      "buildDmEnvelope",
      "free",
      "openDmEnvelope",
      "openDmEnvelopeGated",
      "persistSessionState",
    ]);
    expect("exportSessionState" in facade).toBe(false);
    expect("exportSessionState" in state).toBe(false);
  });

  it("maps a numeric wasm throw onto the stable code", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_import_session_state: () => {
            throw FSCP_FACADE_ERROR_CODES.invalidSessionState;
          },
        }),
    });

    expect(() => facade.importSessionState("{}")).toThrowError(FscpFacadeError);
    try {
      facade.importSessionState("{}");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.invalidSessionState,
      );
    }
  });
});

describe("error codes and verdicts", () => {
  it("mirrors the frozen Rust codes 1..=22", () => {
    expect(FSCP_FACADE_ERROR_CODES).toEqual({
      invalidSessionState: 1,
      sessionStateSerialization: 2,
      notFscpWire: 3,
      malformedEnvelope: 4,
      signatureMissing: 5,
      signatureInvalid: 6,
      noRecipientEntry: 7,
      rkeUnwrapFailed: 8,
      bodyDecryptFailed: 9,
      malformedPlaintext: 10,
      senderMismatch: 11,
      invalidSafetyNumberInput: 12,
      invalidEnvelopeInput: 13,
      signingKeyUnavailable: 14,
      envelopeBuildFailed: 15,
      sealedStateUnavailable: 16,
      foreignSealedState: 17,
      replayStoreRequired: 18,
      replayIdentityConflict: 19,
      invalidReplayIdentity: 20,
      invalidOwner: 21,
      invalidSafetyNumberV2Input: 22,
    });
    expect(Object.values(FSCP_FACADE_ERROR_CODES).sort((a, b) => a - b)).toEqual([
      1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22,
    ]);
  });

  it("mirrors the frozen replay verdicts", () => {
    expect(FSCP_REPLAY_VERDICTS).toEqual({
      fresh: 0,
      exactStoredReplay: 1,
      duplicateWithoutStoredResult: 2,
    });
  });
});

describe("openDmEnvelope", () => {
  it("forwards the call and parses the plaintext", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const plaintext = facade.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
    });

    expect(plaintext.type).toBe("blocks");
    expect(plaintext.version).toBe(1);
    expect(calls.open).toEqual([["fscp1:wire", "viewer", "sender", undefined, false]]);
  });

  it("passes the optional device pin and archive flag", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    facade.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      expectedSenderDeviceUuid: "device",
      allowUnsignedLegacy: true,
    });

    expect(calls.open[0]).toEqual([
      "fscp1:wire",
      "viewer",
      "sender",
      "device",
      true,
    ]);
  });

  it("rejects a plaintext root of an unexpected shape", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({ open: () => "[]" });

    try {
      facade.openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
      });
      throw new Error("expected the facade to reject the plaintext");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.malformedPlaintext,
      );
    }
  });

  it("keeps extra plaintext fields", async () => {
    const plaintext: FscpOpenedPlaintext = {
      type: "blocks",
      version: 1,
      blocks: [],
      clientCreatedAt: "2026-11-29T12:00:00.000Z",
    };
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({ open: () => JSON.stringify(plaintext) });

    expect(
      facade.openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
      }),
    ).toEqual(plaintext);
  });
});

describe("buildDmEnvelope", () => {
  it("forwards the ids in ABI order and returns the frozen v1 wire unchanged", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    const wire = facade.buildDmEnvelope({
      state,
      senderUserUuid: "11111111-1111-4111-8111-111111111111",
      receiverUserUuid: "22222222-2222-4222-8222-222222222222",
      receiverAgreementPublicKeyBase64Url: "receiver-key",
      body: "golden",
      messageUuid: "44444444-4444-4444-8444-444444444444",
      messageKeyId: "55555555-5555-4555-8555-555555555555",
      createdAt: "2026-11-29T12:00:00.000Z",
    });

    expect(calls.build[0]).toEqual([
      "11111111-1111-4111-8111-111111111111",
      "22222222-2222-4222-8222-222222222222",
      "receiver-key",
      "golden",
      "44444444-4444-4444-8444-444444444444",
      "55555555-5555-4555-8555-555555555555",
      "2026-11-29T12:00:00.000Z",
    ]);
    expect(wire).toBe(FSCP_GOLDEN_DM_WIRE_V1);
    expect(wire.startsWith("fscp1:")).toBe(true);
    expect(wire).toHaveLength(3002);
  });

  it("defaults the message uuid, key id and timestamp from the host", async () => {
    const { state, calls } = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    facade.buildDmEnvelope({
      state,
      senderUserUuid: "sender",
      receiverUserUuid: "receiver",
      receiverAgreementPublicKeyBase64Url: "receiver-key",
      body: "body",
    });

    const [sender, receiver, key, body, messageUuid, messageKeyId, createdAt] =
      calls.build[0] as string[];
    expect([sender, receiver, key, body]).toEqual([
      "sender",
      "receiver",
      "receiver-key",
      "body",
    ]);
    expect(messageUuid).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/,
    );
    expect(messageKeyId).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/,
    );
    expect(Number.isNaN(Date.parse(createdAt))).toBe(false);
  });

  it("rejects a wire that is not fscp1", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({ build: () => "fscp2:future" });

    try {
      facade.buildDmEnvelope({
        state,
        senderUserUuid: "sender",
        receiverUserUuid: "receiver",
        receiverAgreementPublicKeyBase64Url: "receiver-key",
        body: "body",
      });
      throw new Error("expected the facade to reject the wire");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(FSCP_FACADE_ERROR_CODES.notFscpWire);
    }
  });

  it("maps a numeric wasm throw onto the stable build code", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({
      build: () => {
        throw FSCP_FACADE_ERROR_CODES.invalidEnvelopeInput;
      },
    });

    expect(() =>
      facade.buildDmEnvelope({
        state,
        senderUserUuid: "sender",
        receiverUserUuid: "receiver",
        receiverAgreementPublicKeyBase64Url: "receiver-key",
        body: "body",
      }),
    ).toThrowError(FscpFacadeError);
  });
});

describe("persistSessionState", () => {
  const SEALED_FIXTURE = JSON.stringify({
    version: 1,
    kind: "fscp.profile",
    revision: 2,
    keyId: "fscp-profile-dek-v1",
    aead: "aes256-gcm",
    nonce: [1, 2, 3],
    ciphertext: [4, 5, 6],
  });

  it("forwards the owner, profile and callback and resolves the revision", async () => {
    const { state, calls } = fakeState({
      persist: async () => 2,
    });
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const onSealed = vi.fn();

    const revision = await facade.persistSessionState({
      state,
      ownerUserUuid: "owner",
      profileId: "messaging.chat.flora-s.net.v1",
      onSealed,
    });

    expect(revision).toBe(2);
    expect(calls.persist[0]?.[0]).toBe("owner");
    expect(calls.persist[0]?.[1]).toBe("messaging.chat.flora-s.net.v1");
    expect(typeof calls.persist[0]?.[2]).toBe("function");
  });

  it("hands the callback the sealed payload verbatim and resolves only the revision", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const seen: string[] = [];
    // Stand in for the sealed writer: it calls the callback the wrapper forwarded, so the payload
    // the host sees is exactly the one Rust produced.
    const sealedState = {
      persistSessionState: async (
        _owner: string,
        _profile: string,
        onSealed: (sealedEnvelopeJson: string) => void,
      ) => {
        onSealed(SEALED_FIXTURE);
        return 2;
      },
    } as unknown as FscpSessionState;

    const revision = await facade.persistSessionState({
      state: sealedState,
      ownerUserUuid: "owner",
      profileId: "messaging.chat.flora-s.net.v1",
      onSealed: (sealed) => seen.push(sealed),
    });

    expect(seen).toEqual([SEALED_FIXTURE]);
    expect(revision).toBe(2);
    expect(JSON.parse(seen[0] ?? "{}")).toMatchObject({
      kind: "fscp.profile",
      revision: 2,
      keyId: "fscp-profile-dek-v1",
    });
    expect(JSON.parse(SEALED_FIXTURE)).not.toHaveProperty("agreementPrivateB64");
    expect(JSON.parse(SEALED_FIXTURE)).not.toHaveProperty("signingPrivateB64");
  });

  it("maps a rejected numeric code onto the stable code", async () => {
    const { state } = fakeState({
      persist: async () => {
        throw FSCP_FACADE_ERROR_CODES.foreignSealedState;
      },
    });
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    await expect(
      facade.persistSessionState({
        state,
        ownerUserUuid: "owner",
        profileId: "messaging.chat.flora-s.net.v1",
        onSealed: () => undefined,
      }),
    ).rejects.toMatchObject({
      name: "FscpFacadeError",
      code: FSCP_FACADE_ERROR_CODES.foreignSealedState,
    });
  });
});

describe("replay gate", () => {
  it("checks the identity JSON and returns the frozen verdict code", async () => {
    const { gate, calls } = fakeGate({ check: FSCP_REPLAY_VERDICTS.exactStoredReplay });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();

    const verdict = handle.checkReplay(IDENTITY);

    expect(verdict).toBe(FSCP_REPLAY_VERDICTS.exactStoredReplay);
    expect(calls.check).toEqual([JSON.stringify(IDENTITY)]);
  });

  it("rejects an unknown verdict number", async () => {
    const { gate } = fakeGate({ check: 9 });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();

    expect(() => handle.checkReplay(IDENTITY)).toThrowError(FscpFacadeError);
  });

  it("parses a stored plaintext and returns null when nothing is stored", async () => {
    const withStored = fakeGate({ stored: PLAINTEXT_FIXTURE });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => withStored.gate }),
    });
    const handle = facade.createReplayGate();
    expect(handle.storedPlaintext(IDENTITY)).toEqual(JSON.parse(PLAINTEXT_FIXTURE));

    const empty = fakeGate({ stored: null });
    const second = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => empty.gate }),
    });
    expect(second.createReplayGate().storedPlaintext(IDENTITY)).toBeNull();
  });

  it("records a consumed position and reports the version", async () => {
    const { gate, calls } = fakeGate({ version: 3 });
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();

    handle.recordRatchetPosition(IDENTITY);

    expect(calls.record).toEqual([JSON.stringify(IDENTITY)]);
    expect(handle.version()).toBe(3);
  });

  it("refuses to decrypt without a replay identity", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const handle = facade.createReplayGate();
    const { state, calls } = fakeState();

    try {
      handle.openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
        replayIdentity: undefined as unknown as FscpReplayIdentity,
      });
      throw new Error("expected the gate to refuse the call");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.replayStoreRequired,
      );
    }
    expect(calls.gated).toEqual([]);
  });

  it("forwards the gated open in ABI order and parses the verdict", async () => {
    const { gate } = fakeGate();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });
    const handle = facade.createReplayGate();
    const { state, calls } = fakeState();

    const result = handle.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      expectedSenderDeviceUuid: "device",
      replayIdentity: IDENTITY,
    });

    expect(calls.gated[0]?.slice(0, 6)).toEqual([
      "fscp1:wire",
      "viewer",
      "sender",
      "device",
      false,
      JSON.stringify(IDENTITY),
    ]);
    expect(calls.gated[0]?.[6]).toBe(gate);
    expect(result.verdict).toBe("fresh");
    expect(result.verdictCode).toBe(FSCP_REPLAY_VERDICTS.fresh);
    expect(result.plaintext).toEqual(JSON.parse(PLAINTEXT_FIXTURE));
  });

  it("rejects a duplicate verdict without plaintext, and a verdict/code mismatch", async () => {
    const { gate } = fakeGate();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_replay_gate_new: () => gate }),
    });

    const duplicate = fakeState({
      gated: () =>
        JSON.stringify({
          verdict: "duplicate_without_stored_result",
          verdictCode: FSCP_REPLAY_VERDICTS.duplicateWithoutStoredResult,
          plaintext: null,
        }),
    });
    const source = { state: duplicate.state, wire: "fscp1:wire" } as const;
    const result = facade.createReplayGate().openDmEnvelope({
      ...source,
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      replayIdentity: IDENTITY,
    });
    expect(result.verdict).toBe("duplicate_without_stored_result");
    expect(result.plaintext).toBeNull();

    const mismatched = fakeState({
      gated: () => JSON.stringify({ verdict: "fresh", verdictCode: 1, plaintext: null }),
    });
    expect(() =>
      facade.createReplayGate().openDmEnvelope({
        state: mismatched.state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
        replayIdentity: IDENTITY,
      }),
    ).toThrowError(FscpFacadeError);
  });

  it("rejects an unknown verdict name", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const { state } = fakeState({
      gated: () => JSON.stringify({ verdict: "replayed", verdictCode: 0, plaintext: null }),
    });

    expect(() =>
      facade.createReplayGate().openDmEnvelope({
        state,
        wire: "fscp1:wire",
        viewerUserUuid: "viewer",
        expectedSenderUserUuid: "sender",
        replayIdentity: IDENTITY,
      }),
    ).toThrowError(FscpFacadeError);
  });
});

describe("safetyNumber", () => {
  it("forwards the four inputs and returns the hex", async () => {
    const safety = vi.fn(() => "00677d");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_safety_number: safety }),
    });

    const hex = facade.safetyNumber({
      keyEpochId: "epoch",
      conversationUuid: "conversation",
      identityPublicKeyA: "key-a",
      identityPublicKeyB: "key-b",
    });

    expect(hex).toBe("00677d");
    expect(safety).toHaveBeenCalledWith("epoch", "conversation", "key-a", "key-b");
  });
});

describe("safetyNumberV2", () => {
  it("forwards both identity pairs in ABI order and returns the hex", async () => {
    const safety = vi.fn(() => "7b02f9");
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_safety_number_v2: safety }),
    });

    const hex = facade.safetyNumberV2({
      conversationUuid: "835f0ab8-b549-5557-8220-1624a95ea516",
      first: {
        userUuid: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
        keyEpochId: "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
        ed25519PublicKey: "ed-a",
        mlDsa65PublicKey: "ml-a",
      },
      second: {
        userUuid: "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
        keyEpochId: "ffffffff-ffff-4fff-8fff-ffffffffffff",
        ed25519PublicKey: "ed-b",
        mlDsa65PublicKey: "ml-b",
      },
    });

    expect(hex).toBe("7b02f9");
    expect(safety).toHaveBeenCalledWith(
      "835f0ab8-b549-5557-8220-1624a95ea516",
      "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
      "dddddddd-dddd-4ddd-8ddd-dddddddddddd",
      "ed-a",
      "ml-a",
      "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee",
      "ffffffff-ffff-4fff-8fff-ffffffffffff",
      "ed-b",
      "ml-b",
    );
  });

  it("maps a rejected identity onto the v2 safety code", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_safety_number_v2: () => {
            throw FSCP_FACADE_ERROR_CODES.invalidSafetyNumberV2Input;
          },
        }),
    });

    try {
      facade.safetyNumberV2({
        conversationUuid: "conversation",
        first: { userUuid: "a", keyEpochId: "e", ed25519PublicKey: "k", mlDsa65PublicKey: "m" },
        second: { userUuid: "b", keyEpochId: "e", ed25519PublicKey: "k", mlDsa65PublicKey: "m" },
      });
      throw new Error("expected the facade to reject the identities");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect((error as FscpFacadeError).code).toBe(
        FSCP_FACADE_ERROR_CODES.invalidSafetyNumberV2Input,
      );
    }
  });
});

describe("fscpDecryptErrorText", () => {
  const DECRYPT_CODES = [
    FSCP_FACADE_ERROR_CODES.notFscpWire,
    FSCP_FACADE_ERROR_CODES.malformedEnvelope,
    FSCP_FACADE_ERROR_CODES.signatureMissing,
    FSCP_FACADE_ERROR_CODES.signatureInvalid,
    FSCP_FACADE_ERROR_CODES.noRecipientEntry,
    FSCP_FACADE_ERROR_CODES.rkeUnwrapFailed,
    FSCP_FACADE_ERROR_CODES.bodyDecryptFailed,
    FSCP_FACADE_ERROR_CODES.malformedPlaintext,
    FSCP_FACADE_ERROR_CODES.senderMismatch,
  ] as const;

  it("returns the exact canonical text, with no em dash, brackets or period", () => {
    expect(FSCP_DECRYPT_ERROR_TEXT).toBe("Не удалось расшифровать");
    expect(FSCP_DECRYPT_ERROR_TEXT.includes("\u2014")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT.startsWith("[")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT.endsWith(".")).toBe(false);
    expect(FSCP_DECRYPT_ERROR_TEXT).toHaveLength(23);
  });

  it("maps every decrypt-class code to the canonical text", () => {
    expect(FSCP_DECRYPT_ERROR_CODES).toEqual([...DECRYPT_CODES]);
    for (const code of DECRYPT_CODES) {
      expect(fscpDecryptErrorText(code)).toBe("Не удалось расшифровать");
    }
  });

  it("leaves non-decrypt codes to their typed flows", () => {
    const typed = [
      FSCP_FACADE_ERROR_CODES.invalidSessionState,
      FSCP_FACADE_ERROR_CODES.sessionStateSerialization,
      FSCP_FACADE_ERROR_CODES.invalidSafetyNumberInput,
      FSCP_FACADE_ERROR_CODES.invalidEnvelopeInput,
      FSCP_FACADE_ERROR_CODES.signingKeyUnavailable,
      FSCP_FACADE_ERROR_CODES.envelopeBuildFailed,
      FSCP_FACADE_ERROR_CODES.sealedStateUnavailable,
      FSCP_FACADE_ERROR_CODES.foreignSealedState,
      FSCP_FACADE_ERROR_CODES.replayStoreRequired,
      FSCP_FACADE_ERROR_CODES.replayIdentityConflict,
      FSCP_FACADE_ERROR_CODES.invalidReplayIdentity,
      FSCP_FACADE_ERROR_CODES.invalidOwner,
      FSCP_FACADE_ERROR_CODES.invalidSafetyNumberV2Input,
    ];
    for (const code of typed) {
      expect(fscpDecryptErrorText(code)).toBeNull();
    }
    expect(fscpDecryptErrorText(null)).toBeNull();
    expect(fscpDecryptErrorText(undefined)).toBeNull();
    expect(fscpDecryptErrorText(999)).toBeNull();
  });

  it("accepts the code of a FscpFacadeError as-is", async () => {
    const facade = await initFscpFacade({
      loadModule: async () =>
        glue({
          fscp_import_session_state: () => {
            throw FSCP_FACADE_ERROR_CODES.signatureInvalid;
          },
        }),
    });

    try {
      facade.importSessionState("{}");
      throw new Error("expected the facade to reject the state");
    } catch (error) {
      expect(error).toBeInstanceOf(FscpFacadeError);
      expect(fscpDecryptErrorText((error as FscpFacadeError).code)).toBe(
        FSCP_DECRYPT_ERROR_TEXT,
      );
    }
  });
});
