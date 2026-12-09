import {
  decryptGroupMessageWire,
  decryptMessageWire,
  isFscpWirePayload,
  type FscpGroupDecryptedMessage,
  type FscpLocalMaterial,
  type FscpMessagePlaintext,
} from "@flora/client-core/fscp";
import { afterEach, describe, expect, it, vi } from "vitest";

import { decryptThreadWirePlaintext } from "./group_thread_crypto";

/**
 * Only the two decrypt helpers are replaced: the real predicates and wire prefixes stay in place,
 * so the test exercises the guard against the FSCP SoT and proves the v1 helpers are never reached.
 */
vi.mock("@flora/client-core/fscp", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@flora/client-core/fscp")>();
  return {
    ...actual,
    decryptGroupMessageWire: vi.fn(),
    decryptMessageWire: vi.fn(),
  };
});

const VIEWER = "11111111-1111-4111-8111-111111111111";
const DM_WIRE = "fscp1:AAECAwQFBgc";
const GROUP_WIRE = "fscpg1:AAECAwQFBgc";
const V2_WIRE = "fscp2:AAECAwQFBgc";

const MATERIAL: FscpLocalMaterial = {
  agreementPrivateKey: new Uint8Array(32),
  signingPrivateKey: new Uint8Array(64),
  deviceUuidFromServer: null,
};

const PLAIN: FscpMessagePlaintext = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "hello" }],
  clientCreatedAt: "2026-12-09T00:00:00.000Z",
};

const GROUP_DECRYPTED: FscpGroupDecryptedMessage = {
  plaintext: PLAIN,
  conversationUuid: "22222222-2222-4222-8222-222222222222",
  messageUuid: "33333333-3333-4333-8333-333333333333",
  senderUserUuid: "44444444-4444-4444-8444-444444444444",
  createdAt: "2026-12-09T00:00:00.000Z",
};

const decryptDm = vi.mocked(decryptMessageWire);
const decryptGroup = vi.mocked(decryptGroupMessageWire);

afterEach(() => {
  vi.clearAllMocks();
});

/** Await a call that must reject and return the thrown error. */
async function captureError(promise: Promise<unknown>): Promise<Error> {
  try {
    await promise;
  } catch (error) {
    expect(error).toBeInstanceOf(Error);
    if (!(error instanceof Error)) throw error;
    return error;
  }
  throw new Error("expected the call to reject");
}

describe("decryptThreadWirePlaintext v2 guard", () => {
  it("rejects fscp2: wires before any v1 decrypt helper, even though the shared predicate accepts them", async () => {
    expect(isFscpWirePayload(V2_WIRE)).toBe(true);

    const error = await captureError(
      decryptThreadWirePlaintext({ wire: V2_WIRE, viewerUserUuid: VIEWER, material: MATERIAL }),
    );

    expect(error.message).toBe("FCS-2 wire requires the v2 receive path.");
    expect(decryptDm).not.toHaveBeenCalled();
    expect(decryptGroup).not.toHaveBeenCalled();
  });

  it("rejects fscp2: regardless of padding or a v1-looking body", async () => {
    const wires = [
      `  ${V2_WIRE}  `,
      `\n\t${V2_WIRE}\r\n`,
      "fscp2:",
      "fscp2:fscp1:AAECAwQFBgc",
    ];

    for (const wire of wires) {
      const error = await captureError(
        decryptThreadWirePlaintext({ wire, viewerUserUuid: VIEWER, material: MATERIAL }),
      );

      expect(error.message).toBe("FCS-2 wire requires the v2 receive path.");
    }
    expect(decryptDm).not.toHaveBeenCalled();
    expect(decryptGroup).not.toHaveBeenCalled();
  });

  it("keeps the v1 DM path unchanged", async () => {
    decryptDm.mockResolvedValue(PLAIN);

    const plain = await decryptThreadWirePlaintext({
      wire: `  ${DM_WIRE}  `,
      viewerUserUuid: VIEWER,
      material: MATERIAL,
    });

    expect(plain).toBe(PLAIN);
    expect(decryptDm).toHaveBeenCalledTimes(1);
    expect(decryptDm).toHaveBeenCalledWith({
      wire: DM_WIRE,
      viewerUserUuid: VIEWER,
      agreementPrivateKey: MATERIAL.agreementPrivateKey,
    });
    expect(decryptGroup).not.toHaveBeenCalled();
  });

  it("keeps the v1 group path unchanged", async () => {
    decryptGroup.mockResolvedValue(GROUP_DECRYPTED);

    const plain = await decryptThreadWirePlaintext({
      wire: GROUP_WIRE,
      viewerUserUuid: VIEWER,
      material: MATERIAL,
    });

    expect(plain).toBe(PLAIN);
    expect(decryptGroup).toHaveBeenCalledTimes(1);
    expect(decryptGroup).toHaveBeenCalledWith({
      wire: GROUP_WIRE,
      viewerUserUuid: VIEWER,
      agreementPrivateKey: MATERIAL.agreementPrivateKey,
    });
    expect(decryptDm).not.toHaveBeenCalled();
  });

  it("keeps the unknown-format error for other wires", async () => {
    const error = await captureError(
      decryptThreadWirePlaintext({
        wire: "not-a-wire",
        viewerUserUuid: VIEWER,
        material: MATERIAL,
      }),
    );

    expect(error.message).toBe("Неизвестный формат шифрованного сообщения.");
    expect(decryptDm).not.toHaveBeenCalled();
    expect(decryptGroup).not.toHaveBeenCalled();
  });
});
