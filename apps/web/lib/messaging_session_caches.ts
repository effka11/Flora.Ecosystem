import { clearConversationThreadsCache } from "@/lib/conversation_threads_cache";
import { clearGroupThreadsCache } from "@/lib/group_threads_cache";
import { clearAllMessageMedia } from "@/lib/message_media_cache";
import { clearMessagePlaintextSessionCache } from "@/lib/message_plaintext_session_cache";
import { cancelAllHoverThreadWarms } from "@/lib/thread_warm_intent";
import { setOpenMessagesConversation } from "@/lib/messages_open_conversation";

export function resetMessagingSessionCaches(): void {
  cancelAllHoverThreadWarms();
  setOpenMessagesConversation(null);
  clearConversationThreadsCache();
  clearGroupThreadsCache();
  clearMessagePlaintextSessionCache();
  clearAllMessageMedia();
}
