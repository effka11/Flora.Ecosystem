package social.flora.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraMotionLogicTest {

    @Test
    fun `settle duration uses the larger velocity or distance duration within the clamp`() {
        assertEquals(
            300,
            FloraSettle.durationMs(
                distance = 0.5f,
                fullSpan = 1f,
                pxPerUnit = 300f,
                velocityPxPerSec = 500f,
                fullSpanMs = 450,
                minMs = 150,
                maxMs = 450,
                minVelocity = 180f,
            ),
        )
        assertEquals(
            450,
            FloraSettle.durationMs(
                distance = 1f,
                fullSpan = 1f,
                pxPerUnit = 1000f,
                velocityPxPerSec = 100f,
                fullSpanMs = 450,
                minMs = 150,
                maxMs = 450,
                minVelocity = 180f,
            ),
        )
    }

    @Test
    fun `settle duration snaps immediately for negligible distance or invalid span`() {
        assertNull(FloraSettle.durationMs(0.001f, 1f, 300f, 0f, 450, 150, 450, 180f))
        assertNull(FloraSettle.durationMs(1f, 0f, 300f, 0f, 450, 150, 450, 180f))
    }

    @Test
    fun `pager snap ports flick direction rounding and bounds`() {
        val width = 300f
        assertEquals(width, FloraPagerSnap.snapPagerOffset(0.02f * width, width, 2, -221f), 0f)
        assertEquals(0f, FloraPagerSnap.snapPagerOffset(0.98f * width, width, 2, 221f), 0f)
        assertEquals(0f, FloraPagerSnap.snapPagerOffset(0.4f * width, width, 2, 0f), 0f)
        assertEquals(width, FloraPagerSnap.snapPagerOffset(0.6f * width, width, 2, 0f), 0f)
        assertEquals(width, FloraPagerSnap.snapPagerOffset(1.5f * width, width, 2, -500f), 0f)
    }

    @Test
    fun `drawer timing and sheet helpers mirror RN state transitions`() {
        assertEquals(225, FloraDrawerTiming.openMs(0.5f))
        assertEquals(150, FloraDrawerTiming.openMs(0.1f))
        assertEquals(150, FloraDrawerTiming.closeMs(0.1f))
        assertEquals(0f, FloraSheetMotion.firstPaintProgress(false), 0f)
        assertEquals(1f, FloraSheetMotion.firstPaintProgress(true), 0f)
        assertTrue(FloraSheetMotion.shouldPresent(true, false))
        assertTrue(FloraSheetMotion.shouldPresent(false, true))
        assertFalse(FloraSheetMotion.shouldPresent(false, false))
        assertTrue(FloraSheetMotion.openRising(null, true))
        assertTrue(FloraSheetMotion.openRising(false, true))
        assertFalse(FloraSheetMotion.openRising(true, true))
        assertTrue(FloraSheetMotion.closeFalling(true, false))
        assertFalse(FloraSheetMotion.closeFalling(null, false))
        assertTrue(FloraSheetMotion.shouldCommitClose(false))
        assertFalse(FloraSheetMotion.shouldCommitClose(true))
    }
}
