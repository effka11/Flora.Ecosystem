package social.flora.mobile.feature.auth

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraMotion

class AuthMotionTest {

    private fun show(machine: AuthToastMachine, message: String): Long {
        machine.reduce(AuthToastEvent.MessageChanged(message))
        return machine.state.generation
    }

    @Test
    fun `toast message starts enter and schedules auto dismiss`() {
        val machine = AuthToastMachine()
        assertFalse(machine.state.visible)
        assertEquals(AuthToastPhase.HIDDEN, machine.state.phase)

        val effects = machine.reduce(AuthToastEvent.MessageChanged("Invalid code"))
        val generation = machine.state.generation
        assertEquals("Invalid code", machine.state.visibleMessage)
        assertEquals(AuthToastPhase.ENTERING, machine.state.phase)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartEnter(generation),
                AuthToastEffect.StartDismissTimer(generation, FloraMotion.AUTH_TOAST_DURATION_MS),
            ),
            effects,
        )
        assertEquals(4500, FloraMotion.AUTH_TOAST_DURATION_MS)
    }

    @Test
    fun `enter completion marks toast shown and rejects stale generations`() {
        val machine = AuthToastMachine()
        val generation = show(machine, "Err")

        assertEquals(emptyList<AuthToastEffect>(), machine.reduce(AuthToastEvent.EnterFinished(generation)))
        assertEquals(AuthToastPhase.SHOWN, machine.state.phase)
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.EnterFinished(generation + 5)),
        )
        assertEquals(AuthToastPhase.SHOWN, machine.state.phase)
    }

    @Test
    fun `auto dismiss animates out and notifies parent after exit`() {
        val machine = AuthToastMachine()
        val enterGeneration = show(machine, "Network error")

        val dismissEffects = machine.reduce(AuthToastEvent.TimerFired(enterGeneration))
        val exitGeneration = machine.state.generation
        assertTrue(exitGeneration > enterGeneration)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartExit(exitGeneration, notifyParent = true),
            ),
            dismissEffects,
        )
        assertEquals(AuthToastPhase.EXITING, machine.state.phase)
        assertEquals("Network error", machine.state.visibleMessage)

        val finishEffects = machine.reduce(AuthToastEvent.ExitFinished(exitGeneration))
        assertEquals(
            listOf(AuthToastEffect.Hide, AuthToastEffect.NotifyDismiss),
            finishEffects,
        )
        assertFalse(machine.state.visible)
        assertNull(machine.state.visibleMessage)
        assertEquals(AuthToastPhase.HIDDEN, machine.state.phase)
    }

    @Test
    fun `tap dismisses visible toast and is ignored while hidden`() {
        val machine = AuthToastMachine()
        assertEquals(emptyList<AuthToastEffect>(), machine.reduce(AuthToastEvent.Tapped))

        val enterGeneration = show(machine, "Bad code")
        val tapEffects = machine.reduce(AuthToastEvent.Tapped)
        val exitGeneration = machine.state.generation
        assertTrue(exitGeneration > enterGeneration)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartExit(exitGeneration, notifyParent = true),
            ),
            tapEffects,
        )
        assertEquals(
            listOf(AuthToastEffect.Hide, AuthToastEffect.NotifyDismiss),
            machine.reduce(AuthToastEvent.ExitFinished(exitGeneration)),
        )
        assertEquals(emptyList<AuthToastEffect>(), machine.reduce(AuthToastEvent.Tapped))
    }

    @Test
    fun `parent null animates out without notifying parent`() {
        val machine = AuthToastMachine()
        val enterGeneration = show(machine, "Bad code")
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.EnterFinished(enterGeneration)),
        )

        val nullEffects = machine.reduce(AuthToastEvent.MessageChanged(null))
        val exitGeneration = machine.state.generation
        assertTrue(exitGeneration > enterGeneration)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartExit(exitGeneration, notifyParent = false),
            ),
            nullEffects,
        )
        assertEquals("Bad code", machine.state.visibleMessage)
        assertEquals(AuthToastPhase.EXITING, machine.state.phase)

        assertEquals(
            listOf(AuthToastEffect.Hide),
            machine.reduce(AuthToastEvent.ExitFinished(exitGeneration)),
        )
        assertFalse(machine.state.visible)
    }

    @Test
    fun `empty message clears toast like null in RN`() {
        val machine = AuthToastMachine()
        val enterGeneration = show(machine, "Bad code")

        val clearEffects = machine.reduce(AuthToastEvent.MessageChanged(""))
        val exitGeneration = machine.state.generation
        assertTrue(exitGeneration > enterGeneration)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartExit(exitGeneration, notifyParent = false),
            ),
            clearEffects,
        )
        assertEquals(
            listOf(AuthToastEffect.Hide),
            machine.reduce(AuthToastEvent.ExitFinished(exitGeneration)),
        )
    }

    @Test
    fun `null message while hidden does not start exit`() {
        val machine = AuthToastMachine()
        val effects = machine.reduce(AuthToastEvent.MessageChanged(null))
        assertEquals(listOf(AuthToastEffect.CancelDismissTimer), effects)
        assertEquals(AuthToastPhase.HIDDEN, machine.state.phase)
        assertFalse(machine.state.visible)
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.ExitFinished(machine.state.generation)),
        )
    }

    @Test
    fun `new message replaces toast resets timer and ignores stale completions`() {
        val machine = AuthToastMachine()
        val firstGeneration = show(machine, "First")
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.EnterFinished(firstGeneration)),
        )

        val secondEffects = machine.reduce(AuthToastEvent.MessageChanged("Second"))
        val secondGeneration = machine.state.generation
        assertTrue(secondGeneration > firstGeneration)
        assertEquals("Second", machine.state.visibleMessage)
        assertEquals(AuthToastPhase.ENTERING, machine.state.phase)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartEnter(secondGeneration),
                AuthToastEffect.StartDismissTimer(secondGeneration, FloraMotion.AUTH_TOAST_DURATION_MS),
            ),
            secondEffects,
        )

        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.EnterFinished(firstGeneration)),
        )
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.TimerFired(firstGeneration)),
        )
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.ExitFinished(firstGeneration)),
        )
        assertEquals("Second", machine.state.visibleMessage)
        assertEquals(AuthToastPhase.ENTERING, machine.state.phase)
    }

    @Test
    fun `new message interrupts exit without notifying parent`() {
        val machine = AuthToastMachine()
        show(machine, "First")
        val tapEffects = machine.reduce(AuthToastEvent.Tapped)
        val exitGeneration = machine.state.generation
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartExit(exitGeneration, notifyParent = true),
            ),
            tapEffects,
        )

        val replaceEffects = machine.reduce(AuthToastEvent.MessageChanged("Second"))
        val replaceGeneration = machine.state.generation
        assertTrue(replaceGeneration > exitGeneration)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartEnter(replaceGeneration),
                AuthToastEffect.StartDismissTimer(replaceGeneration, FloraMotion.AUTH_TOAST_DURATION_MS),
            ),
            replaceEffects,
        )

        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.ExitFinished(exitGeneration)),
        )
        assertEquals("Second", machine.state.visibleMessage)
        assertEquals(AuthToastPhase.ENTERING, machine.state.phase)

        machine.reduce(AuthToastEvent.TimerFired(replaceGeneration))
        val autoExitGeneration = machine.state.generation
        assertEquals(
            listOf(AuthToastEffect.Hide, AuthToastEffect.NotifyDismiss),
            machine.reduce(AuthToastEvent.ExitFinished(autoExitGeneration)),
        )
        assertFalse(machine.state.visible)
    }

    @Test
    fun `repeated taps restart exit and notify parent once`() {
        val machine = AuthToastMachine()
        show(machine, "First")
        machine.reduce(AuthToastEvent.Tapped)
        val firstExitGeneration = machine.state.generation

        val secondTapEffects = machine.reduce(AuthToastEvent.Tapped)
        val secondExitGeneration = machine.state.generation
        assertTrue(secondExitGeneration > firstExitGeneration)
        assertEquals(
            listOf(
                AuthToastEffect.CancelDismissTimer,
                AuthToastEffect.StartExit(secondExitGeneration, notifyParent = true),
            ),
            secondTapEffects,
        )
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.ExitFinished(firstExitGeneration)),
        )
        assertEquals(
            listOf(AuthToastEffect.Hide, AuthToastEffect.NotifyDismiss),
            machine.reduce(AuthToastEvent.ExitFinished(secondExitGeneration)),
        )
        assertFalse(machine.state.visible)
    }

    @Test
    fun `timer firing after exit starts is ignored`() {
        val machine = AuthToastMachine()
        val enterGeneration = show(machine, "First")
        machine.reduce(AuthToastEvent.Tapped)
        val exitGeneration = machine.state.generation

        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.TimerFired(enterGeneration)),
        )
        assertEquals(AuthToastPhase.EXITING, machine.state.phase)
        assertEquals(
            emptyList<AuthToastEffect>(),
            machine.reduce(AuthToastEvent.TimerFired(exitGeneration)),
        )
        assertEquals(exitGeneration, machine.state.generation)
    }
}
