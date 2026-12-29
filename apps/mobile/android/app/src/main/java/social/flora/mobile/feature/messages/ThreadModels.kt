package social.flora.mobile.feature.messages

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable
import social.flora.mobile.media.FscpMediaEncryption

/** Bubble content kind of a thread message (RN `ThreadBubbleItem` blocks). */
enum class ThreadMessageKind { TEXT, PHOTO, VOICE }

/** RN `ThreadBubbleItem.decryptState` plus the closed legacy-unreadable verdict. */
enum class ThreadDecryptState { OK, DECRYPTING, FAILED, UNAVAILABLE }

/** Own message delivery status (RN `ThreadBubbleItem.sendStatus` + local failed echo). */
enum class ThreadSendStatus { SENDING, FAILED }

/** RN `MessageDeliveryState` (receipt glyph state). */
enum class ThreadDeliveryState { SENDING, SENT, READ, FAILED }

/** Bubble time placement (RN `BubbleTimePlacement`). */
enum class ThreadTimePlacement { INLINE, BELOW }

/** One photo block of a message with its aspect ratio (width / height). */
@Immutable
data class ThreadImageBlock(
    val ratio: Float = 0.75f,
    val assetUuid: String? = null,
    val contentType: String? = null,
    val encryption: FscpMediaEncryption? = null,
    /** Local raster preview of an optimistic outgoing photo (before/without a server asset). */
    val localPath: String? = null,
)

/** Reply quote preview attached to a bubble (`ChatMessageReplyQuote`). */
@Immutable
data class ThreadReplyRef(
    val messageUuid: String,
    val authorName: String,
    val text: String,
    val isFromMe: Boolean = false,
    val hasPhoto: Boolean = false,
    val hasVoice: Boolean = false,
)

/** One decrypted (or placeholder) message of a thread. */
@Immutable
data class ThreadMessage(
    val id: String,
    val isFromMe: Boolean,
    val text: String = "",
    val createdAt: String = "",
    val senderUserUuid: String? = null,
    val kind: ThreadMessageKind = ThreadMessageKind.TEXT,
    val images: List<ThreadImageBlock> = emptyList(),
    val voiceDurationMs: Long? = null,
    val isRead: Boolean = false,
    val sendStatus: ThreadSendStatus? = null,
    val decryptState: ThreadDecryptState = ThreadDecryptState.OK,
    val replyTo: ThreadReplyRef? = null,
    val voiceWaveform: List<Float> = emptyList(),
    val edited: Boolean = false,
    /** Local prepared/transcoded attachment path for the native (non-fixture) composer. */
    val localMediaUri: String? = null,
    val mediaContentType: String? = null,
    /** Decrypted voice block of a v2 message (asset download input for playback). */
    val voice: FscpPlaintextVoice? = null,
) {
    val author: String get() = if (isFromMe) AUTHOR_ME else AUTHOR_PEER
    val caption: String get() = if (kind == ThreadMessageKind.PHOTO) text else ""
    val photoRatio: Float get() = images.firstOrNull()?.ratio ?: ThreadImageBlock().ratio
    val hasImages: Boolean get() = kind == ThreadMessageKind.PHOTO && images.isNotEmpty()
    val hasCollage: Boolean get() = kind == ThreadMessageKind.PHOTO && images.size >= 2
    val hasVoice: Boolean get() = kind == ThreadMessageKind.VOICE && voiceDurationMs != null

    companion object {
        const val AUTHOR_ME: String = "me"
        const val AUTHOR_PEER: String = "peer"
    }
}

/** Peer shown in the thread header (`ChatPeerInfo` subset). */
@Immutable
data class ThreadPeer(
    val conversationUuid: String,
    val userUuid: String,
    val username: String = "",
    val displayName: String = "",
    val avatarUuid: String? = null,
    val isOnline: Boolean = false,
    val lastSeenAt: String? = null,
    val accountBlocked: Boolean = false,
) {
    val resolvedName: String get() = displayName.trim().ifEmpty { username.trim() }
}

/** Visual grouping row of the thread list (RN `ThreadListItem`). */
sealed interface ThreadRow {
    val message: ThreadMessage
    val key: String

    data class Own(override val message: ThreadMessage) : ThreadRow {
        override val key: String get() = "own:${message.id}"
    }

