package social.flora.mobile.shell.auth

import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class ShellSessionControllerTest {

    private class FakeGateway(private val result: ShellAuthResult) : ShellAuthGateway {
        var calls = 0
            private set

        override suspend fun signIn(email: String, password: String): ShellAuthResult {
            calls += 1
            return result
        }
    }

    @Test
    fun `initial state is signed out`() {
        val controller = ShellSessionController(FakeGateway(ShellAuthResult.Unavailable))

        assertSame(ShellSessionState.SignedOut, controller.state)
    }

    @Test
    fun `unavailable gateway ends in failed unavailable`() {
        val controller = ShellSessionController(FakeGateway(ShellAuthResult.Unavailable))

        runImmediately { controller.signIn("user@example.com", "secret") }

        assertEquals(
            ShellSessionState.Failed(ShellAuthFailure.Unavailable),
            controller.state,
        )
    }

    @Test
    fun `rejected gateway ends in failed rejected`() {
        val controller = ShellSessionController(FakeGateway(ShellAuthResult.Rejected))

        runImmediately { controller.signIn("user@example.com", "secret") }

        assertEquals(ShellSessionState.Failed(ShellAuthFailure.Rejected), controller.state)
    }

    @Test
    fun `successful gateway ends signed in`() {
        val gateway = FakeGateway(ShellAuthResult.Success("user@example.com"))
        val controller = ShellSessionController(gateway)

        runImmediately { controller.signIn("user@example.com", "secret") }

        assertEquals(ShellSessionState.SignedIn("user@example.com"), controller.state)
        assertEquals(1, gateway.calls)
    }

    @Test
    fun `publish receives each transition in order`() {
        val published = mutableListOf<ShellSessionState>()
        val controller = ShellSessionController(
            gateway = FakeGateway(ShellAuthResult.Unavailable),
            publish = { published += it },
        )

        runImmediately { controller.signIn("user@example.com", "secret") }

        assertEquals(
            listOf(
                ShellSessionState.SigningIn,
                ShellSessionState.Failed(ShellAuthFailure.Unavailable),
            ),
            published,
        )
    }

    @Test
    fun `sign in is ignored while a session is active`() {
        val gateway = FakeGateway(ShellAuthResult.Success("user@example.com"))
        val controller = ShellSessionController(gateway)

        runImmediately { controller.signIn("user@example.com", "secret") }
        runImmediately { controller.signIn("user@example.com", "secret") }

        assertEquals(1, gateway.calls)
        assertEquals(ShellSessionState.SignedIn("user@example.com"), controller.state)
    }

    @Test
    fun `sign out returns to signed out`() {
        val controller = ShellSessionController(FakeGateway(ShellAuthResult.Success("user@example.com")))
        runImmediately { controller.signIn("user@example.com", "secret") }

        controller.signOut()

        assertSame(ShellSessionState.SignedOut, controller.state)
    }

    @Test
    fun `debug gateway always reports unavailable`() {
        val result = runImmediately {
            DebugShellAuthGateway.signIn("user@example.com", "secret")
        }

        assertSame(ShellAuthResult.Unavailable, result)
    }
}

/**
 * Runs [block] on the calling thread. The gateways above never suspend, so the
 * coroutine finishes before this returns; a real suspension is a test bug and
 * fails loudly instead of hanging.
 */
private fun <T> runImmediately(block: suspend () -> T): T {
    var outcome: Result<T>? = null
    val completion = object : Continuation<T> {
        override val context = EmptyCoroutineContext

        override fun resumeWith(result: Result<T>) {
            outcome = result
        }
    }
    block.startCoroutine(completion)
    return checkNotNull(outcome) {
        "The coroutine suspended; runImmediately only supports non-suspending blocks."
    }.getOrThrow()
}
