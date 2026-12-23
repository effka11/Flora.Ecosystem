import type { MsgConversationDto } from "@flora/client-core/contracts";
import { isFscpV2WirePayload, isFscpWirePayload } from "@flora/client-core/fscp";
import { useCallback, useEffect, useRef, useState } from "react";
import { FSCP_OWN_OTHER_DEVICE_TEXT } from "@/lib/fscp/decrypt_text";
import { isV2OwnMessageFromOtherDevice } from "@/lib/fscp/v2_own_failure";
import { mapIdleSliced, type IdleSlicedDeps } from "@/lib/idle_scroll_gate";
import { useFscpStore } from "@/stores/fscp_store";
import { findDecryptedRowByWire } from "@/stores/message_thread_cache";
import { messagePreviewCache, messagePreviewKey } from "@/stores/message_preview_cache";

export type MessagesListPreviewDecryptOne = (item: MsgConversationDto) => Promise<string>;

export type WarmMessagesListPreviewsDeps = IdleSlicedDeps & {
  decryptOne: MessagesListPreviewDecryptOne;
};

export type WarmMessagesListPreviewsHandle = {
  cancel: () => void;
  done: Promise<Record<string, string> | null>;
};

let warmEpoch = 0;
let abortActiveWarm: (() => void) | null = null;

/**
 * Idle-sliced list-preview warm: one conversation, then a macrotask yield so
 * feed frames can run. Decrypt waits while the feed is unsettled — including
 * after an in-flight sodium call returns. A new run (or `cancel`) aborts the
 * previous one.
 */
export function warmMessagesListPreviews(
  conversations: readonly MsgConversationDto[],
  deps: WarmMessagesListPreviewsDeps,
): WarmMessagesListPreviewsHandle {
  abortActiveWarm?.();
  const epoch = ++warmEpoch;

  const sliced = mapIdleSliced(
    conversations,
    async (item) => {
      const mk = messagePreviewKey(item.lastMessageEncryptedForMe, item.lastMessageAt);
      const cached = messagePreviewCache.get(item.conversationUuid);
      if (cached && cached.msgKey === mk) {
        return cached.text;
      }
      const text = await deps.decryptOne(item);
      messagePreviewCache.set(item.conversationUuid, mk, text);
      return text;
    },
    {
      isScrollSettled: deps.isScrollSettled,
      subscribeScrollSettled: deps.subscribeScrollSettled,
      yieldBetweenSteps: deps.yieldBetweenSteps,
    },
  );

  const cancel = () => {
    sliced.cancel();
    if (epoch === warmEpoch) abortActiveWarm = null;
  };
  abortActiveWarm = cancel;

  const done = sliced.done.then((rows) => {
    if (!rows) return null;
    const next: Record<string, string> = {};
    for (let i = 0; i < conversations.length; i++) {
      const item = conversations[i];
      const text = rows[i];
      if (item == null || text == null) continue;
      next[item.conversationUuid] = text;
    }
    return next;
  });

  return { cancel, done };
}

/** Render-state inputs of one list-preview decrypt, shared by the hook and its tests. */
export type MessagesListPreviewDecryptState = Readonly<{
  viewerUserUuid: string | undefined;
  currentDeviceUuid?: string | null;
  fscpReady: boolean;
  hasMaterial: boolean;
  decryptPreview: (encryptedPayload: string, viewerUserUuid: string) => Promise<string | null>;
  previewV2?: (wire: string) => Promise<string | null>;
}>;

/**
 * One list preview.
 *
 * Content and non-FSCP rows keep their existing texts. An `fscp2:` wire runs through the v2
 * preview seam ahead of the v1 readiness gate and never reaches the v1 decrypt: a missing seam
 * keeps the placeholder, and a seam without text keeps it too. A v1 wire keeps the v1 branch
 * unchanged and ignores the v2 seam.
 */
