package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PushTokenStoreTest {
    private val nativeToken = "fcm_native_token_123"
    private val fallbackToken = "expo_fallback_token_456"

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

    @Test
    fun `token source prefers a usable native token over fallback`() {
        assertEquals(
            nativeToken,
            PushTokenSource.resolve(nativeToken, fallbackToken),
        )
        assertEquals(nativeToken, PushTokenSource.resolve(nativeToken, null))
        assertEquals(
            fallbackToken,
            PushTokenSource.resolve(null, fallbackToken),
        )
        for (native in listOf(null, "", "   ", 42, mapOf<String, String>())) {
            assertEquals(fallbackToken, PushTokenSource.resolve(native, fallbackToken))
        }
        assertEquals(
            fallbackToken,
            PushTokenSource.resolve(
                "a".repeat(PushTokenSource.MAX_TOKEN_LENGTH + 1),
                fallbackToken,
            ),
        )
        assertEquals(
            fallbackToken,
            PushTokenSource.resolve("token\u0000", fallbackToken),
        )
        assertNull(PushTokenSource.resolve(null, null))
        assertNull(PushTokenSource.resolve("", "  "))
        assertNull(PushTokenSource.resolve(7, mapOf<String, String>()))
        assertEquals(nativeToken, PushTokenSource.resolve("  $nativeToken  ", null))
        assertEquals(fallbackToken, PushTokenSource.resolve(null, "\n$fallbackToken\t"))
    }

    @Test
    fun `resolveDevice calls fallback only when native is unusable`() {
        var fallbackCalls = 0
        val native = PushTokenSource.resolveDevice(
            readNative = { "  $nativeToken  " },
            readFallback = {
                fallbackCalls += 1
                fallbackToken
            },
        )
        assertEquals(nativeToken, native)
        assertEquals(0, fallbackCalls)

        for (unusable in listOf(
            null,
            "",
            "   ",
            "a".repeat(PushTokenSource.MAX_TOKEN_LENGTH + 1),
        )) {
            var calls = 0
            val result = PushTokenSource.resolveDevice(
                readNative = { unusable },
                readFallback = {
                    calls += 1
                    fallbackToken
                },
            )
            assertEquals(fallbackToken, result)
            assertEquals(1, calls)
        }

        assertNull(
            PushTokenSource.resolveDevice(
                readNative = { "" },
                readFallback = { "\u0000" },
            ),
        )
    }

    @Test
    fun `isUsable and normalize reject blank oversized and control characters`() {
        assertTrue(PushTokenSource.isUsable(nativeToken))
        assertTrue(PushTokenSource.isUsable("  $nativeToken  "))
        assertTrue(
            PushTokenSource.isUsable("a".repeat(PushTokenSource.MAX_TOKEN_LENGTH)),
        )
        assertFalse(PushTokenSource.isUsable(""))
        assertFalse(PushTokenSource.isUsable("   "))
        assertFalse(
            PushTokenSource.isUsable("a".repeat(PushTokenSource.MAX_TOKEN_LENGTH + 1)),
        )
        assertFalse(PushTokenSource.isUsable("token\u0007"))
        assertFalse(PushTokenSource.isUsable("token\u007F"))
        assertFalse(PushTokenSource.isUsable(null))
        assertFalse(PushTokenSource.isUsable(123))
        assertEquals(nativeToken, PushTokenSource.normalize(" $nativeToken "))
        assertNull(PushTokenSource.normalize(""))
        assertNull(PushTokenSource.normalize("  "))
        assertNull(PushTokenSource.normalize("token\u0001"))
        assertNull(PushTokenSource.normalize(false))
    }

    @Test
    fun `native push capability policy matches RN packages`() {
        assertFalse(
            PushCapabilities.isNativePushEnabled(androidPackage = "social.flora.mobile.dev"),
        )
        assertTrue(
            PushCapabilities.isNativePushEnabled(androidPackage = "social.flora.mobile"),
        )
        assertFalse(
            PushCapabilities.isNativePushEnabled(iosBundle = "social.flora.mobile.dev"),
        )
        assertTrue(
            PushCapabilities.isNativePushEnabled(iosBundle = "social.flora.mobile"),
        )
        assertFalse(PushCapabilities.isNativePushEnabled())
        assertTrue(PushCapabilities.isNativePushEnabled(extraPushEnabled = true))
    }

    @Test
    fun `token store keeps trimmed token rotates on new token and rejects invalid`() {
        val storage = FakeStorage()
        val store = PushTokenStore(storage)
        assertNull(store.get())

        assertTrue(store.set("  $nativeToken  "))
        assertEquals(nativeToken, store.get())

        assertTrue(store.set(fallbackToken))
        assertEquals(fallbackToken, store.get())

        assertFalse(store.set(""))
        assertFalse(store.set("   "))
        assertFalse(store.set("a".repeat(PushTokenSource.MAX_TOKEN_LENGTH + 1)))
        assertFalse(store.set("token\u0000"))
        assertEquals(fallbackToken, store.get())

        store.clear()
        assertNull(store.get())
    }

    @Test
    fun `dedupe store keeps last 128 ids and evicts oldest`() {
        val storage = FakeStorage()
        val dedupe = PushDedupeStore(storage)
        assertFalse(dedupe.isDuplicate("id-0"))
        dedupe.remember("id-0")
        assertTrue(dedupe.isDuplicate("id-0"))
        dedupe.remember("id-0")
        assertEquals(1, storage.getString(PushDedupeStore.KEY_IDS)?.split('\n')?.size)

        for (index in 1..PushDedupeStore.MAX_ENTRIES) {
            dedupe.remember("id-$index")
        }
        assertFalse(dedupe.isDuplicate("id-0"))
        assertTrue(dedupe.isDuplicate("id-1"))
        assertTrue(dedupe.isDuplicate("id-${PushDedupeStore.MAX_ENTRIES}"))
        val stored = storage.getString(PushDedupeStore.KEY_IDS)?.split('\n')
        assertEquals(PushDedupeStore.MAX_ENTRIES, stored?.size)
        assertEquals("id-1", stored?.first())
        assertEquals("id-${PushDedupeStore.MAX_ENTRIES}", stored?.last())
        dedupe.clear()
        assertFalse(dedupe.isDuplicate("id-1"))
    }

    @Test
    fun `token sync state tracks token fingerprint and rotation`() {
        val storage = FakeStorage()
        val sync = PushTokenSyncStateStore(storage)
        val capability = SecurePushCapability("inst-1", "key-1", "pub-1")
        val fingerprint = PushTokenSyncStateStore.fingerprint(
            schema = PushTokenSyncStateStore.SYNC_SCHEMA,
            token = nativeToken,
            ownerUserUuid = "owner-1",
            capability = capability,
        )
        val changed = PushTokenSyncStateStore.fingerprint(
            schema = PushTokenSyncStateStore.SYNC_SCHEMA,
            token = fallbackToken,
            ownerUserUuid = "owner-1",
            capability = capability,
        )
        val noCapability = PushTokenSyncStateStore.fingerprint(
            schema = PushTokenSyncStateStore.SYNC_SCHEMA,
            token = nativeToken,
            ownerUserUuid = null,
            capability = null,
        )

        assertFalse(sync.isSynced(nativeToken, fingerprint))
        sync.markSynced(nativeToken, fingerprint)
        assertTrue(sync.isSynced(nativeToken, fingerprint))
        assertFalse(sync.isSynced(fallbackToken, fingerprint))
        assertFalse(sync.isSynced(nativeToken, changed))
        assertFalse(fingerprint == changed)
        assertTrue(fingerprint.contains("\"schema\":\"${PushTokenSyncStateStore.SYNC_SCHEMA}\""))
        assertTrue(fingerprint.contains("\"ownerUserUuid\":\"owner-1\""))
        assertTrue(fingerprint.contains("\"previewKeyId\":\"key-1\""))
        assertTrue(noCapability.contains("\"capability\":null"))
        assertTrue(noCapability.contains("\"ownerUserUuid\":null"))

        sync.clear()
        assertFalse(sync.isSynced(nativeToken, fingerprint))
    }
}
