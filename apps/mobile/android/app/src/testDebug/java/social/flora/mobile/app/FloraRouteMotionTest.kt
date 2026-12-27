package social.flora.mobile.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraMotion
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

class FloraRouteMotionTest {

    @Test
    fun `tab reveal timing matches the RN token set`() {
        assertEquals(20, FloraTabRevealSpec.delayMs)
        assertEquals(450, FloraTabRevealSpec.durationMs)
        assertEquals(520, FloraTabRevealSpec.clearMs)
        assertEquals(FloraMotion.TAB_TRANSITION_DELAY_MS, FloraTabRevealSpec.delayMs)
        assertEquals(FloraMotion.TAB_TRANSITION_DURATION_MS, FloraTabRevealSpec.durationMs)
        assertEquals(FloraMotion.ROUTE_TRANSITION_CLEAR_MS, FloraTabRevealSpec.clearMs)
    }

    @Test
    fun `route cover commits at full opacity and resets on the safety deadline`() {
        val events = mutableListOf<Boolean>()
        val state = FloraTabRouteCoverState(FloraRouteBusyController { events += it })

        assertTrue(state.cover(skip = false, nowMs = 1000L))
        assertTrue(state.coverActive)
        assertEquals(1f, state.opacity, 0f)
        assertTrue(state.busy.isBusy)
        assertEquals(FloraRouteCoverSafety.RESET_COVER, state.safety)
        assertEquals(1520L, state.safetyDeadlineMs)
        assertEquals(FloraCoverTick.NONE, state.tick(1519L))
        assertTrue(state.coverActive)

        assertEquals(FloraCoverTick.COVER_RESET, state.tick(1520L))
        assertFalse(state.coverActive)
        assertEquals(0f, state.opacity, 0f)
        assertFalse(state.busy.isBusy)
        assertNull(state.safetyDeadlineMs)
        assertEquals(listOf(true, false), events)
    }

    @Test
    fun `route reveal keeps busy until the fade completes`() {
        val state = FloraTabRouteCoverState()
        assertTrue(state.cover(skip = false, nowMs = 0L))

        val token = state.reveal(skip = false, nowMs = 100L)
        assertNotNull(token)
        assertFalse(state.coverActive)
        assertTrue(state.busy.isBusy)
        assertEquals(FloraRouteCoverSafety.FINISH_REVEAL, state.safety)
        assertEquals(620L, state.safetyDeadlineMs)

        state.completeReveal(token!!)
        assertFalse(state.busy.isBusy)
        assertEquals(0f, state.opacity, 0f)
        assertEquals(FloraRouteCoverSafety.NONE, state.safety)
        assertNull(state.safetyDeadlineMs)
    }

    @Test
    fun `route reveal safety releases a stalled fade`() {
        val state = FloraTabRouteCoverState()
        state.cover(skip = false, nowMs = 0L)
        val token = state.reveal(skip = false, nowMs = 10L)
        assertNotNull(token)
        assertEquals(FloraCoverTick.NONE, state.tick(529L))
        assertTrue(state.busy.isBusy)

        assertEquals(FloraCoverTick.REVEAL_FINISHED, state.tick(530L))
        assertFalse(state.busy.isBusy)
        assertEquals(0f, state.opacity, 0f)

        state.completeReveal(token!!)
        assertFalse(state.busy.isBusy)
    }

    @Test
    fun `interrupted switch re-covers and ignores the stale fade finish`() {
        val state = FloraTabRouteCoverState()
        state.cover(skip = false, nowMs = 0L)
        val first = state.reveal(skip = false, nowMs = 10L)!!
        assertTrue(state.cover(skip = false, nowMs = 100L))
        assertTrue(state.coverActive)
        assertEquals(1f, state.opacity, 0f)
        assertTrue(state.busy.isBusy)
        assertEquals(FloraRouteCoverSafety.RESET_COVER, state.safety)

        state.completeReveal(first)
        assertTrue(state.busy.isBusy)
        assertEquals(1f, state.opacity, 0f)

        val second = state.reveal(skip = false, nowMs = 200L)!!
        state.completeReveal(second)
        assertFalse(state.busy.isBusy)
        assertEquals(0f, state.opacity, 0f)
    }

    @Test
    fun `skip motion covers nothing and reveal resets`() {
        val state = FloraTabRouteCoverState()
        assertFalse(state.cover(skip = true, nowMs = 0L))
        assertFalse(state.coverActive)
        assertEquals(0f, state.opacity, 0f)
        assertFalse(state.busy.isBusy)

        state.cover(skip = false, nowMs = 0L)
        assertNull(state.reveal(skip = true, nowMs = 10L))
        assertFalse(state.coverActive)
        assertFalse(state.busy.isBusy)
        assertEquals(0f, state.opacity, 0f)
    }

    @Test
    fun `reveal without an active cover is a no-op`() {
        val state = FloraTabRouteCoverState()
        assertNull(state.reveal(skip = false, nowMs = 0L))
        assertFalse(state.busy.isBusy)
    }

