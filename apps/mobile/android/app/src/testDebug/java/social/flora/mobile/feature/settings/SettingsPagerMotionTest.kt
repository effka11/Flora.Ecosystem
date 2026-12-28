package social.flora.mobile.feature.settings

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ui.FloraChipTabBounds

class SettingsPagerMotionTest {

    private val delta = 1e-3f

    @Test
    fun `pager pan decisions use horizontal activation and vertical failure`() {
        val active = SettingsPagerMotion.dpToPx(SettingsPagerMotion.PAGER_AXIS_DP, 2.5f)
        val fail = SettingsPagerMotion.dpToPx(SettingsPagerMotion.PAGER_FAIL_Y_DP, 2.5f)
        assertEquals(25f, active, delta)
        assertEquals(50f, fail, delta)

        assertEquals(
            SettingsPagerMotion.PanDecision.PENDING,
            SettingsPagerMotion.panDecision(24.9f, 49.9f, active, fail),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.PENDING,
            SettingsPagerMotion.panDecision(-24.9f, -49.9f, active, fail),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.ACTIVE,
            SettingsPagerMotion.panDecision(25f, 0f, active, fail),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.ACTIVE,
            SettingsPagerMotion.panDecision(-25f, -49f, active, fail),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.FAILED,
            SettingsPagerMotion.panDecision(0f, 50f, active, fail),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.FAILED,
            SettingsPagerMotion.panDecision(0f, -50f, active, fail),
        )
        // Vertical failure wins when both thresholds are crossed at once.
        assertEquals(
            SettingsPagerMotion.PanDecision.FAILED,
            SettingsPagerMotion.panDecision(30f, 50f, active, fail),
        )
    }

    @Test
    fun `chip strip pan threshold is 24 dp on both axes`() {
        val threshold = SettingsPagerMotion.dpToPx(SettingsPagerMotion.CHIP_PAN_AXIS_DP, 2f)
        assertEquals(48f, threshold, delta)
        assertEquals(
            SettingsPagerMotion.PanDecision.PENDING,
            SettingsPagerMotion.panDecision(47f, 47f, threshold, threshold),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.ACTIVE,
            SettingsPagerMotion.panDecision(48f, 0f, threshold, threshold),
        )
        assertEquals(
            SettingsPagerMotion.PanDecision.FAILED,
            SettingsPagerMotion.panDecision(0f, 48f, threshold, threshold),
        )
    }

    @Test
    fun `interpolate clamped matches RN piecewise linear interpolation`() {
        val input = listOf(0f, 100f, 200f)
        val output = listOf(0f, 10f, 50f)
        assertEquals(0f, SettingsPagerMotion.interpolateClamped(-1f, input, output), delta)
        assertEquals(0f, SettingsPagerMotion.interpolateClamped(0f, input, output), delta)
        assertEquals(5f, SettingsPagerMotion.interpolateClamped(50f, input, output), delta)
        assertEquals(10f, SettingsPagerMotion.interpolateClamped(100f, input, output), delta)
        assertEquals(30f, SettingsPagerMotion.interpolateClamped(150f, input, output), delta)
        assertEquals(50f, SettingsPagerMotion.interpolateClamped(200f, input, output), delta)
        assertEquals(50f, SettingsPagerMotion.interpolateClamped(500f, input, output), delta)
        assertEquals(7f, SettingsPagerMotion.interpolateClamped(5f, listOf(0f), listOf(7f)), delta)
        assertEquals(0f, SettingsPagerMotion.interpolateClamped(5f, emptyList(), emptyList()), delta)
        assertEquals(0f, SettingsPagerMotion.interpolateClamped(5f, listOf(0f), listOf(0f, 1f)), delta)
    }

