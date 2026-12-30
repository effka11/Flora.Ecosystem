package social.flora.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraOverlayMotionTest {

    @Test
    fun `sheet drag progress converts drag offset into clamped progress`() {
        assertEquals(1f, floraSheetDragProgress(1f, 0f, 1000f), 0f)
        assertEquals(0.75f, floraSheetDragProgress(1f, 250f, 1000f), 0f)
        assertEquals(0f, floraSheetDragProgress(1f, 2000f, 1000f), 0f)
        assertEquals(0.4f, floraSheetDragProgress(0.5f, 100f, 1000f), 0f)
        assertEquals(1f, floraSheetDragProgress(1.5f, 0f, 0f), 0f)
        assertEquals(0.25f, floraSheetDragProgress(0.25f, 0f, 0f), 0f)
    }

    @Test
    fun `sheet drag dismiss uses distance or fast downward velocity`() {
        assertTrue(
            floraSheetDragDismiss(
                dragOffsetPx = 100f,
                velocityPxPerSec = 0f,
                dismissThresholdPx = 80f,
                dismissVelocityPxPerSec = 800f,
            ),
        )
        assertTrue(
            floraSheetDragDismiss(
                dragOffsetPx = 50f,
                velocityPxPerSec = 801f,
                dismissThresholdPx = 80f,
                dismissVelocityPxPerSec = 800f,
            ),
        )
        assertFalse(
            floraSheetDragDismiss(
                dragOffsetPx = 50f,
                velocityPxPerSec = 800f,
                dismissThresholdPx = 80f,
                dismissVelocityPxPerSec = 800f,
            ),
        )
        assertFalse(
            floraSheetDragDismiss(
                dragOffsetPx = 80f,
                velocityPxPerSec = 0f,
                dismissThresholdPx = 80f,
                dismissVelocityPxPerSec = 800f,
            ),
        )
        assertFalse(
            floraSheetDragDismiss(
                dragOffsetPx = 0f,
                velocityPxPerSec = -500f,
                dismissThresholdPx = 80f,
                dismissVelocityPxPerSec = 800f,
            ),
        )
    }

    @Test
    fun `sheet drag settle duration clamps between 150 and 450 ms`() {
        assertEquals(450, floraSheetDragSettleMs(1f, 0f, 1000f, 0f))
        assertEquals(150, floraSheetDragSettleMs(0.2f, 0f, 100f, 1000f))
        assertEquals(400, floraSheetDragSettleMs(0.8f, 0f, 1000f, 2000f))
        assertEquals(400, floraSheetDragSettleMs(0.8f, 0f, 1000f, -2000f))
        assertEquals(450, floraSheetDragSettleMs(0.25f, 1f, 1000f, 0f))
    }

    @Test
    fun `sheet drag settle snaps for negligible distance or invalid height`() {
        assertNull(floraSheetDragSettleMs(0.9996f, 1f, 1000f, 0f))
        assertNull(floraSheetDragSettleMs(1f, 0f, 0f, 0f))
    }
}
