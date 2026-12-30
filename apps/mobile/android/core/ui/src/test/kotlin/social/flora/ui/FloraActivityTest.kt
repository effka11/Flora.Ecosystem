package social.flora.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraActivityTest {

    @Test
    fun `owners remain busy until every active reason clears`() {
        val owner = Any()
        FloraActivity.clearOwner(owner)

        FloraActivity.set(owner, FloraActivityReason.DRAG, true)
        FloraActivity.set(owner, FloraActivityReason.ROUTE, true)
        assertFalse(FloraActivity.isSettled())

        FloraActivity.set(owner, FloraActivityReason.DRAG, false)
        assertFalse(FloraActivity.isSettled())

        FloraActivity.set(owner, FloraActivityReason.ROUTE, false)
        assertTrue(FloraActivity.isSettled())
    }

    @Test
    fun `pager batch swap does not flap settled`() {
        val owner = Any()
        val transitions = mutableListOf<Boolean>()
        val unsubscribe = FloraActivity.subscribeSettled { transitions += it }
        try {
            FloraActivity.setPagerBusy(owner, touch = true, pager = false, strip = false)
            FloraActivity.setPagerBusy(owner, touch = false, pager = true, strip = false)
            FloraActivity.setPagerBusy(owner, touch = false, pager = false, strip = false)

            assertEquals(listOf(false, true), transitions)
        } finally {
            FloraActivity.clearOwner(owner)
            unsubscribe()
        }
    }

    @Test
    fun `clear owner removes every reason`() {
        val owner = Any()
        FloraActivity.set(owner, FloraActivityReason.MOMENTUM, true)
        FloraActivity.set(owner, FloraActivityReason.MOUNT, true)

        FloraActivity.clearOwner(owner)

        assertTrue(FloraActivity.isSettled())
    }

    @Test
    fun `subscriber receives settled transitions and can unsubscribe`() {
        val owner = Any()
        val transitions = mutableListOf<Boolean>()
        val unsubscribe = FloraActivity.subscribeSettled { transitions += it }
        FloraActivity.set(owner, FloraActivityReason.STRIP, true)
        FloraActivity.set(owner, FloraActivityReason.STRIP, false)
        unsubscribe()
        FloraActivity.set(owner, FloraActivityReason.PAGER, true)
        FloraActivity.set(owner, FloraActivityReason.PAGER, false)

        assertEquals(listOf(false, true), transitions)
    }
}
