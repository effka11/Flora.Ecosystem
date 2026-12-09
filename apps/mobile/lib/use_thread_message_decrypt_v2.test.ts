import type { MsgMessageDto } from "@flora/client-core/contracts";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { messageThreadCache, messageThreadDecryptCache } from "@/stores/message_thread_cache";
import {
  messageDecryptCacheKey,
  warmThreadDecryptRows,
} from "./use_thread_message_decrypt";

const CONVERSATION = "conv-1";
const VIEWER = "viewer-1";
const V1_WIRE = "fscp1:AAECAwQFBgc";
// base64url of `{"version":2,"senderUserUuid":"user-2","senderDeviceUuid":"dev-1"}`.
const V2_WIRE =
  "fscp2:eyJ2ZXJzaW9uIjoyLCJzZW5kZXJVc2VyVXVpZCI6InVzZXItMiIsInNlbmRlckRldmljZVV1aWQiOiJkZXYtMSJ9";

const PLAIN: FscpMessagePlaintext = {
  type: "blocks",
  version: 1,
  blocks: [{ kind: "text", body: "hello" }],
  clientCreatedAt: "2026-12-09T10:00:00.000Z",
};

type ReceiveV2Wire = (m: MsgMessageDto) => Promise<FscpMessagePlaintext | null>;
type DecryptWire = (wire: string, viewerUserUuid: string) => Promise<FscpMessagePlaintext>;

function message(messageUuid: string, encryptedPayload: string): MsgMessageDto {
  return {
    messageUuid,
    conversationUuid: CONVERSATION,
    senderUserUuid: "user-2",
    encryptedPayload,
    createdAt: "2026-12-09T10:00:00.000Z",
    isFromMe: false,
    isRead: false,
  };
}

function warmThread(
  messages: readonly MsgMessageDto[],
  options: {
    receiveV2Wire?: ReceiveV2Wire;
    decryptWirePlaintext?: DecryptWire;
  } = {},
): Promise<void> {
  return warmThreadDecryptRows({
    conversationUuid: CONVERSATION,
    messages,
    isGroupChat: false,
    viewerUserUuid: VIEWER,
    decryptWirePlaintext: options.decryptWirePlaintext ?? (async () => PLAIN),
    receiveV2Wire: options.receiveV2Wire,
    yieldBetweenSteps: async () => {},
  });
}

beforeEach(() => {
  messageThreadCache.clear();
});

describe("warmThreadDecryptRows v2 receive seam", () => {
  it("leaves a v2 row unresolved when the seam is absent", async () => {
    const m = message("m1", V2_WIRE);
    const decryptWirePlaintext = vi.fn<DecryptWire>(async () => PLAIN);

    await warmThread([m], { decryptWirePlaintext });

    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(m))).toBeUndefined();
    // Without the seam the v2 wire must never reach the v1 decrypt.
    expect(decryptWirePlaintext).not.toHaveBeenCalled();
  });

  it("writes the terminal ok row from the plaintext the seam returns", async () => {
    const m = message("m1", V2_WIRE);
    const receiveV2Wire = vi.fn<ReceiveV2Wire>(async () => PLAIN);
    const decryptWirePlaintext = vi.fn<DecryptWire>(async () => PLAIN);

    await warmThread([m], { receiveV2Wire, decryptWirePlaintext });

    const row = messageThreadDecryptCache.getMessage(messageDecryptCacheKey(m));
    expect(row?.decryptState).toBe("ok");
    expect(row?.text).toBe("hello");
    expect(receiveV2Wire).toHaveBeenCalledTimes(1);
    expect(receiveV2Wire).toHaveBeenCalledWith(m);
    expect(decryptWirePlaintext).not.toHaveBeenCalled();
  });

  it("writes no terminal row when the seam returns null", async () => {
    const m = message("m1", V2_WIRE);
    const receiveV2Wire = vi.fn<ReceiveV2Wire>(async () => null);
    const decryptWirePlaintext = vi.fn<DecryptWire>(async () => PLAIN);

    await warmThread([m], { receiveV2Wire, decryptWirePlaintext });

    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(m))).toBeUndefined();
    expect(receiveV2Wire).toHaveBeenCalledTimes(1);
    expect(decryptWirePlaintext).not.toHaveBeenCalled();
  });

  it("stops the warm loop silently when the seam throws", async () => {
    // Oldest-first. The warm loop starts at the newest message, so the throwing v2 wire is
    // processed first and must stop the older v1 row from being decrypted.
    const v1 = message("m-older", V1_WIRE);
    const v2 = message("m-newer", V2_WIRE);
    const receiveV2Wire = vi.fn<ReceiveV2Wire>(async () => {
      throw new Error("seam failed");
    });
    const decryptWirePlaintext = vi.fn<DecryptWire>(async () => PLAIN);

    await expect(
      warmThread([v1, v2], { receiveV2Wire, decryptWirePlaintext }),
    ).resolves.toBeUndefined();

    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(v2))).toBeUndefined();
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(v1))).toBeUndefined();
    expect(messageThreadDecryptCache.get(CONVERSATION)).toBeUndefined();
    // The older v1 row was never reached.
    expect(decryptWirePlaintext).not.toHaveBeenCalled();
  });

  it("keeps the v1 wire on the v1 decrypt path and never calls the seam", async () => {
    const m = message("m1", V1_WIRE);
    const receiveV2Wire = vi.fn<ReceiveV2Wire>(async () => PLAIN);
    const decryptWirePlaintext = vi.fn<DecryptWire>(async () => PLAIN);

    await warmThread([m], { receiveV2Wire, decryptWirePlaintext });

    const row = messageThreadDecryptCache.getMessage(messageDecryptCacheKey(m));
    expect(row?.decryptState).toBe("ok");
    expect(row?.text).toBe("hello");
    expect(decryptWirePlaintext).toHaveBeenCalledTimes(1);
    expect(decryptWirePlaintext).toHaveBeenCalledWith(V1_WIRE, VIEWER);
    expect(receiveV2Wire).not.toHaveBeenCalled();
  });
});
