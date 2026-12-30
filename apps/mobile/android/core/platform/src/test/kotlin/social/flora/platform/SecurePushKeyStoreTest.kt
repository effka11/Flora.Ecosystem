package social.flora.platform

import java.util.Base64
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class SecurePushKeyStoreTest {
    private class MemoryStorage : PushKeyValueStorage {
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

    private class FakeBox : SecurePushSecretBox {
        var failDecrypt = false

        override fun encrypt(plaintext: ByteArray): SealedSecret = SealedSecret(
            ciphertextBase64 = Base64.getEncoder().encodeToString(
                plaintext.map { (it.toInt() xor 0x5A).toByte() }.toByteArray(),
            ),
            ivBase64 = Base64.getEncoder().encodeToString("iv-1".toByteArray()),
        )

        override fun decrypt(ciphertextBase64: String, ivBase64: String): ByteArray? {
            if (failDecrypt) return null
            return runCatching {
                Base64.getDecoder().decode(ciphertextBase64)
                    .map { (it.toInt() xor 0x5A).toByte() }
                    .toByteArray()
            }.getOrNull()
        }
    }

    private class FakeFile : SecurePushPrivateKeyFile {
        var lines: List<String>? = null

        override fun readLines(): List<String>? = lines

        override fun write(ivBase64: String, ciphertextBase64: String) {
            lines = listOf(ivBase64, ciphertextBase64)
        }

        override fun delete() {
            lines = null
        }
    }

    private class FakeGenerator(vararg pairs: GeneratedSecurePushKeyPair) : SecurePushKeyPairGenerator {
        private val queue = ArrayDeque(pairs.toList())
        override var available = true
        var calls = 0
        var generated: GeneratedSecurePushKeyPair? = null

        override fun generate(): GeneratedSecurePushKeyPair? {
            if (!available) return null
            calls += 1
            val next = generated ?: queue.removeFirstOrNull() ?: return null
            return next
        }
    }

    private val firstKeys = GeneratedSecurePushKeyPair(
        privateKeyBase64Url = "private-key-one",
        previewKeyId = "preview-key-1",
        publicKeyBase64Url = "public-key-1",
    )
    private val secondKeys = GeneratedSecurePushKeyPair(
        privateKeyBase64Url = "private-key-two",
        previewKeyId = "preview-key-2",
        publicKeyBase64Url = "public-key-2",
    )

    private fun newStore(
        storage: MemoryStorage = MemoryStorage(),
        file: FakeFile = FakeFile(),
        box: FakeBox = FakeBox(),
        generator: FakeGenerator = FakeGenerator(firstKeys),
        uuids: List<String> = listOf("install-1", "install-2"),
    ): Triple<SecurePushKeyStore, MemoryStorage, FakeFile> {
        var index = 0
        val store = SecurePushKeyStore(
            prefs = storage,
            privateKeyFile = file,
            secretBox = box,
            keyGenerator = generator,
            uuidProvider = { uuids.getOrElse(index++) { "install-${index + 1}" } },
        )
        return Triple(store, storage, file)
    }

    @Test
    fun `ensure creates capability and seals the private key without plaintext`() {
        val generator = FakeGenerator(firstKeys)
        val (store, storage, file) = newStore(generator = generator)
        val capability = store.ensure("  OWNER-1 ")
        assertEquals(
            SecurePushCapability("install-1", "preview-key-1", "public-key-1"),
            capability,
        )
        assertEquals(capability, store.capability())
        assertEquals("owner-1", store.ownerUserUuid())
        assertEquals("private-key-one", store.readPrivateKey())
        assertEquals(1, generator.calls)

        val rawFile = file.lines.orEmpty().joinToString("\n")
        assertFalse(rawFile.contains("private-key-one"))
        assertTrue(storage.strings.containsKey("installation"))
        assertEquals("preview-key-1", storage.strings["key_id"])
        assertEquals("public-key-1", storage.strings["public"])
    }

    @Test
    fun `ensure is idempotent for the same owner and rotates on owner change`() {
        val generator = FakeGenerator(firstKeys, secondKeys)
        val (store, _, _) = newStore(generator = generator)
        val first = store.ensure("owner-1")
        val repeat = store.ensure("owner-1")
        assertEquals(first, repeat)
        assertEquals(1, generator.calls)

        val rotated = store.ensure("owner-2")
        assertNotEquals(first, rotated)
        assertEquals("owner-2", store.ownerUserUuid())
        assertEquals("private-key-two", store.readPrivateKey())
        assertEquals(secondKeys.previewKeyId, rotated.previewKeyId)
        assertEquals(2, generator.calls)
    }

    @Test
    fun `ensure regenerates when the private key blob is gone or corrupt`() {
        val generator = FakeGenerator(firstKeys, secondKeys)
        val (store, _, file) = newStore(generator = generator)
        store.ensure("owner-1")
        file.lines = listOf("only-one-line")
        assertNull(store.readPrivateKey())
        val regenerated = store.ensure("owner-1")
        assertEquals(secondKeys.previewKeyId, regenerated.previewKeyId)
        assertEquals("private-key-two", store.readPrivateKey())
        assertEquals(2, generator.calls)
    }

    @Test
    fun `ensure fails closed when native preview crypto is unavailable`() {
        val generator = FakeGenerator(firstKeys)
        generator.available = false
        val (store, storage, file) = newStore(generator = generator)
        assertThrows(IllegalStateException::class.java) { store.ensure("owner-1") }
        assertNull(store.capability())
        assertNull(store.readPrivateKey())
        assertNull(file.lines)
        assertTrue(storage.strings.isEmpty())
    }

    @Test
    fun `decrypt failure yields null private key`() {
        val box = FakeBox()
        val (store, _, _) = newStore(box = box)
        store.ensure("owner-1")
        box.failDecrypt = true
        assertNull(store.readPrivateKey())
    }

    @Test
    fun `previews toggle and presence state persist and clear preserves enabled`() {
        val (store, _, _) = newStore()
        assertTrue(store.previewsEnabled())
        store.setPreviewsEnabled(false)
        store.setActiveConversation("  ABC-1 ")
        assertEquals("abc-1", store.activeConversation())
        store.setAppForeground(true)
        assertTrue(store.isAppForeground())

        store.ensure("owner-1")
        store.clear()
        assertNull(store.capability())
        assertNull(store.readPrivateKey())
        assertNull(store.ownerUserUuid())
        assertNull(store.activeConversation())
        assertFalse(store.isAppForeground())
        assertFalse(store.previewsEnabled())

        store.setActiveConversation("   ")
        assertNull(store.activeConversation())

        val fresh = SecurePushKeyStore(
            prefs = MemoryStorage(),
            privateKeyFile = FakeFile(),
            secretBox = FakeBox(),
            keyGenerator = FakeGenerator(firstKeys),
        )
        assertTrue(fresh.previewsEnabled())
    }

    @Test
    fun `android native preview bridge reports unavailable on the JVM`() {
        assertFalse(FscpPreviewNative.available)
        assertNull(FscpPreviewNative.generateKeypair())
        assertNull(
            FscpPreviewNative.openPreview(
                "fscpnp1:secret",
                "owner",
                "install",
                "key",
                "private",
            ),
        )
        assertFalse(PlatformFscpPreviewDecoder.available)
        assertNull(
            PlatformFscpPreviewDecoder.openPreview(
                "fscpnp1:secret",
                "owner",
                "install",
                "key",
                "private",
            ),
        )
        assertFalse(PlatformSecurePushKeyGenerator.available)
        assertNull(PlatformSecurePushKeyGenerator.generate())
        assertFalse(UnavailableSecurePushPreviewDecoder.available)
        assertNull(
            UnavailableSecurePushPreviewDecoder.openPreview(
                "fscpnp1:secret",
                "owner",
                "install",
                "key",
                "private",
            ),
        )
    }

    @Test
    fun `capability is null until every metadata field exists`() {
        val (store, storage, _) = newStore()
        storage.putString("installation", "i")
        assertNull(store.capability())
        storage.putString("key_id", "k")
        assertNull(store.capability())
        storage.putString("public", "p")
        assertEquals(SecurePushCapability("i", "k", "p"), store.capability())
        assertNotNull(store.capability())
    }
}
