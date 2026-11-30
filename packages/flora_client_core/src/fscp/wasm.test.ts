import { describe, expect, it, vi } from "vitest";

import {
  FSCP_FACADE_ERROR_CODES,
  FSCP_WASM_MODULE_PATH,
  FscpFacadeError,
  initFscpFacade,
  type FscpOpenedPlaintext,
  type FscpSessionState,
  type FscpWasmGlue,
} from "./wasm.js";

type FakeState = FscpSessionState;

function fakeState(
  open: (wire: string) => string = () => '{"type":"blocks","version":1,"blocks":[]}',
): FakeState & { lastOpen: unknown[] } {
  const calls: unknown[] = [];
  return {
    lastOpen: calls,
    free: () => undefined,
    openDmEnvelope: (...args) => {
      calls.push(args);
      return open(args[0]);
    },
  };
}

function glue(overrides: Partial<FscpWasmGlue> = {}): FscpWasmGlue {
  return {
    default: async () => undefined,
    fscp_abi_version: () => 1,
    fscp_import_session_state: () => fakeState(),
    fscp_open_dm_envelope: () => '{"type":"blocks","version":1,"blocks":[]}',
    fscp_safety_number: () => "hex",
    FscpSessionState: function FscpSessionState() {},
    ...overrides,
  };
}

describe("initFscpFacade", () => {
  it("loads the default artifact path and checks the ABI", async () => {
    const loadModule = vi.fn(async () => glue());
    const facade = await initFscpFacade({ loadModule });

    expect(loadModule).toHaveBeenCalledWith(FSCP_WASM_MODULE_PATH);
    expect(FSCP_WASM_MODULE_PATH).toBe("/flora-client/flora_client_web.js");
    expect(facade.fscpAbiVersion()).toBe(1);
  });

  it("rejects an artifact that is not the fscp profile", async () => {
    await expect(
      initFscpFacade({
        loadModule: async () => ({ default: async () => undefined }) as unknown as FscpWasmGlue,
      }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });

  it("rejects an unsupported ABI", async () => {
    await expect(
      initFscpFacade({ loadModule: async () => glue({ fscp_abi_version: () => 2 }) }),
    ).rejects.toMatchObject({ name: "FscpFacadeError", code: null });
  });
});

describe("session state", () => {
  it("imports the opaque state and exposes only the v1 read surface", async () => {
    const state = fakeState();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_import_session_state: () => state }),
    });

    expect(facade.importSessionState("profile-record")).toBe(state);
    expect(Object.keys(facade).sort()).toEqual([
      "fscpAbiVersion",
      "importSessionState",
      "openDmEnvelope",
      "safetyNumber",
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

describe("error codes", () => {
  it("mirrors the frozen Rust codes 1..=12", () => {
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
    });
    expect(Object.values(FSCP_FACADE_ERROR_CODES).sort((a, b) => a - b)).toEqual([
      1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
    ]);
  });
});

describe("openDmEnvelope", () => {
  it("forwards the call and parses the plaintext", async () => {
    const state = fakeState();
    const facade = await initFscpFacade({
      loadModule: async () => glue({ fscp_import_session_state: () => state }),
    });

    const plaintext = facade.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
    });

    expect(plaintext.type).toBe("blocks");
    expect(plaintext.version).toBe(1);
    expect(state.lastOpen).toEqual([
      ["fscp1:wire", "viewer", "sender", undefined, false],
    ]);
  });

  it("passes the optional device pin and archive flag", async () => {
    const state = fakeState();
    const facade = await initFscpFacade({ loadModule: async () => glue() });

    facade.openDmEnvelope({
      state,
      wire: "fscp1:wire",
      viewerUserUuid: "viewer",
      expectedSenderUserUuid: "sender",
      expectedSenderDeviceUuid: "device",
      allowUnsignedLegacy: true,
    });

    expect(state.lastOpen[0]).toEqual([
      "fscp1:wire",
      "viewer",
      "sender",
      "device",
      true,
    ]);
  });

  it("rejects a plaintext root of an unexpected shape", async () => {
    const facade = await initFscpFacade({ loadModule: async () => glue() });
    const state = fakeState(() => "[]");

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
    const state = fakeState(() => JSON.stringify(plaintext));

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
