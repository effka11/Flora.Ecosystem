package social.flora.mobile.feature.common

import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.fetchOrLoad

class ConcurrentLoadsTest {

    @Test
    fun `two independent cache loads start before the first completes`() = runBlocking {
        val cache = FloraDataCache { 0L }
        val started = AtomicInteger(0)
        val bothStarted = CompletableDeferred<Unit>()
        val markStarted = {
            if (started.incrementAndGet() == 2) bothStarted.complete(Unit)
        }
        val pair = withTimeout(2_000) {
            loadConcurrently(
                {
                    cache.fetchOrLoad("messages:conversations") {
                        markStarted()
                        bothStarted.await()
                        "page"
                    }
                },
                {
                    cache.fetchOrLoad("messages:groups") {
                        markStarted()
                        bothStarted.await()
                        listOf("group")
                    }
                },
            )
        }
        assertEquals("page" to listOf("group"), pair)
        assertEquals("page", cache.peek<String>("messages:conversations"))
        assertEquals(listOf("group"), cache.peek<List<String>>("messages:groups"))
        assertEquals(2, started.get())
    }

    @Test
    fun `three independent cache loads start before the first completes`() = runBlocking {
        val cache = FloraDataCache { 0L }
        val started = AtomicInteger(0)
        val allStarted = CompletableDeferred<Unit>()
        val markStarted = {
            if (started.incrementAndGet() == 3) allStarted.complete(Unit)
        }
        val triple = withTimeout(2_000) {
            loadConcurrently(
                {
                    cache.fetchOrLoad("messages:conversations") {
                        markStarted()
                        allStarted.await()
                        "page"
                    }
                },
                {
                    cache.fetchOrLoad("messages:groups") {
                        markStarted()
                        allStarted.await()
                        "groups"
                    }
                },
                {
                    cache.fetchOrLoad("messages:overlay") {
                        markStarted()
                        allStarted.await()
                        "overlay"
                    }
                },
            )
        }
        assertEquals(Triple("page", "groups", "overlay"), triple)
        assertEquals(3, started.get())
    }

    @Test
    fun `results keep declaration order when the second load completes first`() = runBlocking {
        val secondCompleted = CompletableDeferred<Unit>()
        val pair = withTimeout(2_000) {
            loadConcurrently(
                {
                    secondCompleted.await()
                    "first"
                },
                {
                    secondCompleted.complete(Unit)
                    "second"
                },
            )
        }
        assertEquals("first" to "second", pair)
    }
}
