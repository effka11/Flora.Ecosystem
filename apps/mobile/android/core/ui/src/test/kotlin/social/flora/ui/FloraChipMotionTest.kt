package social.flora.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.design.FloraMotion

class FloraChipMotionTest {

    @Test
    fun `label active overlay fades linearly across one tab distance`() {
        assertEquals(1f, floraChipLabelActiveAlpha(progress = 0f, index = 0), 0f)
        assertEquals(0.75f, floraChipLabelActiveAlpha(progress = 0.25f, index = 0), 0f)
        assertEquals(0f, floraChipLabelActiveAlpha(progress = 1f, index = 0), 0f)
        assertEquals(0.5f, floraChipLabelActiveAlpha(progress = 0.5f, index = 1), 0f)
        assertEquals(1f, floraChipLabelActiveAlpha(progress = 1f, index = 1), 0f)
        assertEquals(0f, floraChipLabelActiveAlpha(progress = 0.5f, index = 2), 0f)
        assertEquals(0f, floraChipLabelActiveAlpha(progress = 1.5f, index = 0), 0f)
    }

    @Test
    fun `indicator rect interpolates left and width between tab layouts`() {
        val bounds = listOf(
            FloraChipTabBounds(left = 0f, width = 100f),
            FloraChipTabBounds(left = 150f, width = 80f),
            FloraChipTabBounds(left = 260f, width = 120f),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 0f, width = 100f),
            floraChipIndicatorRect(0f, bounds),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 150f, width = 80f),
            floraChipIndicatorRect(1f, bounds),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 75f, width = 90f),
            floraChipIndicatorRect(0.5f, bounds),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 205f, width = 100f),
            floraChipIndicatorRect(1.5f, bounds),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 260f, width = 120f),
            floraChipIndicatorRect(2f, bounds),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 0f, width = 100f),
            floraChipIndicatorRect(-1f, bounds),
        )
        assertEquals(
            FloraChipIndicatorRect(left = 260f, width = 120f),
            floraChipIndicatorRect(5f, bounds),
        )
    }

    @Test
    fun `indicator waits for every measured layout and handles a single tab`() {
        assertNull(floraChipIndicatorRect(0f, emptyList()))
        assertNull(
            floraChipIndicatorRect(
                progress = 0f,
                bounds = listOf(FloraChipTabBounds(0f, 100f), null),
            ),
        )
        val single = listOf<FloraChipTabBounds?>(FloraChipTabBounds(12f, 44f))
        assertEquals(
            FloraChipIndicatorRect(left = 12f, width = 44f),
            floraChipIndicatorRect(progress = 7f, bounds = single),
        )
    }

    @Test
    fun `indicator transform keeps the visual left edge and measured width`() {
        val half = floraChipIndicatorTransform(left = 10f, width = 60f, baseWidth = 120f)
        assertEquals(-20f, half.translationX, 0f)
        assertEquals(0.5f, half.scaleX, 0f)

        val full = floraChipIndicatorTransform(left = 10f, width = 120f, baseWidth = 120f)
        assertEquals(10f, full.translationX, 0f)
        assertEquals(1f, full.scaleX, 0f)

        val zeroBase = floraChipIndicatorTransform(left = 10f, width = 60f, baseWidth = 0f)
        assertEquals(10f, zeroBase.translationX, 0f)
        assertEquals(0f, zeroBase.scaleX, 0f)
    }

    @Test
    fun `tab transition duration matches the RN settle call`() {
        assertEquals(FloraMotion.OPEN_MS, floraChipTabTransitionMs(distance = 1f))
        assertEquals(FloraMotion.OPEN_MS, floraChipTabTransitionMs(distance = 2f))
        assertEquals(225, floraChipTabTransitionMs(distance = 0.5f))
        assertNull(floraChipTabTransitionMs(distance = 0f))
        assertNull(floraChipTabTransitionMs(distance = 0.4f))
        assertNotNull(floraChipTabTransitionMs(distance = 0.5f))
    }
}
