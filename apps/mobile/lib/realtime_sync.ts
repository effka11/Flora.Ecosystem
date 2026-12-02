import type { MsgConversationsPage } from "@flora/client-core/contracts";
import type { NotificationRealtimeSignal } from "@flora/client-core/signals";
import { scheduleConversationsPushRefresh } from "@/lib/conversations_push_coalesce";
import { applyIncomingToConversations } from "@/lib/message_thread_outgoing";
import {
  insertNotificationIntoLists,
  removeNotificationFromLists,
} from "@/lib/notifications_list_patch";
import { scheduleNotificationsPushRefresh } from "@/lib/notifications_push_coalesce";
import { getQueryClientRef } from "@/lib/query_client_ref";
import { parsePushPayload } from "@/lib/push_payload";
import { invalidateThreadForRealtime } from "@/lib/thread_realtime_invalidate";
import { requestTabBadgesRefresh } from "@/lib/use_tab_badges";
import { useSessionStore } from "@/stores/session_store";

export type NotificationRealtimeEvent =
  | { action: "upsert"; signal: NotificationRealtimeSignal }
  | { action: "remove"; notificationUuid: string };

const messageListeners = new Set<(conversationUuid: string) => void>();

export function subscribeMessageRealtime(listener: (conversationUuid: string) => void): () => void {
  messageListeners.add(listener);
  return () => messageListeners.delete(listener);
}

export function handleMessageRealtime(
  conversationUuid?: string | null,
  kind?: "dm" | "groupChat" | null,
  incoming?: { senderUserUuid?: string | null; sentAt?: string | null },
): void {
  requestTabBadgesRefresh();
  const qc = getQueryClientRef();
  if (qc) {
    const conv = conversationUuid?.trim() ?? "";
    const viewerUserUuid = useSessionStore.getState().me?.userUuid?.trim() ?? "";
    const senderUserUuid = incoming?.senderUserUuid?.trim() ?? "";
    const sentAt = incoming?.sentAt?.trim() ?? "";
    if (conv && viewerUserUuid && senderUserUuid && sentAt) {
      qc.setQueryData<MsgConversationsPage>(["conversations"], (old) => {
        if (!old) return old;
        const items = applyIncomingToConversations(old.items, {
          conversationUuid: conv,
          senderUserUuid,
          sentAt,
          viewerUserUuid,
        });
        return items === old.items ? old : { ...old, items };
      });
    }
    scheduleConversationsPushRefresh(qc);
  }
  if (conversationUuid) {
    // Always mark the page stale without refetching inactive queries.
    // The open thread refreshes itself through subscribeMessageRealtime.
    const client = getQueryClientRef();
    if (client) invalidateThreadForRealtime(client, conversationUuid, kind);
    messageListeners.forEach((listener) => listener(conversationUuid));
  }
}

/**
 * No event (FCM, onOpen) — coalesce only: the push carries no row, and an
 * immediate invalidate would fire a GET for every signal.
 */
export function handleNotificationRealtime(event?: NotificationRealtimeEvent): void {
  requestTabBadgesRefresh();
  const qc = getQueryClientRef();
  if (!qc) return;
  if (event?.action === "upsert") {
    insertNotificationIntoLists(qc, event.signal);
  } else if (event?.action === "remove") {
    removeNotificationFromLists(qc, event.notificationUuid);
  }
  scheduleNotificationsPushRefresh(qc);
}

export function handlePushNotificationData(data: unknown): void {
  const intent = parsePushPayload(data);

  if (intent.kind === "notification" || intent.kind === "app_update") {
    handleNotificationRealtime();
    return;
  }

  if (intent.kind === "message") {
    handleMessageRealtime(intent.conversationUuid, null, {
      senderUserUuid: intent.senderUserUuid,
    });
    return;
  }

  requestTabBadgesRefresh();
}
