package social.flora.mobile.feature.auth

import social.flora.design.FloraMotion

/** Animation phases of the RN `auth_error_toast.tsx` progress value. */
internal enum class AuthToastPhase {
    HIDDEN,
    ENTERING,
    SHOWN,
    EXITING,
}

/**
 * Toast state mirrored from RN: [visibleMessage] stays set until the exit
 * animation finishes, [generation] identifies the active animation/timer so
 * stale completions are ignored.
 */
internal data class AuthToastState(
    val visibleMessage: String? = null,
    val phase: AuthToastPhase = AuthToastPhase.HIDDEN,
    val generation: Long = 0L,
    val notifyOnExit: Boolean = false,
) {
    val visible: Boolean get() = visibleMessage != null
}

internal sealed interface AuthToastEvent {
    data class MessageChanged(val message: String?) : AuthToastEvent
    data class EnterFinished(val generation: Long) : AuthToastEvent
    data class ExitFinished(val generation: Long) : AuthToastEvent
    data class TimerFired(val generation: Long) : AuthToastEvent
    data object Tapped : AuthToastEvent
}

internal sealed interface AuthToastEffect {
    data class StartEnter(val generation: Long) : AuthToastEffect
    data class StartExit(val generation: Long, val notifyParent: Boolean) : AuthToastEffect
    data class StartDismissTimer(val generation: Long, val delayMs: Int) : AuthToastEffect
    data object CancelDismissTimer : AuthToastEffect
    data object Hide : AuthToastEffect
    data object NotifyDismiss : AuthToastEffect
}

/**
 * Pure port of the RN `AuthErrorToast` effect/animation state machine:
 * a new message restarts enter and the auto-dismiss timer, a tap starts exit
 * with parent notification, a null parent message starts exit without it,
 * and exit cancels the timer.
 */
internal class AuthToastMachine {
    var state: AuthToastState = AuthToastState()
        private set

    fun reduce(event: AuthToastEvent): List<AuthToastEffect> = when (event) {
        is AuthToastEvent.MessageChanged -> onMessageChanged(event.message)
        is AuthToastEvent.EnterFinished -> onEnterFinished(event.generation)
        is AuthToastEvent.ExitFinished -> onExitFinished(event.generation)
        is AuthToastEvent.TimerFired -> onTimerFired(event.generation)
        AuthToastEvent.Tapped -> onTapped()
    }

    private fun onMessageChanged(message: String?): List<AuthToastEffect> {
        // RN checks `if (!message)`, so an empty string clears the toast too.
        if (message.isNullOrEmpty()) {
            if (!state.visible) {
                return listOf(AuthToastEffect.CancelDismissTimer)
            }
            return startExit(notifyParent = false)
        }
        val generation = state.generation + 1
        state = state.copy(
            visibleMessage = message,
            phase = AuthToastPhase.ENTERING,
            generation = generation,
            notifyOnExit = false,
        )
        return listOf(
            AuthToastEffect.CancelDismissTimer,
            AuthToastEffect.StartEnter(generation),
            AuthToastEffect.StartDismissTimer(generation, FloraMotion.AUTH_TOAST_DURATION_MS),
        )
    }

    private fun onEnterFinished(generation: Long): List<AuthToastEffect> {
        if (generation != state.generation || state.phase != AuthToastPhase.ENTERING) {
            return emptyList()
        }
        state = state.copy(phase = AuthToastPhase.SHOWN)
        return emptyList()
    }

    private fun onTimerFired(generation: Long): List<AuthToastEffect> {
        val active = state.phase == AuthToastPhase.ENTERING || state.phase == AuthToastPhase.SHOWN
        if (generation != state.generation || !state.visible || !active) {
            return emptyList()
        }
        return startExit(notifyParent = true)
    }

    private fun onTapped(): List<AuthToastEffect> {
        if (!state.visible) {
            return emptyList()
        }
        return startExit(notifyParent = true)
    }

    private fun onExitFinished(generation: Long): List<AuthToastEffect> {
        if (generation != state.generation || state.phase != AuthToastPhase.EXITING) {
            return emptyList()
        }
        val notifyParent = state.notifyOnExit
        state = state.copy(
            visibleMessage = null,
            phase = AuthToastPhase.HIDDEN,
            generation = state.generation + 1,
            notifyOnExit = false,
        )
        return buildList {
            add(AuthToastEffect.Hide)
            if (notifyParent) {
                add(AuthToastEffect.NotifyDismiss)
            }
        }
    }

    private fun startExit(notifyParent: Boolean): List<AuthToastEffect> {
        val generation = state.generation + 1
        state = state.copy(
            phase = AuthToastPhase.EXITING,
            generation = generation,
            notifyOnExit = notifyParent,
        )
        return listOf(
            AuthToastEffect.CancelDismissTimer,
            AuthToastEffect.StartExit(generation, notifyParent),
        )
    }
}
