package social.flora.mobile.preload

import social.flora.mobile.feature.messages.MessagesConversation
import social.flora.mobile.feature.messages.MessagesGroup

const val CHAT_PREFETCH_MAX_DM = 12
const val CHAT_PREFETCH_MAX_GROUPS = 6
const val CHAT_PREFETCH_MIN_REFRESH_AGE_MS = 20_000L
const val CHAT_MEDIA_WARM_IMAGES_PER_THREAD = 6
const val CHAT_MEDIA_WARM_VOICES_PER_THREAD = 3
const val CHAT_MEDIA_WARM_IMAGES_PER_RUN = 24
const val CHAT_MEDIA_WARM_VOICES_PER_RUN = 12

data class ThreadFreshnessProbe(
    val hasData: Boolean,
    val newestCreatedAt: String?,
    val dataUpdatedAt: Long,
    val isInvalidated: Boolean,
    val isFetching: Boolean,
)

enum class ThreadPrefetchKind { DM, GROUP }

data class ThreadPrefetchCandidate(
    val kind: ThreadPrefetchKind,
    val conversationUuid: String,
    val otherUserUuid: String,
    val needsMessages: Boolean,
    val needsDetail: Boolean,
)

fun threadNeedsMessagesFetch(
    probe: ThreadFreshnessProbe?,
    lastMessageAt: String?,
    now: Long,
    minRefreshAgeMs: Long = CHAT_PREFETCH_MIN_REFRESH_AGE_MS,
): Boolean {
    if (probe == null || !probe.hasData) return true
    if (probe.isFetching) return false
    if (now - probe.dataUpdatedAt < minRefreshAgeMs) return false
    if (probe.isInvalidated) return true
    return !lastMessageAt.isNullOrEmpty() &&
        (probe.newestCreatedAt.isNullOrEmpty() || probe.newestCreatedAt < lastMessageAt)
}

internal fun sameThreadUuid(a: String?, b: String?): Boolean =
    a.orEmpty().trim().equals(b.orEmpty().trim(), ignoreCase = true)

fun selectThreadPrefetchCandidates(
    conversations: List<MessagesConversation>,
    groups: List<MessagesGroup>,
    probeDm: (String, String) -> ThreadFreshnessProbe?,
    probeGroup: (String) -> ThreadFreshnessProbe?,
    hasGroupDetail: (String) -> Boolean,
    activeThreadUuid: String? = null,
    now: Long,
    maxDm: Int = CHAT_PREFETCH_MAX_DM,
    maxGroups: Int = CHAT_PREFETCH_MAX_GROUPS,
): List<ThreadPrefetchCandidate> = buildList {
    conversations.filter {
        it.conversationUuid.isNotBlank() && it.otherUserUuid.isNotBlank() &&
            !sameThreadUuid(it.conversationUuid, activeThreadUuid)
    }.sortedWith(
        compareByDescending<MessagesConversation> { it.unreadCount > 0 }
            .thenByDescending { it.lastMessageAt },
    ).take(maxDm.coerceAtLeast(0)).forEach {
        add(ThreadPrefetchCandidate(
            ThreadPrefetchKind.DM, it.conversationUuid, it.otherUserUuid,
            threadNeedsMessagesFetch(probeDm(it.conversationUuid, it.otherUserUuid), it.lastMessageAt, now),
            false,
        ))
    }
    groups.filter {
        it.conversationUuid.isNotBlank() && !sameThreadUuid(it.conversationUuid, activeThreadUuid)
    }.sortedWith(
        compareByDescending<MessagesGroup> { it.unreadCount > 0 }
            .thenByDescending { it.lastMessageAt?.takeIf(String::isNotEmpty) ?: it.createdAt },
    ).take(maxGroups.coerceAtLeast(0)).forEach {
        add(ThreadPrefetchCandidate(
            ThreadPrefetchKind.GROUP, it.conversationUuid, "",
            threadNeedsMessagesFetch(probeGroup(it.conversationUuid), it.lastMessageAt, now),
            !hasGroupDetail(it.conversationUuid),
        ))
    }
}