    data class Peer(
        override val message: ThreadMessage,
        val groupKey: String,
        val isGroupTail: Boolean,
    ) : ThreadRow {
        override val key: String get() = "peer:${message.id}"
    }
}

/** RN `MsgMessageDto` subset parsed from `/api/messaging/conversations/{uuid}/messages`. */
@Immutable
@Serializable
data class ThreadMessageDto(
    val messageUuid: String,
    val conversationUuid: String = "",
    val senderUserUuid: String = "",
    val encryptedPayload: String = "",
    val createdAt: String = "",
    val isFromMe: Boolean = false,
    val isRead: Boolean = false,
)

/** Oldest-first page returned by [MessagesApi.getMessages]. */
@Immutable
@Serializable
data class ThreadMessagesPage(
    val items: List<ThreadMessageDto>,
    val nextCursor: String?,
)

/** RN `MsgSentMessageDto` (`parseSentMessage`). */
@Immutable
data class ThreadSentMessage(
    val messageUuid: String,
    val createdAt: String,
    val encryptedForMe: String = "",
)

/** RN `EncryptedPushPreviewInput` of `apiSendMessage`. */
@Immutable
data class ThreadPushPreview(
    val installationUuid: String,
    val previewKeyId: String,
    val envelope: String,
)

/** One photo of the composer draft strip (`DraftMessageImage` subset). */
@Immutable
data class ThreadDraftImage(
    val id: String,
    val preparing: Boolean = false,
    val previewPath: String? = null,
    val preparedPath: String? = null,
    val ratio: Float? = null,
)

/** One row of the group members sheet (`GroupMember` subset). */
@Immutable
data class ThreadGroupMember(
    val userUuid: String,
    val username: String,
    val displayName: String,
    val isMe: Boolean = false,
    val avatarUuid: String? = null,
)

/** Group title + roster shown by the group members sheet. */
@Immutable
data class ThreadGroupInfo(
    val title: String,
    val members: List<ThreadGroupMember>,
    val isCreator: Boolean = true,
    val addCandidates: List<ThreadGroupMember> = emptyList(),
)

/** RN `FRANKING_REPORT_CATEGORY_OPTIONS` entry. */
enum class ThreadReportCategory(val value: String, val labelKey: String) {
    ABUSE("abuse", "mobile.chat.report.category.abuse"),
    THREATS("threats", "mobile.chat.report.category.threats"),
    SPAM("spam", "mobile.chat.report.category.spam"),
    CSAM("csam", "mobile.chat.report.category.csam"),
    OTHER("other", "mobile.chat.report.category.other"),
}

/** RN `V2SafetyViewState`. */
enum class ThreadSafetyStatus { NEW, UNCHANGED, CHANGED }

enum class ThreadSafetyUnavailableReason(val messageKey: String) {
    PARAMS("mobile.chat.safety.unavailable_params"),
    PEER_IDENTITY("mobile.chat.safety.unavailable_peer"),
    OWN_IDENTITY("mobile.chat.safety.unavailable_own"),
}

sealed interface ThreadSafetyViewState {
    data object Idle : ThreadSafetyViewState
    data object Loading : ThreadSafetyViewState
    data class Ready(
        val groups: String,
        val status: ThreadSafetyStatus = ThreadSafetyStatus.NEW,
        val verified: Boolean = false,
    ) : ThreadSafetyViewState
    data class Unavailable(val reason: ThreadSafetyUnavailableReason) : ThreadSafetyViewState
    data object Error : ThreadSafetyViewState
}

/** Localized thread labels resolved from the active catalog. */
@Immutable
data class ThreadCopy(
    val decrypting: String,
    val decryptFailed: String,
    val decryptUnavailable: String,
    val emptyFirstMessage: String,
    val loadingMessages: String,
    val loadError: String,
    val jumpLatest: String,
    val yesterday: String,
    val placeholder: String,
    val sendUnavailable: String,
    val send: String,
    val attachPhoto: String,
    val voice: String,
    val stickers: String,
    val keyboard: String,
    val backToChats: String,
    val menu: String,
    val closeMenu: String,
    val receiptRead: String,
    val receiptSent: String,
    val receiptSending: String,
    val peerFallback: String,
    val statusOnline: String,
    val statusOffline: String,
    val statusTyping: String,
    val photo: String = "Фото",
    val voiceMessage: String = "Голосовое сообщение",
    val editedLabel: String = "изменено",
    val failedSend: String = "Не отправлено",
)