    @Test
    fun `strip follow interpolates typical offsets by pager offset`() {
        val typicals = listOf(0f, 120f, 300f)
        assertEquals(0f, SettingsPagerMotion.followStripOffset(-500f, 1000f, typicals), delta)
        assertEquals(0f, SettingsPagerMotion.followStripOffset(0f, 1000f, typicals), delta)
        assertEquals(60f, SettingsPagerMotion.followStripOffset(500f, 1000f, typicals), delta)
        assertEquals(120f, SettingsPagerMotion.followStripOffset(1000f, 1000f, typicals), delta)
        assertEquals(210f, SettingsPagerMotion.followStripOffset(1500f, 1000f, typicals), delta)
        assertEquals(300f, SettingsPagerMotion.followStripOffset(2000f, 1000f, typicals), delta)
        assertEquals(300f, SettingsPagerMotion.followStripOffset(2500f, 1000f, typicals), delta)
        assertEquals(50f, SettingsPagerMotion.followStripOffset(900f, 1000f, listOf(50f)), delta)
        assertEquals(0f, SettingsPagerMotion.followStripOffset(500f, 0f, typicals), delta)
        assertEquals(0f, SettingsPagerMotion.followStripOffset(500f, 1000f, emptyList()), delta)
    }

    @Test
    fun `pager progress converts offset to fractional page`() {
        assertEquals(0.5f, SettingsPagerMotion.pagerProgress(500f, 1000f), delta)
        assertEquals(2.25f, SettingsPagerMotion.pagerProgress(2250f, 1000f), delta)
        assertEquals(0f, SettingsPagerMotion.pagerProgress(100f, 0f), delta)
    }

    @Test
    fun `typical strip offset keeps a visible chip in place and clamps to range`() {
        assertEquals(
            0f,
            SettingsPagerMotion.typicalStripOffset(
                layoutX = 200f,
                layoutWidth = 100f,
                viewportWidth = 400f,
                maxOffset = 300f,
                padX = 15f,
            ),
            delta,
        )
        assertEquals(
            30f,
            SettingsPagerMotion.typicalStripOffset(
                layoutX = 300f,
                layoutWidth = 100f,
                viewportWidth = 400f,
                maxOffset = 300f,
                padX = 15f,
            ),
            delta,
        )
        assertEquals(
            0f,
            SettingsPagerMotion.typicalStripOffset(
                layoutX = 0f,
                layoutWidth = 50f,
                viewportWidth = 400f,
                maxOffset = 300f,
                padX = 15f,
            ),
            delta,
        )
        assertEquals(
            300f,
            SettingsPagerMotion.typicalStripOffset(
                layoutX = 600f,
                layoutWidth = 100f,
                viewportWidth = 400f,
                maxOffset = 300f,
                padX = 15f,
            ),
            delta,
        )
        assertEquals(
            0f,
            SettingsPagerMotion.typicalStripOffset(100f, 100f, 400f, 0f, 15f),
            delta,
        )
        assertEquals(
            0f,
            SettingsPagerMotion.typicalStripOffset(100f, 100f, 0f, 300f, 15f),
            delta,
        )
    }

    @Test
    fun `typical strip offsets require every chip layout`() {
        val bounds = listOf(
            FloraChipTabBounds(left = 0f, width = 100f),
            FloraChipTabBounds(left = 300f, width = 100f),
        )
        assertEquals(
            listOf(0f, 30f),
            SettingsPagerMotion.typicalStripOffsets(
                bounds = bounds,
                viewportWidth = 400f,
                maxOffset = 400f,
                padX = 15f,
            ),
        )
        assertNull(
            SettingsPagerMotion.typicalStripOffsets(
                bounds = listOf(FloraChipTabBounds(0f, 100f), null),
                viewportWidth = 400f,
                maxOffset = 400f,
                padX = 15f,
            ),
        )
        assertNull(
            SettingsPagerMotion.typicalStripOffsets(
                bounds = emptyList(),
                viewportWidth = 400f,
                maxOffset = 400f,
                padX = 0f,
            ),
        )
    }

    @Test
    fun `max strip offset is content width minus viewport`() {
        assertEquals(400f, SettingsPagerMotion.maxStripOffset(800f, 400f), delta)
        assertEquals(0f, SettingsPagerMotion.maxStripOffset(300f, 400f), delta)
        assertEquals(0f, SettingsPagerMotion.maxStripOffset(0f, 0f), delta)
    }

