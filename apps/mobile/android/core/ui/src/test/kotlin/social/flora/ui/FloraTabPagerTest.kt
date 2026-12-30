package social.flora.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraTabPagerTest {

    private val delta = 1e-3f

    @Test
    fun `pager pan decisions use horizontal activation and vertical failure`() {
        val active = FloraTabPagerMotion.dpToPx(FloraTabPagerMotion.PAGER_AXIS_DP, 2.5f)
        val fail = FloraTabPagerMotion.dpToPx(FloraTabPagerMotion.PAGER_FAIL_Y_DP, 2.5f)
        assertEquals(25f, active, delta)
        assertEquals(50f, fail, delta)

        assertEquals(
            FloraTabPagerMotion.PanDecision.PENDING,
            FloraTabPagerMotion.panDecision(24.9f, 49.9f, active, fail),
        )
        assertEquals(
            FloraTabPagerMotion.PanDecision.ACTIVE,
            FloraTabPagerMotion.panDecision(-25f, 0f, active, fail),
        )
        assertEquals(
            FloraTabPagerMotion.PanDecision.FAILED,
            FloraTabPagerMotion.panDecision(0f, -50f, active, fail),
        )
        // Vertical failure wins when both thresholds are crossed at once.
        assertEquals(
            FloraTabPagerMotion.PanDecision.FAILED,
            FloraTabPagerMotion.panDecision(30f, 50f, active, fail),
        )
    }

    @Test
    fun `drag offset follows the finger and clamps to page range`() {
        assertEquals(100f, FloraTabPagerMotion.dragOffset(0f, -100f, 1000f), delta)
        assertEquals(150f, FloraTabPagerMotion.dragOffset(200f, 50f, 1000f), delta)
        assertEquals(0f, FloraTabPagerMotion.dragOffset(100f, 500f, 1000f), delta)
        assertEquals(1000f, FloraTabPagerMotion.dragOffset(900f, -500f, 1000f), delta)
        assertEquals(0f, FloraTabPagerMotion.dragOffset(0f, 0f, -10f), delta)
    }

    @Test
    fun `pager progress and max offset convert px to pages`() {
        assertEquals(0.5f, FloraTabPagerMotion.progress(500f, 1000f), delta)
        assertEquals(2.25f, FloraTabPagerMotion.progress(2250f, 1000f), delta)
        assertEquals(0f, FloraTabPagerMotion.progress(100f, 0f), delta)
        assertEquals(2000f, FloraTabPagerMotion.maxOffset(1000f, 3), delta)
        assertEquals(0f, FloraTabPagerMotion.maxOffset(1000f, 1), delta)
        assertEquals(0f, FloraTabPagerMotion.maxOffset(0f, 4), delta)
    }

    @Test
    fun `snap target rounds or flicks at 220 dp per second`() {
        val nearest = FloraTabPagerMotion.target(2000f, 1000f, 3, 0f, 1f)
        assertEquals(2000f, nearest.offset, delta)
        assertEquals(2, nearest.index)

        val nextFlick = FloraTabPagerMotion.target(1050f, 1000f, 3, -300f, 1f)
        assertEquals(2000f, nextFlick.offset, delta)
        assertEquals(2, nextFlick.index)

        val previousFlick = FloraTabPagerMotion.target(2950f, 1000f, 4, 300f, 1f)
        assertEquals(2000f, previousFlick.offset, delta)
        assertEquals(2, previousFlick.index)

        val atThreshold = FloraTabPagerMotion.target(1020f, 1000f, 3, -220f, 1f)
        assertEquals(1000f, atThreshold.offset, delta)
        assertEquals(1, atThreshold.index)

        val aboveThreshold = FloraTabPagerMotion.target(1020f, 1000f, 3, -221f, 1f)
        assertEquals(2000f, aboveThreshold.offset, delta)
        assertEquals(2, aboveThreshold.index)

        assertEquals(0f, FloraTabPagerMotion.target(500f, 0f, 3, 0f, 1f).offset, delta)
        assertEquals(0, FloraTabPagerMotion.target(500f, 1000f, 0, 0f, 1f).index)
    }

    @Test
    fun `settle duration uses energetic clamp and density`() {
        assertNull(FloraTabPagerMotion.settleDurationMs(500f, 500f, 1000f, 0f, 1f))
        assertNull(FloraTabPagerMotion.settleDurationMs(500f, 500.4f, 1000f, 0f, 1f))
        assertNull(FloraTabPagerMotion.settleDurationMs(0f, 500f, 0f, 0f, 1f))
        assertEquals(
            150,
            FloraTabPagerMotion.settleDurationMs(980f, 1000f, 1000f, 0f, 1f),
        )
        assertEquals(
            278,
            FloraTabPagerMotion.settleDurationMs(950f, 1000f, 1000f, 0f, 1f),
        )
        assertEquals(
            450,
            FloraTabPagerMotion.settleDurationMs(900f, 1000f, 1000f, 0f, 1f),
        )
        assertEquals(
            278,
            FloraTabPagerMotion.settleDurationMs(900f, 1000f, 1000f, 0f, 2f),
        )
    }

    @Test
    fun `strip follow interpolates typical offsets by pager offset`() {
        val typicals = listOf(0f, 120f, 300f)
        assertEquals(0f, FloraTabPagerMotion.followStripOffset(-500f, 1000f, typicals), delta)
        assertEquals(60f, FloraTabPagerMotion.followStripOffset(500f, 1000f, typicals), delta)
        assertEquals(120f, FloraTabPagerMotion.followStripOffset(1000f, 1000f, typicals), delta)
        assertEquals(210f, FloraTabPagerMotion.followStripOffset(1500f, 1000f, typicals), delta)
        assertEquals(300f, FloraTabPagerMotion.followStripOffset(2500f, 1000f, typicals), delta)
        assertEquals(50f, FloraTabPagerMotion.followStripOffset(900f, 1000f, listOf(50f)), delta)
        assertEquals(0f, FloraTabPagerMotion.followStripOffset(500f, 0f, typicals), delta)
        assertEquals(0f, FloraTabPagerMotion.followStripOffset(500f, 1000f, emptyList()), delta)
    }

    @Test
    fun `typical strip offsets keep visible chips in place and require all layouts`() {
        assertEquals(
            0f,
            FloraTabPagerMotion.typicalStripOffset(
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
            FloraTabPagerMotion.typicalStripOffset(
                layoutX = 300f,
                layoutWidth = 100f,
                viewportWidth = 400f,
                maxOffset = 300f,
                padX = 15f,
            ),
            delta,
        )
        assertEquals(0f, FloraTabPagerMotion.typicalStripOffset(100f, 100f, 400f, 0f, 15f), delta)
        assertEquals(0f, FloraTabPagerMotion.typicalStripOffset(100f, 100f, 0f, 300f, 15f), delta)

        val bounds = listOf(
            FloraChipTabBounds(left = 0f, width = 100f),
            FloraChipTabBounds(left = 300f, width = 100f),
        )
        assertEquals(
            listOf(0f, 30f),
            FloraTabPagerMotion.typicalStripOffsets(
                bounds = bounds,
                viewportWidth = 400f,
                maxOffset = 400f,
                padX = 15f,
            ),
        )
        assertNull(
            FloraTabPagerMotion.typicalStripOffsets(
                bounds = listOf(FloraChipTabBounds(0f, 100f), null),
                viewportWidth = 400f,
                maxOffset = 400f,
                padX = 15f,
            ),
        )
        assertNull(
            FloraTabPagerMotion.typicalStripOffsets(emptyList(), 400f, 400f, 0f),
        )
    }

    @Test
    fun `max strip offset and decay threshold follow RN constants`() {
        assertEquals(400f, FloraTabPagerMotion.maxStripOffset(800f, 400f), delta)
        assertEquals(0f, FloraTabPagerMotion.maxStripOffset(300f, 400f), delta)
        assertEquals(0f, FloraTabPagerMotion.maxStripOffset(0f, 0f), delta)

        assertFalse(FloraTabPagerMotion.shouldDecayStrip(0f, 1f))
        assertFalse(FloraTabPagerMotion.shouldDecayStrip(319.9f, 1f))
        assertTrue(FloraTabPagerMotion.shouldDecayStrip(320f, 1f))
        assertTrue(FloraTabPagerMotion.shouldDecayStrip(-500f, 1f))
        assertFalse(FloraTabPagerMotion.shouldDecayStrip(639.9f, 2f))
        assertTrue(FloraTabPagerMotion.shouldDecayStrip(640f, 2f))
    }
}
