package social.flora.platform

import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PushTokenRegistrarTest {
    private class FakeStorage : PushKeyValueStorage {
        val strings = LinkedHashMap<String, String>()
        val booleans = LinkedHashMap<String, Boolean>()

        override fun getString(key: String): String? = strings[key]

        override fun putString(key: String, value: String) {
            strings[key] = value
        }

        override fun remove(key: String) {
            strings.remove(key)
            booleans.remove(key)
        }

        override fun getBoolean(key: String, default: Boolean): Boolean = booleans[key] ?: default

        override fun putBoolean(key: String, value: Boolean) {
            booleans[key] = value
        }

        override fun clear() {
            strings.clear()
            booleans.clear()
        }
    }

    private class FakeApi(
        var registerResult: Boolean = true,
        var unregisterResult: Boolean = true,
        var delayMs: Long = 0L,
    ) : PushTokenApi {
        val registered = mutableListOf<Pair<String, SecurePushCapability?>>()
        val unregistered = mutableListOf<String>()
        var registerThrows = false
        var unregisterThrows = false

        override suspend fun register(token: String, capability: SecurePushCapability?): Boolean {
            if (delayMs > 0) delay(delayMs)
            if (registerThrows) throw IllegalStateException("network")
            registered += token to capability
            return registerResult
        }

        override suspend fun unregister(token: String): Boolean {
            if (delayMs > 0) delay(delayMs)
            if (unregisterThrows) throw IllegalStateException("network")
            unregistered += token
            return unregisterResult
        }
    }

    private class Fixture(
        token: String? = "fcm_token_1",
        capability: SecurePushCapability? = SecurePushCapability("inst-1", "key-1", "pub-1"),
        notificationsAllowed: Boolean = true,
    ) {
        val storage = FakeStorage()
        val tokenStore = PushTokenStore(storage)
        val syncState = PushTokenSyncStateStore(FakeStorage())
        val api = FakeApi()
        var capabilityCalls = 0
        var capabilityThrows = false
        val registrar = PushTokenRegistrar(
            api = api,
            tokenStore = tokenStore,
            syncState = syncState,
            capabilityProvider = {
                capabilityCalls += 1
                if (capabilityThrows) throw IllegalStateException("no crypto")
                capability
            },
            notificationsAllowed = { notificationsAllowed },
        )

        init {
            if (token != null) tokenStore.set(token)
        }
    }

    private val capability = SecurePushCapability("inst-1", "key-1", "pub-1")

    @Test
    fun `register posts token with capability and marks synced`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register(" Owner-1 "))
        assertEquals(1, fixture.api.registered.size)
        val (token, sentCapability) = fixture.api.registered.single()
        assertEquals("fcm_token_1", token)
        assertEquals(capability, sentCapability)
        assertEquals(1, fixture.capabilityCalls)
        val fingerprint = PushTokenSyncStateStore.fingerprint(
            PushTokenSyncStateStore.SYNC_SCHEMA,
            "fcm_token_1",
            " Owner-1 ",
            capability,
        )
        assertTrue(fixture.syncState.isSynced("fcm_token_1", fingerprint))
    }

    @Test
    fun `second register skips api when fingerprint already synced`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register("owner-1"))
        assertTrue(fixture.registrar.register("owner-1"))
        assertEquals(1, fixture.api.registered.size)
        assertEquals(2, fixture.capabilityCalls)
    }

    @Test
    fun `register skips when notifications are not allowed`() = runBlocking {
        val fixture = Fixture(notificationsAllowed = false)
        assertFalse(fixture.registrar.register("owner-1"))
        assertTrue(fixture.api.registered.isEmpty())
        assertEquals(0, fixture.capabilityCalls)
    }

    @Test
    fun `register skips when no stored token`() = runBlocking {
        val fixture = Fixture(token = null)
        assertFalse(fixture.registrar.register("owner-1"))
        assertTrue(fixture.api.registered.isEmpty())
    }

    @Test
    fun `register without owner sends null capability and skips capability provider`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register(null))
        assertEquals(0, fixture.capabilityCalls)
        assertEquals("fcm_token_1" to null, fixture.api.registered.single())
        assertTrue(fixture.registrar.register("   "))
        assertEquals(2, fixture.api.registered.size)
        assertEquals("fcm_token_1" to null, fixture.api.registered.last())
        assertEquals(0, fixture.capabilityCalls)
    }

    @Test
    fun `capability provider failure falls back to registering without capability`() = runBlocking {
        val fixture = Fixture()
        fixture.capabilityThrows = true
        assertTrue(fixture.registrar.register("owner-1"))
        assertEquals("fcm_token_1" to null, fixture.api.registered.single())
    }

    @Test
    fun `api failure or exception leaves state unsynced and allows retry`() = runBlocking {
        val fixture = Fixture()
        fixture.api.registerResult = false
        assertFalse(fixture.registrar.register("owner-1"))
        assertEquals(1, fixture.api.registered.size)
        assertFalse(
            fixture.syncState.isSynced(
                "fcm_token_1",
                PushTokenSyncStateStore.fingerprint(
                    PushTokenSyncStateStore.SYNC_SCHEMA,
                    "fcm_token_1",
                    "owner-1",
                    capability,
                ),
            ),
        )

        fixture.api.registerThrows = true
        assertFalse(fixture.registrar.register("owner-1"))

        fixture.api.registerThrows = false
        fixture.api.registerResult = true
        assertTrue(fixture.registrar.register("owner-1"))
        assertEquals(2, fixture.api.registered.size)
    }

    @Test
    fun `fingerprint changes when token owner or capability changes`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register("owner-1"))
        assertTrue(fixture.registrar.register("owner-2"))
        assertEquals(2, fixture.api.registered.size)

        fixture.tokenStore.set("fcm_token_2")
        assertTrue(fixture.registrar.register("owner-2"))
        assertEquals(3, fixture.api.registered.size)

        val rotatedCapability = SecurePushCapability("inst-1", "key-2", "pub-2")
        val rotated = PushTokenRegistrar(
            api = fixture.api,
            tokenStore = fixture.tokenStore,
            syncState = fixture.syncState,
            capabilityProvider = { rotatedCapability },
        )
        assertTrue(rotated.register("owner-2"))
        assertEquals(4, fixture.api.registered.size)
        assertEquals(rotatedCapability, fixture.api.registered.last().second)
    }

    @Test
    fun `concurrent register calls are single-flight`() = runBlocking {
        val fixture = Fixture()
        fixture.api.delayMs = 30L
        val results = (1..4).map { async { fixture.registrar.register("owner-1") } }.awaitAll()
        assertTrue(results.all { it })
        assertEquals(1, fixture.api.registered.size)
    }

    @Test
    fun `unregister uses stored token calls api and clears sync state`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register("owner-1"))
        assertTrue(fixture.registrar.unregister())
        assertEquals(listOf("fcm_token_1"), fixture.api.unregistered)
        assertTrue(fixture.syncState.syncedToken() == null)
        assertFalse(
            fixture.syncState.isSynced(
                "fcm_token_1",
                PushTokenSyncStateStore.fingerprint(
                    PushTokenSyncStateStore.SYNC_SCHEMA,
                    "fcm_token_1",
                    "owner-1",
                    capability,
                ),
            ),
        )
    }

    @Test
    fun `unregister falls back to synced token when token store is empty`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register("owner-1"))
        fixture.tokenStore.clear()
        assertTrue(fixture.registrar.unregister())
        assertEquals(listOf("fcm_token_1"), fixture.api.unregistered)
        assertNull(fixture.syncState.syncedToken())
    }

    @Test
    fun `unregister with no token clears state without api call`() = runBlocking {
        val fixture = Fixture(token = null)
        assertTrue(fixture.registrar.unregister())
        assertTrue(fixture.api.unregistered.isEmpty())
        assertNull(fixture.syncState.syncedToken())
    }

    @Test
    fun `unregister failure keeps local sync state for retry`() = runBlocking {
        val fixture = Fixture()
        assertTrue(fixture.registrar.register("owner-1"))
        fixture.api.unregisterThrows = true
        assertFalse(fixture.registrar.unregister())
        assertEquals("fcm_token_1", fixture.syncState.syncedToken())

        fixture.api.unregisterThrows = false
        fixture.api.unregisterResult = false
        assertFalse(fixture.registrar.unregister())
        assertEquals("fcm_token_1", fixture.syncState.syncedToken())

        fixture.api.unregisterResult = true
        assertTrue(fixture.registrar.unregister())
        assertNull(fixture.syncState.syncedToken())
    }

    @Test
    fun `register payload includes token platform provider and capability fields`() {
        val body = PushTokenPayloads.registerBody(
            token = "fcm_token_1",
            capability = capability,
        )
        assertEquals("fcm_token_1", body["token"].toString().trim('"'))
        assertEquals("android", body["platform"].toString().trim('"'))
        assertEquals("fcm", body["provider"].toString().trim('"'))
        assertEquals("inst-1", body["installationUuid"].toString().trim('"'))
        assertEquals("1", body["securePreviewVersion"].toString())
        assertEquals("key-1", body["previewKeyId"].toString().trim('"'))
        assertEquals("pub-1", body["previewPublicKeyBase64Url"].toString().trim('"'))
        assertEquals(7, body.size)
    }

    @Test
    fun `register payload omits capability fields when null and supports ios provider`() {
        val body = PushTokenPayloads.registerBody(
            token = "apns_token",
            platform = PushTokenPayloads.PLATFORM_IOS,
            provider = PushTokenPayloads.PROVIDER_APNS,
            capability = null,
        )
        assertEquals(3, body.size)
        assertFalse(body.containsKey("installationUuid"))
        assertFalse(body.containsKey("securePreviewVersion"))
        assertEquals("ios", body["platform"].toString().trim('"'))
        assertEquals("apns", body["provider"].toString().trim('"'))
    }

    @Test
    fun `unregister payload carries only the token`() {
        val body = PushTokenPayloads.unregisterBody("fcm_token_1")
        assertEquals(1, body.size)
        assertEquals("fcm_token_1", body["token"].toString().trim('"'))
        assertEquals("/api/auth/push-token", PushTokenPayloads.PATH)
    }
}
