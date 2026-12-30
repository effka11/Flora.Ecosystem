import { apiGetConversations } from "@flora/client-core/api";
import type { MsgConversationDto } from "@flora/client-core/contracts";
import { dmConversationUuid } from "@flora/client-core/fscp";
import { router } from "expo-router";
import { rehydratePendingOutgoing } from "@/lib/message_thread_outgoing";
import { parsePushPayload } from "@/lib/push_payload";
import { getQueryClientRef } from "@/lib/query_client_ref";
import { useSessionStore } from "@/stores/session_store";

export type DmPeerParams = {
  otherUserUuid: string;
  otherUsername?: string;
  otherDisplayName?: string;
  otherAvatarUuid?: string | null;
  otherAccountBlocked?: boolean;
  otherUserIsOnline?: boolean;
  otherUserLastSeenAt?: string | null;
};

/** Typed expo-router routes require conversationUuid explicitly in params. */
type ThreadRouteParams = Record<string, string> & { conversationUuid: string };

function threadParamsFromConversation(item: MsgConversationDto): ThreadRouteParams {
  return threadParamsFromPeer(item.conversationUuid, {
    otherUserUuid: item.otherUserUuid,
    otherUsername: item.otherUsername,
    otherDisplayName: item.otherDisplayName,
    otherAvatarUuid: item.otherAvatarUuid,
    otherAccountBlocked: item.otherAccountBlocked,
    otherUserIsOnline: item.otherUserIsOnline,
    otherUserLastSeenAt: item.otherUserLastSeenAt,
  });
}

export function threadParamsFromPeer(
  conversationUuid: string,
  peer: DmPeerParams,
): ThreadRouteParams {
  return {
    conversationUuid,
    otherUserUuid: peer.otherUserUuid,
    otherDisplayName: peer.otherDisplayName ?? "",
    otherUsername: peer.otherUsername ?? "",
    otherAvatarUuid: peer.otherAvatarUuid ?? "",
    otherAccountBlocked: peer.otherAccountBlocked ? "1" : "0",
    otherUserIsOnline: peer.otherUserIsOnline ? "1" : "0",
    otherUserLastSeenAt: peer.otherUserLastSeenAt ?? "",
  };
}

export function openDmWithUser(meUserUuid: string, peer: DmPeerParams): void {
  const conversationUuid = dmConversationUuid(meUserUuid, peer.otherUserUuid);
  router.push({
    pathname: "/(tabs)/messages/[conversationUuid]",
    params: threadParamsFromPeer(conversationUuid, peer),
  });
}

/** Deep link from FCM / cold start: needs sender as otherUserUuid + fresh thread fetch. */
export async function openMessageFromPush(data: unknown): Promise<void> {
  const intent = parsePushPayload(data);

  if (intent.kind === "notification") {
    router.push("/(tabs)/notifications");
    return;
  }
  // Dismiss, app_update and malformed payloads never navigate.
  if (intent.kind !== "message") return;

  const conversationUuid = intent.conversationUuid;
  const senderUserUuid = intent.senderUserUuid ?? "";

  const meUuid = useSessionStore.getState().me?.userUuid?.trim() ?? "";
  const otherUserUuid =
    senderUserUuid && meUuid && senderUserUuid.toLowerCase() !== meUuid.toLowerCase()
      ? senderUserUuid
      : "";

  const qc = getQueryClientRef();
  // Telegram-style: the thread cache is not cleared — the screen instantly shows
  // what it has, and invalidate makes its post-interaction fetchQuery hit the
  // network even inside staleTime and quietly merge the pushed message.
  if (qc) {
    void qc.invalidateQueries({ queryKey: ["messages", conversationUuid] });
    void qc.invalidateQueries({ queryKey: ["group-messages", conversationUuid] });
  }
  rehydratePendingOutgoing({
    conversationUuid,
    otherUserUuid: otherUserUuid || undefined,
    queryClient: qc ?? undefined,
  });

  if (qc) {
    try {
      const page = await qc.fetchQuery({
        queryKey: ["conversations"],
        queryFn: () => apiGetConversations(),
        staleTime: 30_000,
      });
      const row = page.items.find(
        (c) => c.conversationUuid.toLowerCase() === conversationUuid.toLowerCase(),
      );
      if (row) {
        rehydratePendingOutgoing({
          conversationUuid,
          otherUserUuid: row.otherUserUuid,
          queryClient: qc,
        });
        router.push({
          pathname: "/(tabs)/messages/[conversationUuid]",
          params: threadParamsFromConversation(row),
        });
        return;
      }
    } catch {
      /* navigate with push payload below */
    }
  }

  if (!otherUserUuid) {
    router.push("/(tabs)/messages");
    return;
  }

  if (meUuid) {
    const expected = dmConversationUuid(meUuid, otherUserUuid);
    if (expected.toLowerCase() !== conversationUuid.toLowerCase()) {
      router.push("/(tabs)/messages");
      return;
    }
  }

  router.push({
    pathname: "/(tabs)/messages/[conversationUuid]",
    params: threadParamsFromPeer(conversationUuid, { otherUserUuid }),
  });
}