    @Test
    fun `busy controller ignores stale finishes and reset clears the hold`() {
        val events = mutableListOf<Boolean>()
        val busy = FloraRouteBusyController { events += it }

        busy.cover()
        val first = busy.reveal()
        busy.cover()
        busy.finishReveal(first)
        assertTrue(busy.isBusy)

        val second = busy.reveal()
        busy.reset()
        assertFalse(busy.isBusy)
        busy.finishReveal(second)
        assertFalse(busy.isBusy)

        busy.cover()
        busy.dispose()
        assertFalse(busy.isBusy)
        busy.cover()
        assertFalse(busy.isBusy)
        assertEquals(listOf(true, true, false, true, false), events)
    }

    @Test
    fun `tab route cover only when the shell stack key changes`() {
        assertTrue(floraTabRouteSwitchRequiresCover(FloraSurface.FEED, FloraSurface.MESSAGES))
        assertTrue(floraTabRouteSwitchRequiresCover(FloraSurface.MESSAGES, FloraSurface.PROFILE))
        assertTrue(floraTabRouteSwitchRequiresCover(FloraSurface.FEED, FloraSurface.SETTINGS))
        assertTrue(floraTabRouteSwitchRequiresCover(FloraSurface.PEOPLE, FloraSurface.COMMUNITIES))

        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.FEED, FloraSurface.FEED_COMPOSE))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.MESSAGES, FloraSurface.MESSAGES_THREAD))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.SETTINGS, FloraSurface.SETTINGS_ACCOUNT))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.COMMUNITIES, FloraSurface.COMMUNITY))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.FEED, FloraSurface.FEED))

        assertFalse(floraTabRouteSwitchRequiresCover(null, FloraSurface.FEED))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.LOGIN, FloraSurface.FEED))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.FEED, FloraSurface.LOGIN))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.FEED, FloraSurface.UPGRADE_REQUIRED))
        assertFalse(floraTabRouteSwitchRequiresCover(FloraSurface.UPGRADE_REQUIRED, FloraSurface.FEED))
    }

    @Test
    fun `push moves pair list and detail screens with their parent`() {
        val messages = FloraRoute(FloraSurface.MESSAGES)
        val thread = FloraRoute(
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        val feed = FloraRoute(FloraSurface.FEED)
        val compose = FloraRoute(FloraSurface.FEED_COMPOSE)

        assertEquals(
            FloraPushMove(FloraPushTransitionKind.CHAT, FloraPushDirection.ENTER),
            floraPushMoveFor(messages, thread),
        )
        assertEquals(
            FloraPushMove(FloraPushTransitionKind.CHAT, FloraPushDirection.EXIT),
            floraPushMoveFor(thread, messages),
        )
        assertEquals(
            FloraPushMove(FloraPushTransitionKind.COMPOSE, FloraPushDirection.ENTER),
            floraPushMoveFor(feed, compose),
        )
        assertEquals(
            FloraPushMove(FloraPushTransitionKind.COMPOSE, FloraPushDirection.EXIT),
            floraPushMoveFor(compose, feed),
        )
    }

    @Test
    fun `push skips deep links and transitions without a matching parent`() {
        val thread = FloraRoute(FloraSurface.MESSAGES_THREAD)
        val compose = FloraRoute(FloraSurface.FEED_COMPOSE)

        assertNull(floraPushMoveFor(null, thread))
        assertNull(floraPushMoveFor(null, compose))
        assertNull(floraPushMoveFor(FloraRoute(FloraSurface.PROFILE), thread))
        assertNull(floraPushMoveFor(thread, FloraRoute(FloraSurface.PROFILE)))
        assertNull(floraPushMoveFor(FloraRoute(FloraSurface.FEED), thread))
        assertNull(floraPushMoveFor(FloraRoute(FloraSurface.MESSAGES), compose))
        assertNull(floraPushMoveFor(FloraRoute(FloraSurface.MESSAGES), FloraRoute(FloraSurface.NOTIFICATIONS)))
        assertNull(floraPushMoveFor(FloraRoute(FloraSurface.FEED), thread))
        assertNull(floraPushMoveFor(FloraRoute(FloraSurface.FEED), FloraRoute(FloraSurface.FEED)))
    }

    @Test
    fun `push slide, parallax and dim formulas match the RN reference`() {
        assertEquals(1000f, floraPushIncomingTranslateX(0f, 1000f), 0f)
        assertEquals(500f, floraPushIncomingTranslateX(0.5f, 1000f), 0f)
        assertEquals(0f, floraPushIncomingTranslateX(1f, 1000f), 0f)

        assertEquals(0f, floraPushOutgoingParallaxPx(0f, 1000f), 0f)
        assertEquals(-150f, floraPushOutgoingParallaxPx(0.5f, 1000f), 0.001f)
        assertEquals(-300f, floraPushOutgoingParallaxPx(1f, 1000f), 0.001f)

        assertEquals(0f, floraPushDimAlpha(0f), 0f)
        assertEquals(0.16f, floraPushDimAlpha(0.5f), 0.0001f)
        assertEquals(0.32f, floraPushDimAlpha(1f), 0.0001f)
    }

    @Test
    fun `push timing uses open duration for enter and exit`() {
        assertEquals(FloraMotion.OPEN_MS, FloraPushSpec.durationMs)
        assertEquals(450, FloraPushSpec.durationMs)
        assertEquals(FloraMotion.CHAT_CLAIM_TIMEOUT_MS, FloraPushSpec.claimTimeoutMs)
        assertEquals(1200, FloraPushSpec.claimTimeoutMs)
    }

    @Test
    fun `push cover arms, claims, finishes and mirrors exit`() {
        val activeEvents = mutableListOf<Boolean>()
        val state = FloraPushCoverState { activeEvents += it }

        assertTrue(state.armEnter(FloraPushTransitionKind.CHAT, nowMs = 1000L, skip = false))
        assertEquals(FloraPushCoverPhase.ARMED, state.phase)
        assertEquals(2200L, state.armDeadlineMs)
        assertEquals(0f, state.progress, 0f)
        assertTrue(state.isEnterArmed(skip = false))
        assertFalse(state.isEnterArmed(skip = true))

        assertTrue(state.claimEnter(nowMs = 1050L, skip = false))
        assertEquals(FloraPushCoverPhase.ENTERING, state.phase)
        assertEquals(0f, state.progress, 0f)
        assertNull(state.armDeadlineMs)
        assertEquals(listOf(true), activeEvents)

        state.onEnterFinished(completed = true)
        assertEquals(FloraPushCoverPhase.IDLE, state.phase)
        assertEquals(1f, state.progress, 0f)
        assertEquals(listOf(true, false), activeEvents)

        assertTrue(state.startExit(skip = false))
        assertEquals(FloraPushCoverPhase.EXITING, state.phase)
        state.onExitFinished()
        assertEquals(FloraPushCoverPhase.IDLE, state.phase)
        assertEquals(0f, state.progress, 0f)
        assertEquals(listOf(true, false, true, false), activeEvents)
    }

    @Test
    fun `push claim timeout resets a stalled pending enter`() {
        val activeEvents = mutableListOf<Boolean>()
        val state = FloraPushCoverState { activeEvents += it }

        assertTrue(state.armEnter(FloraPushTransitionKind.COMPOSE, nowMs = 5000L, skip = false))
        assertFalse(state.onClaimTimeout(6199L))
        assertTrue(state.isEnterArmed(skip = false))

        assertTrue(state.onClaimTimeout(6200L))
        assertEquals(FloraPushCoverPhase.IDLE, state.phase)
        assertFalse(state.isEnterArmed(skip = false))
        assertEquals(1f, state.progress, 0f)
        assertNull(state.armDeadlineMs)
        assertEquals(listOf(true, false), activeEvents)
        assertFalse(state.claimEnter(nowMs = 6300L, skip = false))
        assertEquals(1f, state.progress, 0f)
    }

    @Test
    fun `push claim after the deadline or under reduce motion skips the slide`() {
        val late = FloraPushCoverState()
        assertTrue(late.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = false))
        assertFalse(late.claimEnter(nowMs = 1201L, skip = false))
        assertEquals(FloraPushCoverPhase.IDLE, late.phase)
        assertEquals(1f, late.progress, 0f)

        val atDeadline = FloraPushCoverState()
        assertTrue(atDeadline.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = false))
        assertTrue(atDeadline.claimEnter(nowMs = 1200L, skip = false))
        assertEquals(FloraPushCoverPhase.ENTERING, atDeadline.phase)

        val reduced = FloraPushCoverState()
        assertFalse(reduced.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = true))
        assertFalse(reduced.isEnterArmed(skip = false))

        val armThenReduce = FloraPushCoverState()
        armThenReduce.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = false)
        assertFalse(armThenReduce.claimEnter(nowMs = 10L, skip = true))
        assertEquals(1f, armThenReduce.progress, 0f)
    }

    @Test
    fun `push exit skips when settled uncovered and honours reduce motion and force`() {
        val uncovered = FloraPushCoverState()
        assertFalse(uncovered.startExit(skip = false))

        val covered = FloraPushCoverState()
        covered.settle(covered = true)
        assertEquals(1f, covered.progress, 0f)
        assertFalse(covered.startExit(skip = true))
        assertTrue(covered.startExit(skip = false))
        assertEquals(FloraPushCoverPhase.EXITING, covered.phase)

        val forced = FloraPushCoverState()
        assertTrue(forced.startExit(skip = false, force = true))
        assertTrue(covered.startExit(skip = false))
    }

    @Test
    fun `push cover reset and dispose clear active state`() {
        val activeEvents = mutableListOf<Boolean>()
        val state = FloraPushCoverState { activeEvents += it }
        state.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = false)
        state.reset()
        assertEquals(FloraPushCoverPhase.IDLE, state.phase)
        assertFalse(state.isEnterArmed(skip = false))
        assertEquals(0f, state.progress, 0f)
        assertEquals(listOf(true, false), activeEvents)

        state.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = false)
        state.dispose()
        assertTrue(state.disposed)
        assertFalse(state.armEnter(FloraPushTransitionKind.CHAT, nowMs = 0L, skip = false))
        assertEquals(listOf(true, false, true, false), activeEvents)
    }
}