    @Test
    fun `drag offsets follow finger and clamp to content range`() {
        assertEquals(100f, SettingsPagerMotion.pagerDragOffset(0f, -100f, 3000f), delta)
        assertEquals(150f, SettingsPagerMotion.pagerDragOffset(200f, 50f, 3000f), delta)
        assertEquals(0f, SettingsPagerMotion.pagerDragOffset(100f, 500f, 3000f), delta)
        assertEquals(3000f, SettingsPagerMotion.pagerDragOffset(2900f, -500f, 3000f), delta)
        assertEquals(0f, SettingsPagerMotion.pagerDragOffset(0f, 0f, -10f), delta)

        assertEquals(50f, SettingsPagerMotion.stripDragOffset(0f, -50f, 300f), delta)
        assertEquals(0f, SettingsPagerMotion.stripDragOffset(50f, 200f, 300f), delta)
        assertEquals(300f, SettingsPagerMotion.stripDragOffset(250f, -100f, 300f), delta)
    }

    @Test
    fun `strip decay starts at 320 dp per second scaled by density`() {
        assertFalse(SettingsPagerMotion.shouldDecayStrip(0f, 1f))
        assertFalse(SettingsPagerMotion.shouldDecayStrip(319.9f, 1f))
        assertFalse(SettingsPagerMotion.shouldDecayStrip(-319.9f, 1f))
        assertTrue(SettingsPagerMotion.shouldDecayStrip(320f, 1f))
        assertTrue(SettingsPagerMotion.shouldDecayStrip(-320f, 1f))
        assertTrue(SettingsPagerMotion.shouldDecayStrip(500f, 1f))
        assertFalse(SettingsPagerMotion.shouldDecayStrip(639.9f, 2f))
        assertTrue(SettingsPagerMotion.shouldDecayStrip(640f, 2f))
        assertTrue(SettingsPagerMotion.shouldDecayStrip(-640f, 2f))
    }

    @Test
    fun `target page rounds or snaps by flick velocity in dp per second`() {
        assertEquals(2, SettingsPagerMotion.targetPageIndex(1999f, 1000f))
        assertEquals(3, SettingsPagerMotion.targetPageIndex(2500f, 1000f))
        assertEquals(0, SettingsPagerMotion.targetPageIndex(100f, 0f))

        val nearest = SettingsPagerMotion.pagerTarget(
            offsetX = 2000f,
            pageWidth = 1000f,
            pageCount = 7,
            fingerVelocityPxPerSec = 0f,
            density = 1f,
        )
        assertEquals(2000f, nearest.offset, delta)
        assertEquals(2, nearest.index)

        val rounded = SettingsPagerMotion.pagerTarget(2600f, 1000f, 7, 0f, 1f)
        assertEquals(3000f, rounded.offset, delta)
        assertEquals(3, rounded.index)

        val nextFlick = SettingsPagerMotion.pagerTarget(2050f, 1000f, 7, -300f, 1f)
        assertEquals(3000f, nextFlick.offset, delta)
        assertEquals(3, nextFlick.index)

        val previousFlick = SettingsPagerMotion.pagerTarget(2950f, 1000f, 7, 300f, 1f)
        assertEquals(2000f, previousFlick.offset, delta)
        assertEquals(2, previousFlick.index)

        // 220 dp/s is not a flick (RN uses a strict > threshold) -> nearest page.
        val atThreshold = SettingsPagerMotion.pagerTarget(1020f, 1000f, 7, -220f, 1f)
        assertEquals(1000f, atThreshold.offset, delta)
        assertEquals(1, atThreshold.index)

        val aboveThreshold = SettingsPagerMotion.pagerTarget(1020f, 1000f, 7, -221f, 1f)
        assertEquals(2000f, aboveThreshold.offset, delta)
        assertEquals(2, aboveThreshold.index)

        // Same Compose px velocity is below the dp/s threshold at density 2.
        val belowDpThreshold = SettingsPagerMotion.pagerTarget(1020f, 1000f, 7, -300f, 2f)
        assertEquals(1000f, belowDpThreshold.offset, delta)
        assertEquals(1, belowDpThreshold.index)
        val aboveDpThreshold = SettingsPagerMotion.pagerTarget(1020f, 1000f, 7, -500f, 2f)
        assertEquals(2000f, aboveDpThreshold.offset, delta)
        assertEquals(2, aboveDpThreshold.index)

        val clampedStart = SettingsPagerMotion.pagerTarget(0f, 1000f, 7, 500f, 1f)
        assertEquals(0f, clampedStart.offset, delta)
        val clampedEnd = SettingsPagerMotion.pagerTarget(6000f, 1000f, 7, -500f, 1f)
        assertEquals(6000f, clampedEnd.offset, delta)
        assertEquals(6, clampedEnd.index)
        val farEnd = SettingsPagerMotion.pagerTarget(10000f, 1000f, 7, -500f, 1f)
        assertEquals(6000f, farEnd.offset, delta)
        assertEquals(6, farEnd.index)

        val invalidWidth = SettingsPagerMotion.pagerTarget(500f, 0f, 7, 0f, 1f)
        assertEquals(0f, invalidWidth.offset, delta)
        assertEquals(0, invalidWidth.index)
        val invalidCount = SettingsPagerMotion.pagerTarget(500f, 1000f, 0, 0f, 1f)
        assertEquals(0f, invalidCount.offset, delta)
        assertEquals(0, invalidCount.index)
    }

