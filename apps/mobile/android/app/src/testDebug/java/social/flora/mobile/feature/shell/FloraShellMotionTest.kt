package social.flora.mobile.feature.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraMotion

class FloraShellMotionTest {

    @Test
    fun `drawer open duration is distance-scaled with the base floor`() {
        assertEquals(FloraMotion.OPEN_MS, drawerOpenDurationMs(0f))
        assertEquals(450, drawerOpenDurationMs(0f))
        assertEquals(225, drawerOpenDurationMs(0.5f))
        assertEquals(FloraMotion.BASE_MS, drawerOpenDurationMs(0.99f))
        assertEquals(FloraMotion.BASE_MS, drawerOpenDurationMs(1f))
    }

    @Test
    fun `drawer close duration is distance-scaled with the base floor`() {
        assertEquals(FloraMotion.CLOSE_MS, drawerCloseDurationMs(1f))
        assertEquals(300, drawerCloseDurationMs(1f))
        assertEquals(150, drawerCloseDurationMs(0.5f))
        assertEquals(270, drawerCloseDurationMs(0.9f))
        assertEquals(FloraMotion.BASE_MS, drawerCloseDurationMs(0.1f))
        assertEquals(FloraMotion.BASE_MS, drawerCloseDurationMs(0f))
    }

    @Test
    fun `drawer drag settle follows the energetic formula and clamps`() {
        val minClamp = drawerDragSettleDurationMs(
            targetOpen = true,
            progress = 0.5f,
            panelWidthDp = 300f,
            velocityDpPerSec = 0f,
        )
        assertEquals(FloraMotion.SETTLE_MAX_MS, minClamp)

        val distanceDriven = drawerDragSettleDurationMs(
            targetOpen = false,
            progress = 0.9f,
            panelWidthDp = 300f,
            velocityDpPerSec = 0f,
        )
        assertEquals(450, distanceDriven)

        val velocityDriven = drawerDragSettleDurationMs(
            targetOpen = false,
            progress = 0.9f,
            panelWidthDp = 300f,
            velocityDpPerSec = -650f,
        )
        assertEquals(415, velocityDriven)

        val floor = drawerDragSettleDurationMs(
            targetOpen = false,
            progress = 0.02f,
            panelWidthDp = 300f,
            velocityDpPerSec = 0f,
        )
        assertEquals(FloraMotion.SETTLE_MIN_MS, floor)

        assertNull(
            drawerDragSettleDurationMs(
                targetOpen = true,
                progress = 1f,
                panelWidthDp = 300f,
                velocityDpPerSec = 0f,
            ),
        )
        assertNull(
            drawerDragSettleDurationMs(
                targetOpen = true,
                progress = 0f,
                panelWidthDp = 0f,
                velocityDpPerSec = 500f,
            ),
        )
    }

    @Test
    fun `drawer close gesture matches the RN ratio and velocity thresholds`() {
        assertTrue(drawerSwipeShouldClose(progress = 0.71f, velocityDpPerSec = 0f))
        assertFalse(drawerSwipeShouldClose(progress = 0.72f, velocityDpPerSec = 0f))
        assertFalse(drawerSwipeShouldClose(progress = 0.9f, velocityDpPerSec = -650f))
        assertTrue(drawerSwipeShouldClose(progress = 0.9f, velocityDpPerSec = -651f))
    }

    @Test
    fun `drawer open gesture matches the RN soft thresholds`() {
        assertTrue(drawerSwipeShouldOpen(progress = 0.13f, panelWidthDp = 300f, velocityDpPerSec = 0f, openMinDp = 30f))
        assertTrue(drawerSwipeShouldOpen(progress = 0.1f, panelWidthDp = 300f, velocityDpPerSec = 0f, openMinDp = 30f))
        assertTrue(drawerSwipeShouldOpen(progress = 0.02f, panelWidthDp = 300f, velocityDpPerSec = 221f, openMinDp = 30f))
        assertFalse(drawerSwipeShouldOpen(progress = 0.02f, panelWidthDp = 300f, velocityDpPerSec = 100f, openMinDp = 30f))
        assertFalse(drawerSwipeShouldOpen(progress = 0.02f, panelWidthDp = 300f, velocityDpPerSec = 220f, openMinDp = 30f))
    }

    @Test
    fun `drawer edge claims only the left strip below top chrome`() {
        assertFalse(drawerShouldClaimEdgeTouch(30f, 80f, edgeMaxX = 60f, chromeBottomY = 120f))
        assertFalse(drawerShouldClaimEdgeTouch(30f, 120f, edgeMaxX = 60f, chromeBottomY = 120f))
        assertFalse(drawerShouldClaimEdgeTouch(70f, 200f, edgeMaxX = 60f, chromeBottomY = 120f))
        assertTrue(drawerShouldClaimEdgeTouch(30f, 121f, edgeMaxX = 60f, chromeBottomY = 120f))
        assertTrue(drawerShouldClaimEdgeTouch(60f, 400f, edgeMaxX = 60f, chromeBottomY = 120f))
    }

    @Test
    fun `drawer edge intent mirrors the RN classify thresholds`() {
        assertEquals(DrawerEdgeIntent.FAIL, classifyDrawerEdgeIntent(2f, 9f, 8f))
        assertEquals(DrawerEdgeIntent.FAIL, classifyDrawerEdgeIntent(6f, 10f, 8f))
        assertEquals(DrawerEdgeIntent.FAIL, classifyDrawerEdgeIntent(-5f, 1f, 8f))
        assertEquals(DrawerEdgeIntent.ACTIVATE, classifyDrawerEdgeIntent(5f, 2f, 8f))
        assertEquals(DrawerEdgeIntent.PENDING, classifyDrawerEdgeIntent(3f, 2f, 8f))
    }

    @Test
    fun `drawer edge drag progress follows the finger and clamps`() {
        assertEquals(0f, drawerEdgeDragProgress(0f, 0f, 300f), 1e-4f)
        assertEquals(0.5f, drawerEdgeDragProgress(0f, 150f, 300f), 1e-4f)
        assertEquals(1f, drawerEdgeDragProgress(0f, 450f, 300f), 1e-4f)
        assertEquals(0f, drawerEdgeDragProgress(0f, -40f, 300f), 1e-4f)
        assertEquals(0.9f, drawerEdgeDragProgress(0.7f, 60f, 300f), 1e-4f)
        assertEquals(0.4f, drawerEdgeDragProgress(0.4f, 100f, 0f), 1e-4f)
    }
}
