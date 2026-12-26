package social.flora.platform.system.theme

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ThemeCrossfadeLogicTest {
    @Test
    fun `timeline constants match the RN module`() {
        assertEquals(240, ThemeCrossfadeTimeline.CROSSFADE_MS)
        assertEquals(1500L, ThemeCrossfadeTimeline.WATCHDOG_MS)
        assertEquals(120L, ThemeCrossfadeTimeline.SETTLE_TIMEOUT_MS)
        assertEquals(1_000_000f, ThemeCrossfadeTimeline.OVERLAY_Z, 0f)
        assertEquals(0.36f, ThemeCrossfadeTimeline.REVEAL_BEZIER.x1, 0f)
        assertEquals(0f, ThemeCrossfadeTimeline.REVEAL_BEZIER.y1, 0f)
        assertEquals(0.64f, ThemeCrossfadeTimeline.REVEAL_BEZIER.x2, 0f)
        assertEquals(1f, ThemeCrossfadeTimeline.REVEAL_BEZIER.y2, 0f)
    }

    @Test
    fun `reveal curve passes key progress points`() {
        val half = ThemeCrossfadeTimeline.REVEAL_BEZIER.transform(0.5f)
        assertEquals(0.5f, half, 0.005f)
        // Android PathInterpolator(0.36, 0, 0.64, 1) values at 24/50/76% time.
        assertEquals(0.139f, ThemeCrossfadeTimeline.progressAt(58, 240), 0.01f)
        assertEquals(0.50f, ThemeCrossfadeTimeline.progressAt(120, 240), 0.01f)
        assertEquals(0.861f, ThemeCrossfadeTimeline.progressAt(182, 240), 0.01f)
        assertEquals(0f, ThemeCrossfadeTimeline.progressAt(0, 240), 0f)
        assertEquals(1f, ThemeCrossfadeTimeline.progressAt(240, 240), 0f)
        assertEquals(1f, ThemeCrossfadeTimeline.progressAt(100, 0), 0f)
    }

    @Test
    fun `overlay alpha fades from 1 to 0 over 240 ms`() {
        assertEquals(1f, ThemeCrossfadeTimeline.overlayAlphaAt(0, 240), 0f)
        assertEquals(0.861f, ThemeCrossfadeTimeline.overlayAlphaAt(58, 240), 0.01f)
        assertEquals(0.50f, ThemeCrossfadeTimeline.overlayAlphaAt(120, 240), 0.01f)
        assertEquals(0.139f, ThemeCrossfadeTimeline.overlayAlphaAt(182, 240), 0.01f)
        assertEquals(0f, ThemeCrossfadeTimeline.overlayAlphaAt(240, 240), 0f)
        assertEquals(0f, ThemeCrossfadeTimeline.overlayAlphaAt(100, 0), 0f)
        // Symmetry around the midpoint.
        assertEquals(
            ThemeCrossfadeTimeline.progressAt(60, 240),
            1f - ThemeCrossfadeTimeline.progressAt(180, 240),
            0.02f,
        )
    }

    @Test
    fun `freeze declines without surface or under reduce motion`() {
        val logic = ThemeCrossfadeLogic()
        assertEquals(
            FreezeDecision.Decline,
            logic.requestFreeze(nowMs = 0, canCapture = false, reduceMotion = false),
        )
        assertEquals(
            FreezeDecision.Decline,
            logic.requestFreeze(nowMs = 0, canCapture = true, reduceMotion = true),
        )
        assertEquals(CrossfadePhase.IDLE, logic.phase)
        assertFalse(logic.overlayPresent)
        assertEquals(0, logic.generation)
    }

    @Test
    fun `capture covering the screen arms the 1500 ms watchdog`() {
        val logic = ThemeCrossfadeLogic()
        val decision = logic.requestFreeze(nowMs = 100, canCapture = true, reduceMotion = false)
        val session = (decision as FreezeDecision.Capture).session
        assertTrue(logic.onCaptureResult(session, success = true, nowMs = 120))
        assertEquals(CrossfadePhase.COVERING, logic.phase)
        assertTrue(logic.overlayPresent)
        assertEquals(1f, logic.alphaAt(200), 0f)
        assertEquals(1500L, logic.watchdogRemainingMs(120L))
    }

    @Test
    fun `covering snapshot is reused and watchdog re-armed`() {
        val logic = ThemeCrossfadeLogic()
        val first = logic.requestFreeze(0, true, false) as FreezeDecision.Capture
        assertTrue(logic.onCaptureResult(first.session, true, 10))
        val reuse = logic.requestFreeze(1000, true, false)
        assertEquals(FreezeDecision.Reuse(first.session), reuse)
        assertEquals(first.session, logic.generation)
        assertEquals(1500L, logic.watchdogRemainingMs(1000L))
        // Reuse after watchdog window would still re-arm; generation unchanged.
        assertEquals(CrossfadePhase.COVERING, logic.phase)
    }

    @Test
    fun `stale capture results are ignored`() {
        val logic = ThemeCrossfadeLogic()
        val first = logic.requestFreeze(0, true, false) as FreezeDecision.Capture
        logic.cancel()
        assertFalse(logic.onCaptureResult(first.session, true, 10))
        assertFalse(logic.overlayPresent)
        assertEquals(CrossfadePhase.IDLE, logic.phase)

        val second = logic.requestFreeze(20, true, false) as FreezeDecision.Capture
        assertFalse(logic.onCaptureResult(second.session, false, 30))
        assertEquals(CrossfadePhase.IDLE, logic.phase)
        assertFalse(logic.overlayPresent)
    }

    @Test
    fun `reveal waits for the content frame then fades`() {
        val logic = ThemeCrossfadeLogic()
        val session = (logic.requestFreeze(0, true, false) as FreezeDecision.Capture).session
        assertTrue(logic.onCaptureResult(session, true, 10))
        val revealSession = logic.requestReveal(100, 240)
        assertEquals(session, revealSession)
        assertEquals(CrossfadePhase.FADING, logic.phase)
        assertEquals(1f, logic.alphaAt(110), 0f)
        assertEquals(120L, logic.settleRemainingMs(100L))
        // Frame arrives at 130 ms; fade starts there.
        assertFalse(logic.onContentFrame(130))
        assertEquals(1f, logic.alphaAt(130), 0f)
        assertEquals(0.5f, logic.alphaAt(250), 0.01f)
        assertEquals(0f, logic.alphaAt(370), 0f)
        assertTrue(logic.completeFade(session))
        assertEquals(CrossfadePhase.IDLE, logic.phase)
        assertFalse(logic.overlayPresent)
        assertNull(logic.requestReveal(400, 240))
    }

    @Test
    fun `reveal zero drops the snapshot after the frame`() {
        val logic = ThemeCrossfadeLogic()
        val session = (logic.requestFreeze(0, true, false) as FreezeDecision.Capture).session
        logic.onCaptureResult(session, true, 10)
        assertEquals(session, logic.requestReveal(100, 0))
        assertTrue(logic.onContentFrame(120))
        assertEquals(CrossfadePhase.IDLE, logic.phase)
        assertFalse(logic.overlayPresent)
        assertEquals(0f, logic.alphaAt(120), 0f)
    }

    @Test
    fun `settle timeout starts the fade without a draw`() {
        val logic = ThemeCrossfadeLogic()
        val session = (logic.requestFreeze(0, true, false) as FreezeDecision.Capture).session
        logic.onCaptureResult(session, true, 0)
        logic.requestReveal(10, 240)
        assertFalse(logic.tick(129))
        assertTrue(logic.tick(130))
        assertEquals(CrossfadePhase.FADING, logic.phase)
        assertEquals(0.5f, logic.alphaAt(130 + 120), 0.01f)
        // Fade completes by timeout tick.
        assertTrue(logic.tick(130 + 240))
        assertEquals(CrossfadePhase.IDLE, logic.phase)
    }

    @Test
    fun `watchdog fires at 1500 ms and drops the covering snapshot`() {
        val logic = ThemeCrossfadeLogic()
        val session = (logic.requestFreeze(0, true, false) as FreezeDecision.Capture).session
        assertTrue(logic.onCaptureResult(session, true, 0))
        assertFalse(logic.tick(1499))
        assertEquals(CrossfadePhase.COVERING, logic.phase)
        assertTrue(logic.tick(1500))
        assertEquals(CrossfadePhase.FADING, logic.phase)
        // Watchdog called reveal(0), which waits for the next frame / settle timeout.
        assertTrue(logic.onContentFrame(1500))
        assertEquals(CrossfadePhase.IDLE, logic.phase)
        assertFalse(logic.overlayPresent)
    }

    @Test
    fun `new freeze during fade captures a fresh snapshot and invalidates the old fade`() {
        val logic = ThemeCrossfadeLogic()
        val first = (logic.requestFreeze(0, true, false) as FreezeDecision.Capture).session
        logic.onCaptureResult(first, true, 0)
        logic.requestReveal(10, 240)
        logic.onContentFrame(20)
        assertEquals(0.5f, logic.alphaAt(140), 0.01f)

        val next = logic.requestFreeze(140, true, false) as FreezeDecision.Capture
        assertEquals(first + 1, next.session)
        assertFalse(logic.isCurrent(first))
        assertFalse(logic.completeFade(first))
        assertTrue(logic.overlayPresent)
        assertTrue(logic.onCaptureResult(next.session, true, 160))
        assertEquals(CrossfadePhase.COVERING, logic.phase)
        assertEquals(1f, logic.alphaAt(170), 0f)
    }

    @Test
    fun `cancel clears overlay and invalidates session`() {
        val logic = ThemeCrossfadeLogic()
        val session = (logic.requestFreeze(0, true, false) as FreezeDecision.Capture).session
        logic.onCaptureResult(session, true, 0)
        logic.cancel()
        assertEquals(CrossfadePhase.IDLE, logic.phase)
        assertFalse(logic.overlayPresent)
        assertEquals(0f, logic.alphaAt(0), 0f)
        assertFalse(logic.isCurrent(session))
        assertNull(logic.watchdogRemainingMs(0))
        assertNull(logic.requestReveal(0, 240))
    }

    @Test
    fun `coalescer drops selections while snapshot is taken and reports drop rule`() {
        val coalescer = ThemeCrossfadeCoalescer()
        assertTrue(coalescer.tryBegin())
        assertTrue(coalescer.isFreezing)
        assertFalse(coalescer.tryBegin())
        assertFalse(coalescer.finish(covering = true, changed = true))
        assertFalse(coalescer.isFreezing)
        assertTrue(coalescer.finish(covering = true, changed = false))
        assertFalse(coalescer.finish(covering = false, changed = false))
        assertTrue(coalescer.tryBegin())
        coalescer.reset()
        assertFalse(coalescer.isFreezing)
        assertTrue(coalescer.tryBegin())
    }
}
