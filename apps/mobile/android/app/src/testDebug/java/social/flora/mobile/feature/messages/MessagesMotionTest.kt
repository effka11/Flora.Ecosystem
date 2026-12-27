package social.flora.mobile.feature.messages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MessagesMotionTest {

    @Test
    fun `composer growth rows and target height mirror RN composeInputHeight`() {
        assertEquals(1, threadComposerRows(0))
        assertEquals(1, threadComposerRows(1))
        assertEquals(2, threadComposerRows(2))
        assertEquals(THREAD_COMPOSE_MAX_LINES, threadComposerRows(THREAD_COMPOSE_MAX_LINES))
        assertEquals(THREAD_COMPOSE_MAX_LINES, threadComposerRows(12))

        assertEquals(43f, threadComposerTargetHeightDp(1), 0.001f)
        assertEquals(65f, threadComposerTargetHeightDp(2), 0.001f)
        assertEquals(153f, threadComposerTargetHeightDp(6), 0.001f)
        assertEquals(153f, threadComposerTargetHeightDp(12), 0.001f)
    }

    @Test
    fun `bubble menu motion and scale mirror RN resolveMenuPanelMotion`() {
        val belowOwn = threadBubbleMenuMotion(ThreadMenuPlacement.BELOW, isFromMe = true)
        assertEquals(2.5f, belowOwn.emergeXDp, 0.001f)
        assertEquals(-8f, belowOwn.emergeYDp, 0.001f)
        assertEquals(1f, belowOwn.originX, 0.001f)
        assertEquals(0f, belowOwn.originY, 0.001f)

        val belowPeer = threadBubbleMenuMotion(ThreadMenuPlacement.BELOW, isFromMe = false)
        assertEquals(-2.5f, belowPeer.emergeXDp, 0.001f)
        assertEquals(-8f, belowPeer.emergeYDp, 0.001f)
        assertEquals(0f, belowPeer.originX, 0.001f)
        assertEquals(0f, belowPeer.originY, 0.001f)

        val aboveOwn = threadBubbleMenuMotion(ThreadMenuPlacement.ABOVE, isFromMe = true)
        assertEquals(2.5f, aboveOwn.emergeXDp, 0.001f)
        assertEquals(8f, aboveOwn.emergeYDp, 0.001f)
        assertEquals(1f, aboveOwn.originX, 0.001f)
        assertEquals(1f, aboveOwn.originY, 0.001f)

        val abovePeer = threadBubbleMenuMotion(ThreadMenuPlacement.ABOVE, isFromMe = false)
        assertEquals(-2.5f, abovePeer.emergeXDp, 0.001f)
        assertEquals(8f, abovePeer.emergeYDp, 0.001f)
        assertEquals(0f, abovePeer.originX, 0.001f)
        assertEquals(1f, abovePeer.originY, 0.001f)

        assertEquals(0.92f, threadBubbleMenuScale(0f), 0.0001f)
        assertEquals(0.96f, threadBubbleMenuScale(0.5f), 0.0001f)
        assertEquals(1f, threadBubbleMenuScale(1f), 0.0001f)
        assertEquals(0.92f, threadBubbleMenuScale(-1f), 0.0001f)
        assertEquals(1f, threadBubbleMenuScale(2f), 0.0001f)
    }

    @Test
    fun `online dot values and snap rules mirror RN OnlineStatusDot`() {
        val offline = messagesOnlineDotValues(online = false)
        assertEquals(0f, offline.opacity, 0.001f)
        assertEquals(0.55f, offline.scale, 0.001f)

        val online = messagesOnlineDotValues(online = true)
        assertEquals(1f, online.opacity, 0.001f)
        assertEquals(1f, online.scale, 0.001f)

        assertTrue(messagesOnlineDotShouldSnap(identityChanged = true, reduceMotion = false))
        assertTrue(messagesOnlineDotShouldSnap(identityChanged = false, reduceMotion = null))
        assertTrue(messagesOnlineDotShouldSnap(identityChanged = false, reduceMotion = true))
        assertFalse(messagesOnlineDotShouldSnap(identityChanged = false, reduceMotion = false))
    }
}
