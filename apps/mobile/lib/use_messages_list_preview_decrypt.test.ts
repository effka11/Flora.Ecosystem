import type { MsgConversationDto } from "@flora/client-core/contracts";
import { afterEach, describe, expect, it, vi } from "vitest";
import { messagePreviewCache, messagePreviewKey } from "@/stores/message_preview_cache";
import { messageThreadCache, messageThreadDecryptCache } from "@/stores/message_thread_cache";
import { FSCP_OWN_OTHER_DEVICE_TEXT } from "@/lib/fscp/decrypt_text";
import {
  decryptConversationPreview,
  type MessagesListPreviewDecryptState,
  warmMessagesListPreviews,
} from "./use_messages_list_preview_decrypt";

vi.mock("@/stores/fscp_store", () => ({
  useFscpStore: () => {
    throw new Error("useFscpStore is not used by warmMessagesListPreviews tests");
  },
}));

function conversation(
  conversationUuid: string,
  overrides: Partial<MsgConversationDto> = {},
): MsgConversationDto {
  return {
    conversationUuid,
    otherUserUuid: `user-${conversationUuid}`,
    otherUsername: `username-${conversationUuid}`,
    otherDisplayName: `Display ${conversationUuid}`,
    otherAvatarUuid: null,
    lastMessageEncryptedForMe: `enc-${conversationUuid}`,
    lastMessageContent: null,
    lastMessageAt: "2026-08-20T00:00:00.000Z",
    lastMessageIsFromMe: false,
    lastMessageIsRead: false,
    unreadCount: 0,
    otherUserIsOnline: false,
    otherUserLastSeenAt: null,
    ...overrides,
  };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((res) => {
    resolve = res;
  });
  return { promise, resolve };
}