export async function decryptConversationPreview(
  item: MsgConversationDto,
  state: MessagesListPreviewDecryptState,
): Promise<string> {
  if (item.lastMessageContent?.trim()) {
    return item.lastMessageContent;
  }
  const enc = item.lastMessageEncryptedForMe?.trim();
  if (!enc) return "Нет сообщений";
  if (!isFscpWirePayload(enc)) return enc;
  if (isFscpV2WirePayload(enc)) {
    if (!state.previewV2) return "…";
    const preview = await state.previewV2(enc);
    if (preview !== null) return preview;
    if (item.lastMessageIsFromMe) {
      const cached = findDecryptedRowByWire(enc);
      if (cached?.decryptState === "ok") {
        const cachedText = cached.previewText.trim() || cached.text.trim();
        if (cachedText) return cachedText;
      }
      if (
        cached?.decryptFailureKind === "own_other_device" ||
        isV2OwnMessageFromOtherDevice({
          isFromMe: true,
          wire: enc,
          viewerUserUuid: state.viewerUserUuid,
          currentDeviceUuid: state.currentDeviceUuid,
        })
      ) {
        return FSCP_OWN_OTHER_DEVICE_TEXT;
      }
    }
    return "…";
  }
  if (!state.viewerUserUuid || !state.fscpReady || !state.hasMaterial) {
    return "Расшифровка…";
  }
  const preview = await state.decryptPreview(enc, state.viewerUserUuid);
  return preview ?? "…";
}

export function useMessagesListPreviewDecrypt(
  conversations: MsgConversationDto[],
  viewerUserUuid: string | undefined,
  previewV2?: (wire: string) => Promise<string | null>,
  currentDeviceUuid?: string | null,
) {
  const fscpReady = useFscpStore((s) => s.status === "ready");
  const material = useFscpStore((s) => s.material);
  const decryptPreview = useFscpStore((s) => s.decryptPreview);

  const [previews, setPreviews] = useState<Record<string, string>>({});
  const prevViewerRef = useRef(viewerUserUuid);
  const prevFscpReadyRef = useRef(fscpReady);
  const prevDeviceRef = useRef(currentDeviceUuid);

  useEffect(() => {
    if (prevViewerRef.current !== viewerUserUuid) {
      prevViewerRef.current = viewerUserUuid;
      messagePreviewCache.clear();
      setPreviews({});
    }
  }, [viewerUserUuid]);

  useEffect(() => {
    if (prevFscpReadyRef.current !== fscpReady) {
      prevFscpReadyRef.current = fscpReady;
      if (fscpReady) {
        messagePreviewCache.clear();
      }
    }
  }, [fscpReady]);

  useEffect(() => {
    if (prevDeviceRef.current !== currentDeviceUuid) {
      prevDeviceRef.current = currentDeviceUuid;
      messagePreviewCache.clear();
    }
  }, [currentDeviceUuid]);

  const decryptOne = useCallback(
    (item: MsgConversationDto): Promise<string> =>
      decryptConversationPreview(item, {
        viewerUserUuid,
        currentDeviceUuid,
        fscpReady,
        hasMaterial: material !== null,
        decryptPreview,
        previewV2,
      }),
    [currentDeviceUuid, decryptPreview, fscpReady, material, previewV2, viewerUserUuid],
  );

  useEffect(() => {
    if (!viewerUserUuid || conversations.length === 0) return;
    const handle = warmMessagesListPreviews(conversations, { decryptOne });
    void handle.done.then((next) => {
      if (!next) return;
      setPreviews((prev) => {
        const keys = Object.keys(next);
        if (
          keys.length === Object.keys(prev).length &&
          keys.every((k) => prev[k] === next[k])
        ) {
          return prev;
        }
        return next;
      });
    });
    return () => {
      handle.cancel();
    };
  }, [conversations, decryptOne, fscpReady, viewerUserUuid]);

  return previews;
}
