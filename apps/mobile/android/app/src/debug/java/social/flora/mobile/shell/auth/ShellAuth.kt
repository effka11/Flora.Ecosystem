package social.flora.mobile.shell.auth

/** Why a sign-in attempt did not produce a session. */
enum class ShellAuthFailure {
    Rejected,
    Unavailable,
}

/** Outcome of a single [ShellAuthGateway.signIn] call. */
sealed interface ShellAuthResult {
    data class Success(val email: String) : ShellAuthResult

    data object Rejected : ShellAuthResult

    data object Unavailable : ShellAuthResult
}

/** Transport seam for the debug shell; the production one arrives with the DPoP gate. */
fun interface ShellAuthGateway {
    suspend fun signIn(email: String, password: String): ShellAuthResult
}

/**
 * Honest debug gateway: the shell has no transport, token store, or DPoP-bound
 * session yet, so every attempt reports [ShellAuthResult.Unavailable]. It never
 * performs a network call and never produces a token.
 */
object DebugShellAuthGateway : ShellAuthGateway {
    override suspend fun signIn(email: String, password: String): ShellAuthResult =
        ShellAuthResult.Unavailable
}
