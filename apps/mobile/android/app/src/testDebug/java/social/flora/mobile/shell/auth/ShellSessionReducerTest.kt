package social.flora.mobile.shell.auth

import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class ShellSessionReducerTest {

    @Test
    fun `submit from signed out starts signing in`() {
        assertSame(
            ShellSessionState.SigningIn,
            reduceShellSession(ShellSessionState.SignedOut, ShellSessionEvent.Submit),
        )
    }

    @Test
    fun `submit from failed retries signing in`() {
        val failed = ShellSessionState.Failed(ShellAuthFailure.Unavailable)

        assertSame(
            ShellSessionState.SigningIn,
            reduceShellSession(failed, ShellSessionEvent.Submit),
        )
    }

    @Test
    fun `repeated submit stays signing in`() {
        val signingIn = reduceShellSession(ShellSessionState.SignedOut, ShellSessionEvent.Submit)

        assertSame(signingIn, reduceShellSession(signingIn, ShellSessionEvent.Submit))
    }

    @Test
    fun `submit from signed in is ignored`() {
        val signedIn = ShellSessionState.SignedIn("user@example.com")

        assertSame(signedIn, reduceShellSession(signedIn, ShellSessionEvent.Submit))
    }

    @Test
    fun `success from signing in signs the session in`() {
        val next = reduceShellSession(
            ShellSessionState.SigningIn,
            ShellSessionEvent.Succeeded("user@example.com"),
        )

        assertEquals(ShellSessionState.SignedIn("user@example.com"), next)
    }

    @Test
    fun `success outside signing in is ignored`() {
        val signedOut = ShellSessionState.SignedOut
        assertSame(
            signedOut,
            reduceShellSession(signedOut, ShellSessionEvent.Succeeded("user@example.com")),
        )

        val signedIn = ShellSessionState.SignedIn("other@example.com")
        assertSame(
            signedIn,
            reduceShellSession(signedIn, ShellSessionEvent.Succeeded("user@example.com")),
        )

        val failed = ShellSessionState.Failed(ShellAuthFailure.Rejected)
        assertSame(
            failed,
            reduceShellSession(failed, ShellSessionEvent.Succeeded("user@example.com")),
        )
    }

    @Test
    fun `failure from signing in records the reason`() {
        val next = reduceShellSession(
            ShellSessionState.SigningIn,
            ShellSessionEvent.FailedEvent(ShellAuthFailure.Unavailable),
        )

        assertEquals(ShellSessionState.Failed(ShellAuthFailure.Unavailable), next)
    }

    @Test
    fun `failure outside signing in is ignored`() {
        val signedOut = ShellSessionState.SignedOut

        assertSame(
            signedOut,
            reduceShellSession(signedOut, ShellSessionEvent.FailedEvent(ShellAuthFailure.Unavailable)),
        )
    }

    @Test
    fun `sign out clears every active state`() {
        val activeStates = listOf(
            ShellSessionState.SigningIn,
            ShellSessionState.SignedIn("user@example.com"),
            ShellSessionState.Failed(ShellAuthFailure.Unavailable),
        )

        activeStates.forEach { state ->
            assertSame(
                ShellSessionState.SignedOut,
                reduceShellSession(state, ShellSessionEvent.SignOut),
            )
        }
    }

    @Test
    fun `sign out from signed out returns the same instance`() {
        val signedOut = ShellSessionState.SignedOut

        assertSame(signedOut, reduceShellSession(signedOut, ShellSessionEvent.SignOut))
    }
}
