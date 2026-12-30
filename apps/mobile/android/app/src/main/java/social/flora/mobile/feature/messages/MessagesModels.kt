package social.flora.mobile.feature.messages

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable

/** Sort options of the RN `TabDropdownPicker` (labels come from `mobile.messages.tab.*`). */
enum class MessagesSort(val id: String, val labelKey: String) {
    RECENT("recent", "mobile.messages.tab.latest"),
    UNREAD("unread", "mobile.messages.tab.unread");

    companion object {
        fun fromId(id: String?): MessagesSort =
            entries.firstOrNull { it.id == id } ?: RECENT
    }
}

/** Last-message delivery mark of a DM row (RN `conversationLastMessageState`). */
enum class MessagesReceiptState { SENDING, SENT, READ }

/** Menu variant of `ConversationMoreMenu` for the selected rows. */
enum class MessagesSelectionKind { DM, GROUP }

/** Selection bulk confirm copy resolved from the RN alert rules. */
@Immutable
data class MessagesBulkCopy(
    val titleKey: String,
    val titleCount: Int?,
    val bodyKey: String,
    val actionKey: String,
)

/** Single-action alert copy (`Alert.alert(title, message)`). */
@Immutable
data class MessagesAlertCopy(
    val titleKey: String,
    val bodyKey: String,
    val bodyArg: String? = null,
)

/** One row of the chat list (`MessagesFolderListRow`). */
sealed interface MessagesListRow {
    val key: String
    val sortAt: String
    val unreadCount: Int

    data class Dm(val conversation: MessagesConversation) : MessagesListRow {
        override val key: String get() = conversation.conversationUuid
        override val sortAt: String get() = conversation.lastMessageAt
        override val unreadCount: Int get() = conversation.unreadCount
    }

    data class GroupChat(val group: MessagesGroup, val preview: String = "") : MessagesListRow {
        override val key: String get() = "g:${group.conversationUuid}"
        override val sortAt: String get() = group.lastMessageAt ?: group.createdAt
        override val unreadCount: Int get() = group.unreadCount
    }
}

/** Localized preview fragments needed by the pure list formatters. */
@Immutable
data class MessagesCopy(
    val decrypting: String,
    val noMessages: String,
    val decryptUnavailable: String,
    val you: String,
    val unknownSender: String,
)

/** RN `MsgConversationDto` subset used by the list surface. */
@Immutable
@Serializable
data class MessagesConversation(
    val conversationUuid: String,
    val otherUserUuid: String,
    val otherUsername: String,
    val otherDisplayName: String,
    val otherAvatarUuid: String? = null,
    val otherAccountBlocked: Boolean = false,
    val lastMessageEncryptedForMe: Boolean = false,
    val lastMessageWire: String? = null,
    val lastMessageContent: String? = null,
    val lastMessageAt: String = "",
    val lastMessageIsFromMe: Boolean = false,
    val lastMessageIsRead: Boolean = false,
    val unreadCount: Int = 0,
    val otherUserIsOnline: Boolean = false,
    val otherUserLastSeenAt: String? = null,
) {
    val displayName: String get() = otherDisplayName.trim().ifEmpty { otherUsername.trim() }
    val normalizedUsername: String get() = otherUsername.trim().trimStart('@')
}

/** RN `GroupChat` / `MsgGroupListItem` subset used by the list surface. */
@Immutable
@Serializable
data class MessagesGroup(
    val conversationUuid: String,
    val title: String,
    val createdAt: String = "",
    val memberCount: Int = 0,
    val lastMessagePreview: String? = null,
    val lastMessageAt: String? = null,
    val lastMessageIsFromMe: Boolean = false,
    val lastMessageSenderDisplayName: String? = null,
    val unreadCount: Int = 0,
)

/** RN `ChatListCustomEntity` (folder or `kind: "group"` overlay entry). */
@Immutable
@Serializable
data class MessagesFolder(
    val id: String,
    val label: String,
    val kind: String = "folder",
    val icon: String? = null,
    val avatarUri: String? = null,
    val memberPeerUuids: List<String> = emptyList(),
)

/** RN `ChatListOverlayState` subset decoded from `/api/messaging/chat-list-overlay`. */
@Immutable
@Serializable
data class MessagesOverlay(
    val entities: List<MessagesFolder> = emptyList(),
    val archivedByPeer: Set<String> = emptySet(),
    val mutedByPeer: Set<String> = emptySet(),
    val archivedByConversation: Set<String> = emptySet(),
)

/** One page of `GET /api/messaging/conversations`. */
@Immutable
@Serializable
data class MessagesConversationsPage(
    val items: List<MessagesConversation>,
    val nextCursor: String?,
)

/** Created group returned by `POST /api/messaging/groups`. */
@Immutable
data class MessagesCreatedGroup(
    val conversationUuid: String,
    val title: String,
)

/** Created folder returned by `POST /api/messaging/chat-folders`. */
@Immutable
data class MessagesCreatedFolder(
    val id: String,
    val label: String,
    val kind: String,
    val icon: String?,
    val memberPeerUuids: List<String>,
)

/** Single-button alert (RN `Alert.alert(title, message)` with OK). */
@Immutable
data class MessagesNotice(
    val titleKey: String,
    val bodyKey: String,
)

/** Bulk delete/leave confirmation snapshot captured when the menu action fires. */
@Immutable
data class MessagesBulkDeletePending(
    val copy: MessagesBulkCopy,
    val dms: List<MessagesConversation>,
    val groups: List<MessagesGroup>,
)
