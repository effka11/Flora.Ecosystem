package social.flora.mobile.feature.settings

import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiClient
import social.flora.ffi.FloraApiClient
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.mobile.app.FakeAuthMeFfiTransport
import social.flora.mobile.feature.profile.ProfileApi

class SettingsApiInvalidationTest {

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
    fun `updateProfile invalidates cached auth me before refetching`() = withApi { transport, api ->
        val settings = SettingsApi(api)
        assertNotNull(settings.getMe())
        assertNotNull(settings.getMe())
        assertEquals(
            listOf(BridgeHttpMethod.GET to "/api/auth/me"),
            transport.calls.map { it.method to it.pathAndQuery },
        )

        assertNotNull(settings.updateProfile("Alice", "alice", "hi", "2000-01-01"))

        assertEquals(
            listOf(
                BridgeHttpMethod.GET to "/api/auth/me",
                BridgeHttpMethod.PATCH to "/api/auth/profile",
                BridgeHttpMethod.GET to "/api/auth/me",
            ),
            transport.calls.map { it.method to it.pathAndQuery },
        )
    }

    @Test
    fun `deleteAvatar invalidates cached auth me so the next getMe goes to the network`() =
        withApi { transport, api ->
            val settings = SettingsApi(api)
            assertNotNull(settings.getMe())
            assertNotNull(settings.getMe())
            assertEquals(1, transport.calls.size)

            assertTrue(settings.deleteAvatar())
            assertNotNull(settings.getMe())

            assertEquals(
                listOf(
                    BridgeHttpMethod.GET to "/api/auth/me",
                    BridgeHttpMethod.DELETE to "/api/auth/profile/avatar",
                    BridgeHttpMethod.GET to "/api/auth/me",
                ),
                transport.calls.map { it.method to it.pathAndQuery },
            )
        }

    @Test
    fun `profile deleteAvatar invalidates cached auth me`() = withApi { transport, api ->
        val profile = ProfileApi(api)
        assertNotNull(profile.getMe())
        assertNotNull(profile.getMe())
        assertEquals(1, transport.calls.size)

        assertTrue(profile.deleteAvatar())
        assertNotNull(profile.getMe())

        assertEquals(3, transport.calls.size)
        assertEquals(
            BridgeHttpMethod.GET to "/api/auth/me",
            transport.calls.last().method to transport.calls.last().pathAndQuery,
        )
    }
}
