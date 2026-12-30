package social.flora.mobile.preload

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Test

class FloraDataCacheTest {
    @Test fun ttlAndStalePeek() = runBlocking {
        var now = 0L
        val cache = FloraDataCache { now }
        assertEquals("one", cache.fetch("k", 100) { "one" })
        now = 99
        assertEquals("one", cache.fetch("k", 100) { "two" })
        assertEquals(99L, cache.ageMs("k"))
        now = 100
        assertEquals("one", cache.peek<String>("k"))
        assertEquals("two", cache.fetch("k", 100) { "two" })
        assertEquals(0L, cache.ageMs("k"))
    }

    @Test fun forceRefreshesFreshValue() = runBlocking {
        val cache = FloraDataCache { 0 }
        cache.put("k", "old")
        assertEquals("new", cache.fetch("k", force = true) { "new" })
    }

    @Test fun concurrentForcedAndOrdinaryFetchesShareLoader() = runBlocking {
        val cache = FloraDataCache { 0 }
        cache.put("k", "old")
        val result = CompletableDeferred<String>()
        var calls = 0
        val first = async(start = CoroutineStart.UNDISPATCHED) {
            cache.fetch("k", force = true) { calls++; result.await() }
        }
        val second = async(start = CoroutineStart.UNDISPATCHED) {
            cache.fetch("k", force = true) { calls++; "wrong" }
        }
        val third = async(start = CoroutineStart.UNDISPATCHED) {
            cache.fetch("k") { calls++; "wrong" }
        }
        result.complete("new")
        assertEquals(listOf("new", "new", "new"), listOf(first.await(), second.await(), third.await()))
        assertEquals(1, calls)
    }

    @Test fun nullAndExceptionsAreRetried() = runBlocking {
        val cache = FloraDataCache()
        assertNull(cache.fetch<String>("k") { null })
        assertNull(cache.ageMs("k"))
        assertNull(cache.fetch<String>("k") { throw IllegalStateException("offline") })
        assertNull(cache.peek<String>("k"))
        assertEquals("ok", cache.fetch("k") { "ok" })
        assertNull(cache.fetch<String>("k", force = true) { throw IllegalStateException("offline") })
        assertEquals("ok", cache.peek<String>("k"))
    }

    @Test fun cancellationPropagatesAndFlightCanRetry() = runBlocking {
        val cache = FloraDataCache()
        val owner = launch(start = CoroutineStart.UNDISPATCHED) {
            cache.fetch<String>("k") { CompletableDeferred<String>().await() }
        }
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { cache.fetch("k") { "wrong" } }
        owner.cancelAndJoin()
        try {
            waiter.await()
            fail("Cancellation must propagate")
        } catch (_: CancellationException) {
            assertNull(cache.peek<String>("k"))
        }
        assertEquals("ok", cache.fetch("k") { "ok" })
    }

    @Test fun cancelledWaiterDoesNotCancelOwner() = runBlocking {
        val cache = FloraDataCache()
        val result = CompletableDeferred<String>()
        val owner = async(start = CoroutineStart.UNDISPATCHED) { cache.fetch("k") { result.await() } }
        val waiter = async(start = CoroutineStart.UNDISPATCHED) { cache.fetch("k") { "wrong" } }
        waiter.cancelAndJoin()
        result.complete("ok")
        assertEquals("ok", owner.await())
    }

    @Test fun clearRejectsLateFlightAndAllowsNewFlight() = runBlocking {
        val cache = FloraDataCache()
        val result = CompletableDeferred<String>()
        val old = async(start = CoroutineStart.UNDISPATCHED) { cache.fetch("k") { result.await() } }
        cache.clear()
        assertEquals("new", cache.fetch("k") { "new" })
        result.complete("old")
        assertNull(old.await())
        assertEquals("new", cache.peek<String>("k"))
        cache.clear()
        assertNull(cache.peek<String>("k"))
        assertNull(cache.ageMs("k"))
    }

    @Test fun invalidateAndPrefixDetachFlights() = runBlocking {
        val cache = FloraDataCache()
        cache.put("a:1", "one")
        cache.put("b:1", "two")
        val result = CompletableDeferred<String>()
        val pending = async(start = CoroutineStart.UNDISPATCHED) { cache.fetch("a:2") { result.await() } }
        cache.invalidatePrefix("a:")
        result.complete("late")
        assertNull(pending.await())
        assertNull(cache.peek<String>("a:1"))
        assertNull(cache.peek<String>("a:2"))
        assertEquals("two", cache.peek<String>("b:1"))
        cache.invalidate("b:1")
        assertNull(cache.peek<String>("b:1"))
    }

    @Test fun putSupersedesInFlightValue() = runBlocking {
        val cache = FloraDataCache()
        val result = CompletableDeferred<String>()
        val pending = async(start = CoroutineStart.UNDISPATCHED) { cache.fetch("k") { result.await() } }
        cache.put("k", "mutation")
        result.complete("old")
        assertNull(pending.await())
        assertEquals("mutation", cache.peek<String>("k"))
    }

    @Test fun boundedLruRetainsRecentlyReadEntry() {
        val cache = FloraDataCache()
        repeat(64) { cache.put("$it", it) }
        assertEquals(0, cache.peek<Int>("0"))
        cache.put("64", 64)
        assertNull(cache.peek<Int>("1"))
        assertEquals(0, cache.peek<Int>("0"))
        assertEquals(64, (0..64).count { cache.peek<Int>("$it") != null })
    }

    @Test fun noOpIsPassthroughWithoutStoringData() = runBlocking {
        val cache = FloraDataCache.noOp()
        cache.put("k", "fixture")
        assertEquals("loaded", cache.fetch("k") { "loaded" })
        assertNull(cache.peek<String>("k"))
        assertNull(cache.ageMs("k"))
        assertNull(cache.fetch<String>("k") { throw IllegalStateException("offline") })
        cache.invalidate("k")
        cache.invalidatePrefix("k")
        cache.clear()
        assertNull(cache.peek<String>("k"))
    }

    @Test fun threadSafeSingleFlightAcrossDispatchers() {
        val cache = FloraDataCache()
        val entered = CountDownLatch(1)
        val finish = CountDownLatch(1)
        val pool = Executors.newFixedThreadPool(4)
        try {
            val first = pool.submit<String?> {
                runBlocking { cache.fetch("k") {
                    entered.countDown()
                    check(finish.await(5, TimeUnit.SECONDS))
                    "ok"
                } }
            }
            assertTrue(entered.await(5, TimeUnit.SECONDS))
            val others = (1..3).map { pool.submit<String?> { runBlocking { cache.fetch("k") { "wrong" } } } }
            finish.countDown()
            assertEquals("ok", first.get(5, TimeUnit.SECONDS))
            others.forEach { assertEquals("ok", it.get(5, TimeUnit.SECONDS)) }
        } finally {
            finish.countDown()
            pool.shutdownNow()
        }
    }
}
