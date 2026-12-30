package social.flora.platform.system.scroll

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ScrollFlingPolicyTest {
    @Test
    fun `constants mirror the RN flora_scroll_fling module`() {
        assertEquals(1800, ScrollFlingPolicy.MONITOR_MAX_FRAMES)
        assertEquals(2, ScrollFlingPolicy.MONITOR_STILL_FRAMES)
        assertEquals(3, ScrollFlingPolicy.ENSURE_MAX_REFLINGS)
        assertEquals(8, ScrollFlingPolicy.RECOVER_TRY_FRAMES)
        assertEquals(600L, ScrollFlingPolicy.MONITOR_HEARTBEAT_FRESH_MS)
        assertEquals(60f, ScrollFlingPolicy.MIN_RESUME_VELOCITY_PX, 0f)
        assertEquals(100_000f, ScrollFlingPolicy.MAX_PLAUSIBLE_VELOCITY_PX, 0f)
    }

    @Test
    fun `edge guard engages only inside the left band with a plausible fling`() {
        assertTrue(
            ScrollFlingPolicy.edgeFlingShouldEngage(
                rawX = 10f, rawY = 500f,
                viewLeft = 0f, viewTop = 100f, viewHeight = 1000f,
                edgeWidthPx = 30f, finished = false, direction = 1f, velocityPx = 2500f,
            ),
        )
        assertFalse(
            ScrollFlingPolicy.edgeFlingShouldEngage(
                rawX = 40f, rawY = 500f,
                viewLeft = 0f, viewTop = 100f, viewHeight = 1000f,
                edgeWidthPx = 30f, finished = false, direction = 1f, velocityPx = 2500f,
            ),
        )
        assertFalse(
            ScrollFlingPolicy.edgeFlingShouldEngage(
                rawX = 10f, rawY = 50f,
                viewLeft = 0f, viewTop = 100f, viewHeight = 1000f,
                edgeWidthPx = 30f, finished = false, direction = 1f, velocityPx = 2500f,
            ),
        )
        assertFalse(
            ScrollFlingPolicy.edgeFlingShouldEngage(
                rawX = 10f, rawY = 500f,
                viewLeft = 0f, viewTop = 100f, viewHeight = 1000f,
                edgeWidthPx = 30f, finished = true, direction = 1f, velocityPx = 2500f,
            ),
        )
        assertFalse(
            ScrollFlingPolicy.edgeFlingShouldEngage(
                rawX = 10f, rawY = 500f,
                viewLeft = 0f, viewTop = 100f, viewHeight = 1000f,
                edgeWidthPx = 30f, finished = false, direction = 0f, velocityPx = 2500f,
            ),
        )
        assertFalse(
            ScrollFlingPolicy.edgeFlingShouldEngage(
                rawX = 10f, rawY = 500f,
                viewLeft = 0f, viewTop = 100f, viewHeight = 1000f,
                edgeWidthPx = 30f, finished = false, direction = 1f, velocityPx = 200_000f,
            ),
        )
    }

    @Test
    fun `content edge detection respects direction and one pixel tolerance`() {
        assertTrue(ScrollFlingPolicy.atContentEdge(0, 3000, 1000, -100f))
        assertTrue(ScrollFlingPolicy.atContentEdge(1, 3000, 1000, -100f))
        assertFalse(ScrollFlingPolicy.atContentEdge(2, 3000, 1000, -100f))
        assertTrue(ScrollFlingPolicy.atContentEdge(2000, 3000, 1000, 100f))
        assertTrue(ScrollFlingPolicy.atContentEdge(1999, 3000, 1000, 100f))
        assertFalse(ScrollFlingPolicy.atContentEdge(1998, 3000, 1000, 100f))
        assertFalse(ScrollFlingPolicy.atContentEdge(0, 3000, 1000, 100f))
        assertTrue(ScrollFlingPolicy.atContentEdge(0, 500, 1000, 100f))
    }

    @Test
    fun `coast resume velocity uses scroller magnitude and observed direction`() {
        assertEquals(
            900f,
            ScrollFlingPolicy.coastResumeVelocityPx(900f, 1, 0.0, 3f)!!,
            0f,
        )
        assertEquals(
            -900f,
            ScrollFlingPolicy.coastResumeVelocityPx(900f, 0, -300.0, 3f)!!,
            0f,
        )
        // Below the 60 px/s resume floor the coast is left to rest.
        assertNull(ScrollFlingPolicy.coastResumeVelocityPx(59f, 1, 0.0, 3f))
        assertNull(ScrollFlingPolicy.coastResumeVelocityPx(0f, 1, 0.0, 3f))
        // Implausible magnitude falls back to the JS estimate when it is above the floor.
        assertEquals(
            150f,
            ScrollFlingPolicy.coastResumeVelocityPx(500_000f, 1, 50.0, 3f)!!,
            0.01f,
        )
        assertNull(ScrollFlingPolicy.coastResumeVelocityPx(500_000f, 1, 10.0, 3f))
        assertNull(ScrollFlingPolicy.coastResumeVelocityPx(Float.NaN, 0, 0.0, 3f))
    }

    @Test
    fun `manual resume velocity mirrors resolveResumeVelocityPx`() {
        assertEquals(-600f, ScrollFlingPolicy.manualResumeVelocityPx(600f, -200.0, 3f), 0f)
        assertEquals(600f, ScrollFlingPolicy.manualResumeVelocityPx(600f, 0.0, 3f), 0f)
        assertEquals(-300f, ScrollFlingPolicy.manualResumeVelocityPx(0.5f, -100.0, 3f), 0f)
        assertEquals(300f, ScrollFlingPolicy.manualResumeVelocityPx(null, 100.0, 3f), 0f)
        assertEquals(0f, ScrollFlingPolicy.manualResumeVelocityPx(null, 0.0, 3f), 0f)
    }

    @Test
    fun `coast death detection matches monitor conditions`() {
        assertTrue(ScrollFlingPolicy.coastDied(true, wasRunning = true, firstFrame = false, fingerCaughtFling = false))
        assertTrue(ScrollFlingPolicy.coastDied(true, wasRunning = false, firstFrame = true, fingerCaughtFling = false))
        assertFalse(ScrollFlingPolicy.coastDied(true, wasRunning = false, firstFrame = true, fingerCaughtFling = true))
        assertFalse(ScrollFlingPolicy.coastDied(false, wasRunning = true, firstFrame = false, fingerCaughtFling = false))
        assertFalse(ScrollFlingPolicy.coastDied(null, wasRunning = true, firstFrame = false, fingerCaughtFling = false))
        assertEquals(0, ScrollFlingPolicy.nextStillFrames(3, moved = true))
        assertEquals(1, ScrollFlingPolicy.nextStillFrames(0, moved = false))
        assertFalse(ScrollFlingPolicy.shouldDeclareDeathWithoutScroller(1))
        assertTrue(ScrollFlingPolicy.shouldDeclareDeathWithoutScroller(2))
        assertTrue(ScrollFlingPolicy.isPlausibleVelocity(100_000f))
        assertFalse(ScrollFlingPolicy.isPlausibleVelocity(100_001f))
        assertFalse(ScrollFlingPolicy.isPlausibleVelocity(Float.NaN))
    }

    @Test
    fun `heartbeat freshness matches the 600 ms dedup window`() {
        assertTrue(ScrollFlingPolicy.isFreshHeartbeat(1000, 1599))
        assertFalse(ScrollFlingPolicy.isFreshHeartbeat(1000, 1600))
        assertTrue(ScrollFlingPolicy.isFreshHeartbeat(1000, 1000))
    }
}
