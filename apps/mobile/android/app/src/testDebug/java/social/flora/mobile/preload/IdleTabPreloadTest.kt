package social.flora.mobile.preload

import org.junit.Assert.*
import org.junit.Test

internal class PreloadTestClock {
    var now = 0L
    private data class Timer(val at: Long, val callback: () -> Unit)
    private val timers = mutableListOf<Timer>()
    val schedule: IdlePreloadSchedule = { delay, callback ->
        val timer = Timer(now + delay, callback)
        timers.add(timer)
        val cancel: () -> Unit = { timers.remove(timer); Unit }
        cancel
    }
    fun advance(ms: Long) {
        val end = now + ms
        var count = 0
        while (true) {
            val next = timers.filter { it.at <= end }.minByOrNull { it.at } ?: break
            check(count++ < 1000)
            timers.remove(next)
            now = next.at
            next.callback()
        }
        now = end
    }
}

class IdleTabPreloadTest {
    private val allow = IdleTabPreloadGate("android", true, true, true, 400, false, false, true, 120)

    @Test fun gateMatrixAndFireRecheck() {
        assertTrue(canPrefetchIdleTab(allow))
        listOf(
            allow.copy(platform = "ios"), allow.copy(platform = "web"),
            allow.copy(appActive = false), allow.copy(dataSuccess = false),
            allow.copy(scrollSettled = false), allow.copy(quietForMs = 399),
            allow.copy(tabActive = true), allow.copy(alreadyPrefetched = true),
            allow.copy(predecessorComplete = false), allow.copy(predecessorCompleteForMs = 119),
        ).forEach { assertFalse(it.toString(), canPrefetchIdleTab(it)) }
        fun fire(g: IdleTabPreloadGate, cancelled: Boolean = false) = IdleTabPrefetchFireGate(
            cancelled, g.platform, g.appActive, g.dataSuccess, g.scrollSettled, g.quietForMs,
            g.tabActive, g.predecessorComplete, g.predecessorCompleteForMs,
        )
        assertTrue(canRunQueuedIdleTabPrefetch(fire(allow)))
        assertFalse(canRunQueuedIdleTabPrefetch(fire(allow, true)))
        assertFalse(canRunQueuedIdleTabPrefetch(fire(allow.copy(quietForMs = 399))))
    }

    @Test fun quietTimerAndBusyReset() {
        val clock = PreloadTestClock()
        var settled = true
        var calls = 0
        val controller = IdleTabPreloadController(clock.schedule, { settled },
            { IdleTabPreloadSnapshot("android", true, true, false, true, 120) },
            { calls++ }, now = { clock.now })
        controller.evaluate()
        assertTrue(controller.hasPendingTimer())
        clock.advance(399)
        assertEquals(0, calls)
        assertEquals(399L, controller.quietForMs())
        settled = false
        controller.onScrollSettled(false)
        clock.advance(500)
        assertEquals(0L, controller.quietForMs())
        assertFalse(controller.hasPendingTimer())
        settled = true
        controller.onScrollSettled(true)
        clock.advance(400)
        assertEquals(1, calls)
        assertTrue(controller.hasPrefetched())
        controller.evaluate()
        assertEquals(1, calls)
    }

    @Test fun waitsForPredecessorThenSerialGap() {
        val clock = PreloadTestClock()
        var at: Long? = null
        var calls = 0
        val controller = IdleTabPreloadController(clock.schedule, { true },
            { IdleTabPreloadSnapshot("android", true, true, false, at != null, at?.let { clock.now - it } ?: 0) },
            { calls++ }, now = { clock.now })
        controller.evaluate()
        clock.advance(1000)
        assertEquals(0, calls)
        at = clock.now
        controller.evaluate()
        clock.advance(119)
        assertEquals(0, calls)
        clock.advance(1)
        assertEquals(1, calls)
    }

    @Test fun activeTabSkipRemainsLatchedAfterUnlatch() {
        val clock = PreloadTestClock()
        var active = true
        var skips = 0
        val controller = IdleTabPreloadController(clock.schedule, { false },
            { IdleTabPreloadSnapshot("android", false, false, active, false, 0) },
            { fail("Active tab must skip") }, { skips++ }, { clock.now })
        controller.evaluate()
        assertEquals(1, skips)
        active = false
        controller.unlatch()
        controller.evaluate()
        assertTrue(controller.hasPrefetched())
        assertEquals(1, skips)
    }

