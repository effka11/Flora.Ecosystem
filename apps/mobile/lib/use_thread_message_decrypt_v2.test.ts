import type { MsgMessageDto } from "@flora/client-core/contracts";
import type { FscpMessagePlaintext } from "@flora/client-core/fscp";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ThreadBubbleItem } from "@/components/messages/chat_message_bubble";
import { messageThreadCache, messageThreadDecryptCache } from "@/stores/message_thread_cache";
import {
  canRunThreadDecryptWave,
  isThreadRowDecryptAllowed,
  messageDecryptCacheKey,
  resetFailedV2ThreadRows,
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

function bubbleRow(
  m: MsgMessageDto,
  decryptState: ThreadBubbleItem["decryptState"],
  text = "",
): ThreadBubbleItem {
  return {
    messageUuid: m.messageUuid,
    clientMessageKey: m.messageUuid,
    text,
    previewText: text,
    imageBlocks: [],
    isFromMe: m.isFromMe,
    createdAt: m.createdAt,
    decryptState,
    isRead: m.isRead,
    senderUserUuid: m.senderUserUuid,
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

describe("thread v2 readiness gate", () => {
  it("allows an fscp2 row while v1 is not ready when the v2 seam is present", () => {
    expect(isThreadRowDecryptAllowed(V2_WIRE, false, true)).toBe(true);
  });

  it("does not allow an fscp2 row without a v2 seam while v1 is not ready", () => {
    expect(isThreadRowDecryptAllowed(V2_WIRE, false, false)).toBe(false);
  });

  it("keeps v1, preview and empty rows waiting for v1 readiness", () => {
    expect(isThreadRowDecryptAllowed(V1_WIRE, false, true)).toBe(false);
    expect(isThreadRowDecryptAllowed("plain preview", false, true)).toBe(false);
    expect(isThreadRowDecryptAllowed("", false, true)).toBe(false);
    expect(isThreadRowDecryptAllowed(undefined, false, true)).toBe(false);
    expect(isThreadRowDecryptAllowed(null, false, true)).toBe(false);
  });

  it("allows every row when v1 is ready with or without the v2 seam", () => {
    for (const hasV2Seam of [true, false]) {
      expect(isThreadRowDecryptAllowed(V1_WIRE, true, hasV2Seam)).toBe(true);
      expect(isThreadRowDecryptAllowed(V2_WIRE, true, hasV2Seam)).toBe(true);
      expect(isThreadRowDecryptAllowed("plain preview", true, hasV2Seam)).toBe(true);
      expect(isThreadRowDecryptAllowed(undefined, true, hasV2Seam)).toBe(true);
    }
  });

  it("requires a viewer plus either v1 readiness or the v2 seam to run a wave", () => {
    expect(canRunThreadDecryptWave(undefined, true, true)).toBe(false);
    expect(canRunThreadDecryptWave(undefined, false, true)).toBe(false);
    expect(canRunThreadDecryptWave(VIEWER, false, false)).toBe(false);
    expect(canRunThreadDecryptWave(VIEWER, false, true)).toBe(true);
    expect(canRunThreadDecryptWave(VIEWER, true, false)).toBe(true);
    expect(canRunThreadDecryptWave(VIEWER, true, true)).toBe(true);
  });
});

describe("resetFailedV2ThreadRows", () => {
  it("clears only failed fscp2 rows of the conversation and lets the seam re-open them", async () => {
    const failedV2 = message("m-failed-v2", V2_WIRE);
    const okV2 = message("m-ok-v2", V2_WIRE);
    const failedV1 = message("m-failed-v1", V1_WIRE);
    const unrelated: MsgMessageDto = {
      ...message("m-other", V2_WIRE),
      conversationUuid: "conv-2",
    };
    const failedRow = bubbleRow(failedV2, "failed");
    const okRow = bubbleRow(okV2, "ok", "hello");
    const v1Row = bubbleRow(failedV1, "failed");
    const unrelatedRow = bubbleRow(unrelated, "failed");

    messageThreadDecryptCache.setMessage(messageDecryptCacheKey(failedV2), failedRow);
    messageThreadDecryptCache.setMessage(messageDecryptCacheKey(okV2), okRow);
    messageThreadDecryptCache.setMessage(messageDecryptCacheKey(failedV1), v1Row);
    messageThreadDecryptCache.setMessage(messageDecryptCacheKey(unrelated), unrelatedRow);
    messageThreadDecryptCache.set(CONVERSATION, [failedRow, okRow, v1Row]);

    const reset = resetFailedV2ThreadRows(
      CONVERSATION,
      [failedV2, okV2, failedV1],
      [failedRow, okRow, v1Row],
    );

    expect(reset.changed).toBe(true);
    expect(reset.rows.map((row) => row.messageUuid)).toEqual([
      okV2.messageUuid,
      failedV1.messageUuid,
    ]);
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(failedV2))).toBeUndefined();
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(okV2))).toBe(okRow);
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(failedV1))).toBe(v1Row);
    expect(
      messageThreadDecryptCache.getMessage(messageDecryptCacheKey(unrelated)),
    ).toBe(unrelatedRow);
    expect(messageThreadDecryptCache.get(CONVERSATION)).toBeUndefined();

    const receiveV2Wire = vi.fn<ReceiveV2Wire>(async () => PLAIN);
    await warmThread([failedV2], { receiveV2Wire });
    expect(receiveV2Wire).toHaveBeenCalledTimes(1);
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(failedV2))?.decryptState).toBe(
      "ok",
    );
  });

  it("leaves the conversation cache and rows untouched without failed fscp2 rows", () => {
    const okV2 = message("m-ok", V2_WIRE);
    const failedV1 = message("m-v1", V1_WIRE);
    const okRow = bubbleRow(okV2, "ok", "hello");
    const v1Failed = bubbleRow(failedV1, "failed");

    messageThreadDecryptCache.setMessage(messageDecryptCacheKey(okV2), okRow);
    messageThreadDecryptCache.setMessage(messageDecryptCacheKey(failedV1), v1Failed);
    messageThreadDecryptCache.set(CONVERSATION, [okRow, v1Failed]);

    const reset = resetFailedV2ThreadRows(CONVERSATION, [okV2, failedV1], [okRow, v1Failed]);

    expect(reset.changed).toBe(false);
    expect(reset.rows).toEqual([okRow, v1Failed]);
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(okV2))).toBe(okRow);
    expect(messageThreadDecryptCache.getMessage(messageDecryptCacheKey(failedV1))).toBe(v1Failed);
    expect(messageThreadDecryptCache.get(CONVERSATION)).toEqual([okRow, v1Failed]);
  });

  it("ignores blank conversations and empty message lists", () => {
    expect(resetFailedV2ThreadRows("  ", [], []).changed).toBe(false);
    expect(resetFailedV2ThreadRows(CONVERSATION, [], []).changed).toBe(false);
  });
});
