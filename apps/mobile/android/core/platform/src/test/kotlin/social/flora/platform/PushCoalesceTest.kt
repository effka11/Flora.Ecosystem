package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PushCoalesceTest {
    private class FakeScheduler : PushTimerScheduler {
        var now = 0L
        private var nextId = 0L
        private val pending = LinkedHashMap<Long, Pair<Long, () -> Unit>>()

        override fun schedule(delayMs: Long, task: () -> Unit): PushCancellable {
            val id = nextId++
            pending[id] = (now + delayMs) to task
            return PushCancellable { pending.remove(id) }
        }

        fun advance(ms: Long) {
            now += ms
            while (true) {
                val ready = pending.entries
                    .filter { it.value.first <= now }
                    .minByOrNull { it.value.first }
                    ?: break
                pending.remove(ready.key)
                ready.value.second()
            }
        }
    }

    private val scheduler = FakeScheduler()
    private val scroll = ScrollSettledGate()
    private val coalescers = PushRefreshCoalescers(scheduler, scroll)
    private var fires = 0

    private fun setup() {
        fires = 0
        coalescers.conversations.scheduleRefresh { fires += 1 }
    }

    @Test
    fun `does not fire before 400ms and fires at default delay`() {
        setup()
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS - 1)
        assertEquals(0, fires)
        scheduler.advance(1)
        assertEquals(1, fires)
    }

    @Test
    fun `rescheduling before fire resets the debounce`() {
        setup()
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS - 50)
        coalescers.conversations.scheduleRefresh { fires += 1 }
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS - 50)
        assertEquals(0, fires)
        scheduler.advance(50)
        assertEquals(1, fires)
    }

    @Test
    fun `focused list uses 100ms and reset restores default`() {
        coalescers.conversations.focused = true
        setup()
        scheduler.advance(PushCoalescer.FOCUSED_COALESCE_MS - 1)
        assertEquals(0, fires)
        scheduler.advance(1)
        assertEquals(1, fires)

        coalescers.conversations.focused = true
        coalescers.reset()
        setup()
        scheduler.advance(PushCoalescer.FOCUSED_COALESCE_MS)
        assertEquals(0, fires)
        scheduler.advance(
            PushCoalescer.DEFAULT_COALESCE_MS - PushCoalescer.FOCUSED_COALESCE_MS,
        )
        assertEquals(1, fires)
    }

    @Test
    fun `reset clears a pending timer so it never fires`() {
        setup()
        coalescers.conversations.reset()
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS)
        assertEquals(0, fires)
    }

    @Test
    fun `busy scroll defers the refetch until settle`() {
        val owner = Any()
        scroll.setActivity(owner, "drag", true)
        assertFalse(scroll.isSettled())
        setup()
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS)
        assertEquals(0, fires)
        scroll.setActivity(owner, "drag", false)
        assertTrue(scroll.isSettled())
        assertEquals(1, fires)
    }

    @Test
    fun `a new schedule while waiting for idle restarts the debounce`() {
        val owner = Any()
        scroll.setActivity(owner, "drag", true)
        setup()
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS)
        coalescers.conversations.scheduleRefresh { fires += 1 }
        scroll.setActivity(owner, "drag", false)
        assertEquals(0, fires)
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS)
        assertEquals(1, fires)
    }

    @Test
    fun `notification burst coalesces into one refetch`() {
        var notificationFires = 0
        coalescers.notifications.scheduleRefresh { notificationFires += 1 }
        coalescers.notifications.scheduleRefresh { notificationFires += 1 }
        coalescers.notifications.scheduleRefresh { notificationFires += 1 }
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS)
        assertEquals(1, notificationFires)
    }

    @Test
    fun `other scroll owners keep the shared gate busy across both lists`() {
        val owner = Any()
        scroll.setActivity(owner, "pager", true)
        var conversationFires = 0
        var notificationFires = 0
        coalescers.conversations.scheduleRefresh { conversationFires += 1 }
        coalescers.notifications.scheduleRefresh { notificationFires += 1 }
        scheduler.advance(PushCoalescer.DEFAULT_COALESCE_MS)
        assertEquals(0, conversationFires)
        assertEquals(0, notificationFires)
        scroll.setActivity(owner, "pager", false)
        assertEquals(1, conversationFires)
        assertEquals(1, notificationFires)
    }
}