    @Test fun backgroundCancelsTimerAndResumeRestartsQuietWindow() {
        val clock = PreloadTestClock()
        var active = true
        var calls = 0
        val controller = IdleTabPreloadController(clock.schedule, { true },
            { IdleTabPreloadSnapshot("android", active, true, false, true, 120) },
            { calls++ }, now = { clock.now })
        controller.evaluate()
        clock.advance(300)
        active = false
        controller.onAppActive(false)
        clock.advance(500)
        assertEquals(0, calls)
        active = true
        controller.onAppActive(true)
        clock.advance(399)
        assertEquals(0, calls)
        clock.advance(1)
        assertEquals(1, calls)
        controller.unlatch()
        controller.dispose()
        controller.evaluate()
        clock.advance(500)
        assertEquals(1, calls)
    }

    @Test fun serializerSingleFlightGapAndIdempotentRelease() {
        val clock = PreloadTestClock()
        val serializer = IdleTabPreloadSerializer(clock.schedule, { clock.now })
        val first = Any()
        var release: () -> Unit = {}
        var secondCalls = 0
        serializer.enqueue(first, { release = it })
        serializer.enqueue(Any(), { secondCalls++ })
        clock.advance(1000)
        assertEquals(0, secondCalls)
        serializer.release(Any())
        assertTrue(serializer.isOwnerInFlight(first))
        release()
        clock.advance(119)
        release()
        assertEquals(0, secondCalls)
        clock.advance(1)
        assertEquals(1, secondCalls)
        serializer.dispose()
        assertFalse(serializer.isInFlight())
    }

    @Test fun queuedAbortUnlatchesAndCanRetry() {
        val clock = PreloadTestClock()
        val serializer = IdleTabPreloadSerializer(clock.schedule, { clock.now })
        val owner = Any()
        var canRun = true
        var runs = 0
        lateinit var controller: IdleTabPreloadController
        controller = IdleTabPreloadController(clock.schedule, { true },
            { IdleTabPreloadSnapshot("android", true, true, false, true, 120) },
            { serializer.enqueue(owner, { runs++; it() }, { canRun }, { controller.unlatch() }) },
            now = { clock.now })
        val blocker = Any()
        serializer.enqueue(blocker, {})
        controller.evaluate()
        clock.advance(400)
        assertTrue(controller.hasPrefetched())
        serializer.release(blocker)
        canRun = false
        clock.advance(120)
        assertEquals(0, runs)
        assertFalse(controller.hasPrefetched())
        canRun = true
        controller.evaluate()
        assertEquals(1, runs)
    }

    @Test fun dropQueuedPreservesInflightAndDisposeDropsTimers() {
        val clock = PreloadTestClock()
        val serializer = IdleTabPreloadSerializer(clock.schedule, { clock.now })
        val owner = Any()
        val queued = Any()
        var unlatched = false
        serializer.enqueue(owner, {})
        serializer.enqueue(queued, { fail("Dropped work") })
        abortQueuedIdleTabPrefetch(serializer, queued) { unlatched = true }
        assertTrue(unlatched)
        assertTrue(serializer.isOwnerInFlight(owner))
        assertFalse(serializer.isOwnerQueuedOrInFlight(queued))
        serializer.release(owner)
        serializer.enqueue(Any(), { fail("Disposed work") })
        serializer.dispose()
        clock.advance(1000)
        assertFalse(serializer.isInFlight())
    }

    @Test fun stageEpochStampsAndSubscriptions() {
        assertEquals(IdleTabStage.MESSAGES, IdleTabStage.NOTIFICATIONS.predecessor)
        assertNull(IdleTabStage.MESSAGES.predecessor)
        IdleTabStage.entries.forEach { stage ->
            beginIdleTabPreloadEpoch(stage)
            var notifications = 0
            val unsubscribe = subscribeIdleTabPreloadComplete(stage) { notifications++ }
            assertNull(getIdleTabPreloadCompleteAt(stage))
            markIdleTabPreloadComplete(stage, 10)
            markIdleTabPreloadComplete(stage, 20)
            assertEquals(10L, getIdleTabPreloadCompleteAt(stage))
            assertEquals(1, notifications)
            beginIdleTabPreloadEpoch(stage)
            assertNull(getIdleTabPreloadCompleteAt(stage))
            assertEquals(2, notifications)
            unsubscribe()
            markIdleTabPreloadComplete(stage, 30)
            assertEquals(2, notifications)
        }
    }
}