function createScrollGate(initiallySettled: boolean) {
  let settled = initiallySettled;
  const listeners = new Set<(settled: boolean) => void>();
  return {
    isScrollSettled: () => settled,
    subscribeScrollSettled: (listener: (settled: boolean) => void) => {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    setSettled(next: boolean) {
      if (next === settled) return;
      settled = next;
      for (const listener of [...listeners]) listener(settled);
    },
  };
}

const alwaysSettled = {
  isScrollSettled: () => true,
  subscribeScrollSettled: () => () => {},
};

afterEach(() => {
  messagePreviewCache.clear();
  messageThreadCache.clear();
});

describe("warmMessagesListPreviews", () => {
  it("skips decrypt on a messagePreviewKey cache hit", async () => {
    const item = conversation("c1");
    const mk = messagePreviewKey(item.lastMessageEncryptedForMe, item.lastMessageAt);
    messagePreviewCache.set(item.conversationUuid, mk, "cached preview");
    const decryptOne = vi.fn(() => Promise.resolve("should not run"));

    const { done } = warmMessagesListPreviews([item], {
      decryptOne,
      ...alwaysSettled,
      yieldBetweenSteps: () => Promise.resolve(),
    });

    await expect(done).resolves.toEqual({ c1: "cached preview" });
    expect(decryptOne).not.toHaveBeenCalled();
    expect(messagePreviewCache.get("c1")?.text).toBe("cached preview");
  });

  it("pauses decrypt while unsettled and resumes when scroll settles", async () => {
    const scroll = createScrollGate(false);
    const decryptOne = vi.fn((item: MsgConversationDto) => Promise.resolve(`d:${item.conversationUuid}`));

    const handle = warmMessagesListPreviews([conversation("a"), conversation("b")], {
      decryptOne,
      isScrollSettled: scroll.isScrollSettled,
      subscribeScrollSettled: scroll.subscribeScrollSettled,
      yieldBetweenSteps: () => Promise.resolve(),
    });

    await Promise.resolve();
    expect(decryptOne).not.toHaveBeenCalled();

    scroll.setSettled(true);
    await expect(handle.done).resolves.toEqual({ a: "d:a", b: "d:b" });
    expect(decryptOne).toHaveBeenCalledTimes(2);
  });

  it("cancels an in-flight run when a new conversations list starts warming", async () => {
    const firstDecrypt = deferred<string>();
    const decryptFirst = vi.fn((item: MsgConversationDto) => {
      if (item.conversationUuid === "old-1") return firstDecrypt.promise;
      return Promise.resolve("old-2");
    });
    const decryptSecond = vi.fn((item: MsgConversationDto) =>
      Promise.resolve(`new:${item.conversationUuid}`),
    );

    const first = warmMessagesListPreviews([conversation("old-1"), conversation("old-2")], {
      decryptOne: decryptFirst,
      ...alwaysSettled,
      yieldBetweenSteps: () => Promise.resolve(),
    });
    expect(decryptFirst).toHaveBeenCalledTimes(1);

    const second = warmMessagesListPreviews([conversation("new-1")], {
      decryptOne: decryptSecond,
      ...alwaysSettled,
      yieldBetweenSteps: () => Promise.resolve(),
    });

    firstDecrypt.resolve("late");
    await expect(first.done).resolves.toBeNull();
    expect(decryptFirst).toHaveBeenCalledTimes(1);

    await expect(second.done).resolves.toEqual({ "new-1": "new:new-1" });
    expect(decryptSecond).toHaveBeenCalledTimes(1);
  });

  it("yields between items so the second decrypt waits for the injected step", async () => {
    const firstDecrypt = deferred<string>();
    const between = deferred<void>();
    const decryptOne = vi.fn((item: MsgConversationDto) => {
      if (item.conversationUuid === "c1") return firstDecrypt.promise;
      return Promise.resolve("two");
    });

    const handle = warmMessagesListPreviews([conversation("c1"), conversation("c2")], {
      decryptOne,
      ...alwaysSettled,
      yieldBetweenSteps: () => between.promise,
    });
    expect(decryptOne.mock.calls.map(([item]) => item.conversationUuid)).toEqual(["c1"]);

    firstDecrypt.resolve("one");
    await Promise.resolve();
    await Promise.resolve();
    expect(decryptOne).toHaveBeenCalledTimes(1);

    between.resolve();
    await expect(handle.done).resolves.toEqual({ c1: "one", c2: "two" });
    expect(decryptOne.mock.calls.map(([item]) => item.conversationUuid)).toEqual(["c1", "c2"]);
  });

  it("does not start the next decrypt until scroll settles after an in-flight call", async () => {
    const scroll = createScrollGate(true);
    const firstDecrypt = deferred<string>();
    const decryptOne = vi.fn((item: MsgConversationDto) => {
      if (item.conversationUuid === "c1") return firstDecrypt.promise;
      return Promise.resolve("two");
    });

    const handle = warmMessagesListPreviews([conversation("c1"), conversation("c2")], {
      decryptOne,
      isScrollSettled: scroll.isScrollSettled,
      subscribeScrollSettled: scroll.subscribeScrollSettled,
      yieldBetweenSteps: () => Promise.resolve(),
    });
    expect(decryptOne).toHaveBeenCalledTimes(1);

    scroll.setSettled(false);
    firstDecrypt.resolve("one");
    await Promise.resolve();
    await Promise.resolve();
    expect(decryptOne).toHaveBeenCalledTimes(1);

    scroll.setSettled(true);
    await expect(handle.done).resolves.toEqual({ c1: "one", c2: "two" });
    expect(decryptOne).toHaveBeenCalledTimes(2);
  });
});

describe("decryptConversationPreview", () => {
  const V1_WIRE = "fscp1:AAECAwQFBgc";
  const V2_WIRE = "fscp2:AAECAwQFBgc";
  const OWN_OTHER_DEVICE_WIRE = `fscp2:${Buffer.from(
    JSON.stringify({
      version: 2,
      senderUserUuid: "viewer-1",
      senderDeviceUuid: "web-device",
      recipients: [{ userUuid: "peer-1", deviceUuid: "peer-device" }],
    }),
    "utf8",
  ).toString("base64url")}`;

  function decryptState(
    overrides: Partial<MessagesListPreviewDecryptState> = {},
  ): MessagesListPreviewDecryptState {
    return {
      viewerUserUuid: "viewer-1",
      fscpReady: true,
      hasMaterial: true,
      decryptPreview: async () => "v1 preview",
      ...overrides,
    };
  }

  function previewOf(wire: string | null): MsgConversationDto {
    return conversation("c1", { lastMessageEncryptedForMe: wire });
  }

  it("uses the seam for a v2 wire without v1 readiness and never calls the v1 decrypt", async () => {
    const decryptPreview = vi.fn(async () => "v1 preview");
    const previewV2 = vi.fn(async () => "v2 preview");

    const text = await decryptConversationPreview(
      previewOf(V2_WIRE),
      decryptState({
        viewerUserUuid: undefined,
        fscpReady: false,
        hasMaterial: false,
        decryptPreview,
        previewV2,
      }),
    );

    expect(text).toBe("v2 preview");
    expect(previewV2).toHaveBeenCalledTimes(1);
    expect(previewV2).toHaveBeenCalledWith(V2_WIRE);
    expect(decryptPreview).not.toHaveBeenCalled();
  });

  it("returns the placeholder for a v2 wire when the seam is missing", async () => {
    const decryptPreview = vi.fn(async () => "v1 preview");

    const text = await decryptConversationPreview(
      previewOf(V2_WIRE),
      decryptState({ decryptPreview }),
    );

    expect(text).toBe("…");
    expect(decryptPreview).not.toHaveBeenCalled();
  });

  it("returns the placeholder when the v2 seam yields no text", async () => {
    const text = await decryptConversationPreview(
      previewOf(V2_WIRE),
      decryptState({ previewV2: async () => null }),
    );

    expect(text).toBe("…");
  });

  it("returns the own-other-device placeholder for an unreadable own v2 row", async () => {
    const text = await decryptConversationPreview(
      conversation("c1", {
        lastMessageEncryptedForMe: OWN_OTHER_DEVICE_WIRE,
        lastMessageIsFromMe: true,
      }),
      decryptState({
        currentDeviceUuid: "phone-device",
        previewV2: async () => null,
      }),
    );

    expect(text).toBe(FSCP_OWN_OTHER_DEVICE_TEXT);
  });

  it("keeps the generic placeholder when the own row names this device as a recipient", async () => {
    const wireWithCurrentDevice = `fscp2:${Buffer.from(
      JSON.stringify({
        version: 2,
        senderUserUuid: "viewer-1",
        senderDeviceUuid: "web-device",
        recipients: [{ userUuid: "viewer-1", deviceUuid: "phone-device" }],
      }),
      "utf8",
    ).toString("base64url")}`;
    const text = await decryptConversationPreview(
      conversation("c1", {
        lastMessageEncryptedForMe: wireWithCurrentDevice,
        lastMessageIsFromMe: true,
      }),
      decryptState({
        currentDeviceUuid: "phone-device",
        previewV2: async () => null,
      }),
    );

    expect(text).toBe("…");
  });

  it("keeps the generic placeholder for an incoming wire without a current device", async () => {
    const text = await decryptConversationPreview(
      conversation("c1", {
        lastMessageEncryptedForMe: OWN_OTHER_DEVICE_WIRE,
        lastMessageIsFromMe: true,
      }),
      decryptState({ currentDeviceUuid: null, previewV2: async () => null }),
    );

    expect(text).toBe("…");
  });

  it("uses the decrypted thread cache for an own message after a restart", async () => {
    const m = {
      messageUuid: "m-own",
      text: "phone own message",
      previewText: "phone own message",
      imageBlocks: [],
      isFromMe: true,
      createdAt: "2026-12-18T10:00:00.000Z",
      decryptState: "ok" as const,
    };
    messageThreadDecryptCache.setMessage(`m-own|${OWN_OTHER_DEVICE_WIRE.slice(0, 96)}`, m);

    const text = await decryptConversationPreview(
      conversation("c1", {
        lastMessageEncryptedForMe: OWN_OTHER_DEVICE_WIRE,
        lastMessageIsFromMe: true,
      }),
      decryptState({ currentDeviceUuid: "phone-device", previewV2: async () => null }),
    );

    expect(text).toBe("phone own message");
  });

  it("uses the cached own-other-device failure kind without reprobing the wire sender", async () => {
    const m = {
      messageUuid: "m-own",
      text: "",
      previewText: "",
      imageBlocks: [],
      isFromMe: true,
      createdAt: "2026-12-18T10:00:00.000Z",
      decryptState: "failed" as const,
      decryptFailureKind: "own_other_device" as const,
    };
    const wire = `fscp2:${Buffer.from("{}", "utf8").toString("base64url")}`;
    messageThreadDecryptCache.setMessage(`m-own|${wire.slice(0, 96)}`, m);

    const text = await decryptConversationPreview(
      conversation("c1", { lastMessageEncryptedForMe: wire, lastMessageIsFromMe: true }),
      decryptState({ currentDeviceUuid: "phone-device", previewV2: async () => null }),
    );

    expect(text).toBe(FSCP_OWN_OTHER_DEVICE_TEXT);
  });

  it("keeps a v1 wire on the v1 preview and ignores the seam", async () => {
    const previewV2 = vi.fn(async () => "v2 preview");
    const decryptPreview = vi.fn(async () => "v1 preview");

    const text = await decryptConversationPreview(
      previewOf(V1_WIRE),
      decryptState({ decryptPreview, previewV2 }),
    );

    expect(text).toBe("v1 preview");
    expect(decryptPreview).toHaveBeenCalledTimes(1);
    expect(decryptPreview).toHaveBeenCalledWith(V1_WIRE, "viewer-1");
    expect(previewV2).not.toHaveBeenCalled();
  });

  it("keeps the v1 readiness placeholder for a v1 wire and ignores the seam", async () => {
    const previewV2 = vi.fn(async () => "v2 preview");
    const decryptPreview = vi.fn(async () => "v1 preview");

    const text = await decryptConversationPreview(
      previewOf(V1_WIRE),
      decryptState({ fscpReady: false, decryptPreview, previewV2 }),
    );

    expect(text).toBe("Расшифровка…");
    expect(decryptPreview).not.toHaveBeenCalled();
    expect(previewV2).not.toHaveBeenCalled();
  });
});
