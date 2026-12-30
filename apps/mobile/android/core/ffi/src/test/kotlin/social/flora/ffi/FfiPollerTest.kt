package social.flora.ffi

import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FfiPollerTest {
    private class FakeTransport : FfiTransport {
        var subscribeResult = 42L
        val subscribeMasks = ArrayList<Int>()
        val unsubscribeIds = ArrayList<Long>()
        var pollHandler: (Int, LongArray) -> ByteArray? = { _, report ->
            report[0] = FfiAbi.OK.toLong()
            report[1] = 0L
            null
        }

        override fun available(): Boolean = true

        override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

        override fun subscribe(mask: Int): Long {
            subscribeMasks.add(mask)
            return subscribeResult
        }

        override fun unsubscribe(id: Long): Int {
            unsubscribeIds.add(id)
            return FfiAbi.OK
        }

        override fun pollEvents(capacity: Int, report: LongArray): ByteArray? =
            pollHandler(capacity, report)

        override fun command(kind: Int, requestId: Long, payload: ByteArray?): Int = FfiAbi.OK

        override fun cancel(requestId: Long): Int = FfiAbi.OK

        override fun configureStateStore(path: String): Int = FfiAbi.OK
    }

    @Test
    fun `start subscribes once and stop unsubscribes once`() {
        val transport = FakeTransport()
        val poller = FfiPoller(transport) {}
        try {
            assertEquals(42L, poller.start(0x3))
            assertEquals(42L, poller.start(0x7))
            assertEquals(listOf(0x3), transport.subscribeMasks)
            assertEquals(42L, poller.subscriptionId)
        } finally {
            poller.stop()
        }
        assertEquals(listOf(42L), transport.unsubscribeIds)
        poller.stop()
        assertEquals(listOf(42L), transport.unsubscribeIds)
        assertEquals(0L, poller.subscriptionId)
    }

    @Test
    fun `start returns zero when the core refuses the subscription`() {
        val transport = FakeTransport().apply { subscribeResult = 0L }
        val poller = FfiPoller(transport) {}
        assertEquals(0L, poller.start(1))
        assertEquals(0L, poller.subscriptionId)
        poller.stop()
        assertTrue(transport.unsubscribeIds.isEmpty())
    }

    @Test
    fun `wake drains frames to the callback`() {
        val transport = FakeTransport()
        val bytes = encodeFrame(kind = 2, payload = "{}", generation = 9)
        transport.pollHandler = { _, report ->
            report[0] = FfiAbi.OK.toLong()
            report[1] = bytes.size.toLong()
            bytes
        }
        val latch = CountDownLatch(1)
        val delivered = CopyOnWriteArrayList<FfiFrame>()
        val poller = FfiPoller(transport) { frames ->
            delivered.addAll(frames)
            latch.countDown()
        }
        try {
            assertEquals(42L, poller.start(FfiAbi.ALL_EVENTS_MASK))
            poller.wakeUp()
            assertTrue("no frames delivered after wake", latch.await(5, TimeUnit.SECONDS))
            assertEquals(FfiFrame(kind = 2, generation = 9, payloadVersion = 1, payload = "{}"), delivered.first())
        } finally {
            poller.stop()
        }
    }

    @Test
    fun `grows buffer once on BUFFER_TOO_SMALL`() {
        val transport = FakeTransport()
        val frame = encodeFrame(kind = 3, payload = "{}", generation = 4)
        val capacities = ArrayList<Int>()
        transport.pollHandler = { capacity, report ->
            capacities.add(capacity)
            if (capacities.size == 1) {
                report[0] = FfiAbi.BUFFER_TOO_SMALL.toLong()
                report[1] = 200_000L
                null
            } else {
                report[0] = FfiAbi.OK.toLong()
                report[1] = frame.size.toLong()
                frame
            }
        }
        val poller = FfiPoller(transport) {}
        val frames = poller.drainNow()
        assertEquals(listOf(64 * 1024, 200_000), capacities)
        assertEquals(1, frames.size)
        assertEquals(3, frames.single().kind)
    }

    @Test
    fun `refuses buffer growth beyond the drain ceiling`() {
        val transport = FakeTransport()
        val capacities = ArrayList<Int>()
        transport.pollHandler = { capacity, report ->
            capacities.add(capacity)
            report[0] = FfiAbi.BUFFER_TOO_SMALL.toLong()
            report[1] = 64L * (FfiAbi.ENVELOPE_SIZE + FfiAbi.MAX_PAYLOAD) + 1
            null
        }
        val poller = FfiPoller(transport) {}
        assertTrue(poller.drainNow().isEmpty())
        assertEquals(listOf(64 * 1024), capacities)
    }
}
