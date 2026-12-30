package social.flora.mobile.preload

import org.junit.Assert.*
import org.junit.Test
import social.flora.mobile.feature.messages.MessagesConversation
import social.flora.mobile.feature.messages.MessagesGroup

class ChatThreadsPrefetchPolicyTest {
    private fun dm(id: String, at: String = "", unread: Int = 0, peer: String = "peer") =
        MessagesConversation(id, peer, "peer", "Peer", lastMessageAt = at, unreadCount = unread)
    private fun select(
        dms: List<MessagesConversation> = emptyList(),
        groups: List<MessagesGroup> = emptyList(),
        active: String? = null,
    ) = selectThreadPrefetchCandidates(dms, groups, { _, _ -> null }, { null },
        { it == "detail" }, active, 100_000)

    @Test fun unreadThenRecencyWithStableTies() {
        val result = select(listOf(dm("read", "9"), dm("older", "1", 2),
            dm("newer", "2", 1), dm("tie", "2", 99)))
        assertEquals(listOf("newer", "tie", "older", "read"), result.map { it.conversationUuid })
        assertTrue(result.all { it.needsMessages && !it.needsDetail && it.kind == ThreadPrefetchKind.DM })
    }

    @Test fun excludesActiveCaseInsensitivelyAndRejectsBlankIds() {
        val result = select(listOf(dm(" Active "), dm(""), dm("no-peer", peer = " "), dm("ok")),
            listOf(MessagesGroup("ACTIVE", "Active"), MessagesGroup(" ", "Blank")), "active")
        assertEquals(listOf("ok"), result.map { it.conversationUuid })
    }

    @Test fun dmAndGroupCapsAreIndependent() {
        val result = select((1..20).map { dm("d$it") }, (1..20).map { MessagesGroup("g$it", "Group") })
        assertEquals(12, result.count { it.kind == ThreadPrefetchKind.DM })
        assertEquals(6, result.count { it.kind == ThreadPrefetchKind.GROUP })
    }

    @Test fun groupsUseCreationFallbackAndDetailProbe() {
        val result = select(groups = listOf(MessagesGroup("detail", "Known", createdAt = "8"),
            MessagesGroup("new", "New", lastMessageAt = "9"),
            MessagesGroup("unread", "Unread", createdAt = "1", unreadCount = 1)))
        assertEquals(listOf("unread", "new", "detail"), result.map { it.conversationUuid })
        assertEquals(listOf(true, true, false), result.map { it.needsDetail })
        assertTrue(result.all { it.otherUserUuid.isEmpty() })
    }

    @Test fun freshnessCooldownInvalidationAndNewerMessage() {
        val now = 100_000L
        val probe = ThreadFreshnessProbe(true, "2", now - 20_000, false, false)
        assertTrue(threadNeedsMessagesFetch(null, null, now))
        assertTrue(threadNeedsMessagesFetch(probe.copy(hasData = false), null, now))
        assertFalse(threadNeedsMessagesFetch(probe.copy(isFetching = true, isInvalidated = true), "3", now))
        assertFalse(threadNeedsMessagesFetch(probe.copy(dataUpdatedAt = now - 19_999, isInvalidated = true), "3", now))
        assertTrue(threadNeedsMessagesFetch(probe.copy(isInvalidated = true), null, now))
        assertTrue(threadNeedsMessagesFetch(probe, "3", now))
        assertTrue(threadNeedsMessagesFetch(probe.copy(newestCreatedAt = null), "3", now))
        assertFalse(threadNeedsMessagesFetch(probe, "2", now))
        assertFalse(threadNeedsMessagesFetch(probe, null, now))
    }

    @Test fun freshCandidatesRemainInSelectionWithoutNetworkWork() {
        val result = selectThreadPrefetchCandidates(listOf(dm("dm", "2")), emptyList(),
            { _, _ -> ThreadFreshnessProbe(true, "2", 0, false, false) }, { null }, { true }, now = 100_000)
        assertEquals(1, result.size)
        assertFalse(result.single().needsMessages)
    }
}
