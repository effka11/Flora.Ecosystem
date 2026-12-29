package social.flora.mobile.app

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiClient
import social.flora.ffi.FloraApiClient
import social.flora.ffi.FloraSessionState

class FloraAuthMeSessionInvalidationTest {

    private fun withApi(block: suspend (FakeAuthMeFfiTransport, FloraApiClient) -> Unit) {
        val transport = FakeAuthMeFfiTransport()
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            runBlocking { block(transport, FloraApiClient(client, clock = { 0L })) }
        } finally {
            client.unsubscribe()
        }
    }

    @Test
    fun `fresh sign in invalidates the cached auth me response`() = withApi { transport, api ->
        assertTrue(api.getAuthMe().isSuccess)
        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(1, transport.calls.size)

        FloraSessionAuthMeCache.onSessionTransition(
            apiClient = api,
            previousSignedIn = false,
            state = FloraSessionState.Authenticated(),
        )

        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(2, transport.calls.size)
    }

    @Test
    fun `leaving authenticated invalidates the cached auth me response`() = withApi { transport, api ->
        assertTrue(api.getAuthMe().isSuccess)
        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(1, transport.calls.size)

        FloraSessionAuthMeCache.onSessionTransition(
            apiClient = api,
            previousSignedIn = true,
            state = FloraSessionState.SignedOut,
        )

        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(2, transport.calls.size)
    }

    @Test
    fun `session wipe invalidates the cached auth me response`() = withApi { transport, api ->
        assertTrue(api.getAuthMe().isSuccess)
        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(1, transport.calls.size)

        FloraSessionAuthMeCache.onSessionWipe(api)

        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(2, transport.calls.size)
    }

    @Test
    fun `unchanged signed in session keeps the cached auth me response`() = withApi { transport, api ->
        assertTrue(api.getAuthMe().isSuccess)

        FloraSessionAuthMeCache.onSessionTransition(
            apiClient = api,
            previousSignedIn = true,
            state = FloraSessionState.Authenticated(),
        )

        assertTrue(api.getAuthMe().isSuccess)
        assertEquals(1, transport.calls.size)
    }
}