    @Test
    fun `pager settle duration uses energetic settle clamp and density`() {
        assertNull(SettingsPagerMotion.pagerSettleDurationMs(500f, 500f, 1000f, 0f, 1f))
        assertNull(SettingsPagerMotion.pagerSettleDurationMs(500f, 500.4f, 1000f, 0f, 1f))
        assertNull(SettingsPagerMotion.pagerSettleDurationMs(0f, 500f, 0f, 0f, 1f))

        // 20 px remaining: velocity floor 180 px/s -> 111 ms -> clamped to 150 ms.
        assertEquals(
            150,
            SettingsPagerMotion.pagerSettleDurationMs(
                offsetPx = 980f,
                targetPx = 1000f,
                pageWidthPx = 1000f,
                velocityPxPerSec = 0f,
                density = 1f,
            ),
        )
        // 50 px remaining: 50 / 180 * 1000 = 278 ms beats distance time 23 ms.
        assertEquals(
            278,
            SettingsPagerMotion.pagerSettleDurationMs(
                offsetPx = 950f,
                targetPx = 1000f,
                pageWidthPx = 1000f,
                velocityPxPerSec = 0f,
                density = 1f,
            ),
        )
        // Fast finger shortens the settle below the distance estimate.
        assertEquals(
            150,
            SettingsPagerMotion.pagerSettleDurationMs(
                offsetPx = 950f,
                targetPx = 1000f,
                pageWidthPx = 1000f,
                velocityPxPerSec = 500f,
                density = 1f,
            ),
        )
        // 100 px remaining at density 1 clamps to 450 ms.
        assertEquals(
            450,
            SettingsPagerMotion.pagerSettleDurationMs(
                offsetPx = 900f,
                targetPx = 1000f,
                pageWidthPx = 1000f,
                velocityPxPerSec = 0f,
                density = 1f,
            ),
        )
        // Same px distance at density 2 has a 360 px/s velocity floor -> 278 ms.
        assertEquals(
            278,
            SettingsPagerMotion.pagerSettleDurationMs(
                offsetPx = 900f,
                targetPx = 1000f,
                pageWidthPx = 1000f,
                velocityPxPerSec = 0f,
                density = 2f,
            ),
        )
    }

    @Test
    fun `strip settle duration uses max offset full span and density`() {
        assertNull(SettingsPagerMotion.stripSettleDurationMs(100f, 100f, 400f, 1f))
        assertNull(SettingsPagerMotion.stripSettleDurationMs(100f, 100.4f, 400f, 1f))

        // 100 px of 400 px span: velocity floor 180 px/s -> 556 ms -> clamped 450 ms.
        assertEquals(
            450,
            SettingsPagerMotion.stripSettleDurationMs(
                offsetPx = 0f,
                targetPx = 100f,
                maxOffsetPx = 400f,
                density = 1f,
            ),
        )
        // 5 px remaining -> 28 ms -> clamped to 150 ms.
        assertEquals(
            150,
            SettingsPagerMotion.stripSettleDurationMs(
                offsetPx = 95f,
                targetPx = 100f,
                maxOffsetPx = 400f,
                density = 1f,
            ),
        )
        // Density 2 doubles the velocity floor: 100 / 360 * 1000 = 278 ms.
        assertEquals(
            278,
            SettingsPagerMotion.stripSettleDurationMs(
                offsetPx = 0f,
                targetPx = 100f,
                maxOffsetPx = 400f,
                density = 2f,
            ),
        )
    }
}
