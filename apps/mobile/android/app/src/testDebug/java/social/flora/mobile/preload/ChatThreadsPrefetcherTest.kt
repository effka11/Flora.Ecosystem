package social.flora.mobile.preload

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.*
import org.junit.Test
import social.flora.mobile.feature.messages.MessagesConversation
import social.flora.mobile.feature.messages.MessagesConversationsPage
import social.flora.mobile.feature.messages.MessagesGroup
import social.flora.mobile.feature.messages.ThreadMessageDto
import social.flora.mobile.feature.messages.ThreadMessagesPage

class ChatThreadsPrefetcherTest {
    private class Harness {
        val clock = PreloadTestClock()
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        val cache = FloraDataCache { clock.now }
        val serializer = IdleTabPreloadSerializer(clock.schedule, { clock.now })
        val calls = mutableListOf<Pair<String, String?>>()
        var allowed = true
        var active: String? = null
        var loader: suspend (String, String?) -> ThreadMessagesPage? = { uuid, peer ->
            calls.add(uuid to peer)
            ThreadMessagesPage(listOf(ThreadMessageDto("message-$uuid", createdAt = "1")), null)
        }
        val prefetcher = ChatThreadsPrefetcher(scope, cache, serializer,
            { uuid, peer -> loader(uuid, peer) }, { allowed }, { active }, { clock.now }, clock.schedule)
        init {
            cache.put(FloraPreloadKeys.MESSAGES_CONVERSATIONS, MessagesConversationsPage(
                listOf(MessagesConversation("dm", "peer", "peer", "Peer", lastMessageAt = "1")), null))
            cache.put(FloraPreloadKeys.MESSAGES_GROUPS, listOf(MessagesGroup("group", "Group")))
        }
        fun close() {
            prefetcher.pause()
            serializer.dispose()
            scope.cancel()
        }
    }

    @Test fun debouncesCachesFirstPageAndUsesSharedSerializer() {
        val h = Harness()
        try {
            val blocker = Any()
            h.serializer.enqueue(blocker, {})
            h.prefetcher.request()
            h.clock.advance(399)
            assertTrue(h.calls.isEmpty())
            h.prefetcher.request()
            h.clock.advance(400)
            assertTrue(h.calls.isEmpty())
            h.serializer.release(blocker)
            h.clock.advance(119)
            assertTrue(h.calls.isEmpty())
            h.clock.advance(1)
            assertEquals(listOf("dm" to "peer", "group" to null), h.calls)
            assertEquals("message-dm", h.cache.peek<ThreadMessagesPage>(FloraPreloadKeys.threadFirst("dm"))
                ?.items?.single()?.messageUuid)
            assertFalse(h.serializer.isInFlight())
        } finally { h.close() }
    }

    @Test fun activeThreadIsExcludedAndCloseReevaluates() {
        val h = Harness()
        try {
            h.active = " DM "
            h.prefetcher.request()
            h.clock.advance(400)
            assertEquals(listOf("group" to null), h.calls)
            h.active = null
            h.prefetcher.request()
            h.clock.advance(400)
            assertEquals(listOf("group" to null, "dm" to "peer"), h.calls)
        } finally { h.close() }
    }

    @Test fun pauseAndFireTimeNetworkGatePreventLoads() {
        val h = Harness()
        try {
            h.prefetcher.request()
            h.prefetcher.pause()
            h.clock.advance(400)
            assertTrue(h.calls.isEmpty())
            val blocker = Any()
            h.serializer.enqueue(blocker, {})
            h.prefetcher.request()
            h.clock.advance(400)
            h.allowed = false
            h.serializer.release(blocker)
            h.clock.advance(120)
            assertTrue(h.calls.isEmpty())
            assertFalse(h.serializer.isInFlight())
        } finally { h.close() }
    }

    @Test fun staleNewerThreadRefreshesAfterCooldown() {
        val h = Harness()
        try {
            h.prefetcher.request()
            h.clock.advance(400)
            h.cache.put(FloraPreloadKeys.MESSAGES_CONVERSATIONS, MessagesConversationsPage(
                listOf(MessagesConversation("dm", "peer", "peer", "Peer", lastMessageAt = "2")), null))
            h.prefetcher.request()
            h.clock.advance(400)
            assertEquals(2, h.calls.size)
            h.clock.advance(20_000)
            h.prefetcher.request()
            h.clock.advance(400)
            assertEquals(3, h.calls.size)
            assertEquals("dm", h.calls.last().first)
        } finally { h.close() }
    }

    @Test fun inFlightCancellationReleasesQueueAndRejectsLateCacheWrite() = runBlocking {
        val h = Harness()
        val response = CompletableDeferred<ThreadMessagesPage>()
        try {
            h.loader = { _, _ -> response.await() }
            h.prefetcher.request()
            h.clock.advance(400)
            assertTrue(h.serializer.isInFlight())
            h.allowed = false
            h.prefetcher.pause()
            yield()
            assertFalse(h.serializer.isInFlight())
            response.complete(ThreadMessagesPage(emptyList(), null))
            assertNull(h.cache.peek<ThreadMessagesPage>(FloraPreloadKeys.threadFirst("dm")))
        } finally { h.close() }
    }

    @Test fun failedLoaderDoesNotCrashOrStallSerializer() {
        val h = Harness()
        try {
            h.loader = { _, _ -> throw IllegalStateException("offline") }
            h.prefetcher.request()
            h.clock.advance(400)
            assertFalse(h.serializer.isInFlight())
            assertNull(h.cache.ageMs(FloraPreloadKeys.threadFirst("dm")))
        } finally { h.close() }
    }
}
