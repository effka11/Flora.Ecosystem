package social.flora.mobile.shell.auth

/** Session state of the debug shell. */
sealed interface ShellSessionState {
    data object SignedOut : ShellSessionState

    data object SigningIn : ShellSessionState

    data class SignedIn(val email: String) : ShellSessionState

    data class Failed(val reason: ShellAuthFailure) : ShellSessionState
}

/** Inputs that move [ShellSessionState] forward. */
sealed interface ShellSessionEvent {
    data object Submit : ShellSessionEvent

    data class Succeeded(val email: String) : ShellSessionEvent

    data class FailedEvent(val reason: ShellAuthFailure) : ShellSessionEvent

    data object SignOut : ShellSessionEvent
}

/**
 * Pure session reducer. Transitions that do not apply to [state] leave it
 * untouched, so callers can compare instances and skip needless work.
 */
fun reduceShellSession(
    state: ShellSessionState,
    event: ShellSessionEvent,
): ShellSessionState = when (event) {
    ShellSessionEvent.Submit -> when (state) {
        ShellSessionState.SignedOut, is ShellSessionState.Failed -> ShellSessionState.SigningIn
        is ShellSessionState.SigningIn, is ShellSessionState.SignedIn -> state
    }

    is ShellSessionEvent.Succeeded -> when (state) {
        is ShellSessionState.SigningIn -> ShellSessionState.SignedIn(event.email)
        ShellSessionState.SignedOut,
        is ShellSessionState.SignedIn,
        is ShellSessionState.Failed,
        -> state
    }

    is ShellSessionEvent.FailedEvent -> when (state) {
        is ShellSessionState.SigningIn -> ShellSessionState.Failed(event.reason)
        ShellSessionState.SignedOut,
        is ShellSessionState.SignedIn,
        is ShellSessionState.Failed,
        -> state
    }

    ShellSessionEvent.SignOut -> when (state) {
        ShellSessionState.SignedOut -> state
        is ShellSessionState.SigningIn,
        is ShellSessionState.SignedIn,
        is ShellSessionState.Failed,
        -> ShellSessionState.SignedOut
    }
}
