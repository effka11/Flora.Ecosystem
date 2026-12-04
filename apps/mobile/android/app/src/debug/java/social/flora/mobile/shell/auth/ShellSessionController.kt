package social.flora.mobile.shell.auth

/**
 * Wires [ShellAuthGateway] to [reduceShellSession]. Pure Kotlin so the JVM tests
 * can drive it without Android; the UI calls [signIn] from a single Compose scope,
 * which keeps [state] consistent.
 */
class ShellSessionController(
    private val gateway: ShellAuthGateway,
    private val publish: (ShellSessionState) -> Unit = {},
) {
    var state: ShellSessionState = ShellSessionState.SignedOut
        private set

    fun dispatch(event: ShellSessionEvent) {
        val next = reduceShellSession(state, event)
        if (next !== state) {
            state = next
            publish(next)
        }
    }

    /**
     * Runs one attempt: `Submit`, the gateway call, then the matching result
     * event. Calls made while a session is active or already signing in return
     * without touching the gateway.
     */
    suspend fun signIn(email: String, password: String) {
        when (state) {
            ShellSessionState.SignedOut, is ShellSessionState.Failed -> Unit
            is ShellSessionState.SigningIn, is ShellSessionState.SignedIn -> return
        }
        dispatch(ShellSessionEvent.Submit)
        val result = gateway.signIn(email, password)
        dispatch(
            when (result) {
                is ShellAuthResult.Success -> ShellSessionEvent.Succeeded(result.email)
                ShellAuthResult.Rejected -> ShellSessionEvent.FailedEvent(ShellAuthFailure.Rejected)
                ShellAuthResult.Unavailable -> ShellSessionEvent.FailedEvent(ShellAuthFailure.Unavailable)
            },
        )
    }

    fun signOut() {
        dispatch(ShellSessionEvent.SignOut)
    }
}
