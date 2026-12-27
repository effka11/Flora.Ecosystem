package social.flora.mobile.feature.messages

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FscpV2HistoryBackupKeyStoreTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val otherOwner = "22222222-2222-4222-8222-222222222222"
    private val kdf = FscpHistoryBackupKdf(
        name = "argon2id",
        memoryKiB = 65_536,
        iterations = 3,
        parallelism = 1,
        saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 4 }),
    )
    private val material = FscpHistoryBackupKeyMaterial(
        keyBase64Url = fscpHistoryBase64Url(ByteArray(32) { 9 }),
        kdf = kdf,
    )

    @Test
    fun `owner bound envelope roundtrips only for its owner`() {
        val encoded = encodeHistoryBackupKeyStorePlaintext(owner, material)
        assertNotNull(encoded)
        assertEquals(material, decodeHistoryBackupKeyStorePlaintext(owner, encoded!!, legacy = false))
        assertNull(decodeHistoryBackupKeyStorePlaintext(otherOwner, encoded, legacy = false))
    }

    @Test
    fun `owner bound envelope rejects extra fields and malformed payloads`() {
        val encoded = encodeHistoryBackupKeyStorePlaintext(owner, material)!!
        val parsed = Json.parseToJsonElement(String(encoded, Charsets.UTF_8)) as JsonObject
        val withExtra = JsonObject(parsed + ("extra" to JsonPrimitive(true)))
        assertNull(
            decodeHistoryBackupKeyStorePlaintext(
                owner,
                withExtra.toString().toByteArray(Charsets.UTF_8),
                legacy = false,
            ),
        )
        assertNull(decodeHistoryBackupKeyStorePlaintext(owner, "not json".toByteArray(), legacy = false))
        assertNull(decodeHistoryBackupKeyStorePlaintext(owner, ByteArray(0), legacy = false))
    }

    @Test
    fun `legacy plaintext accepts the material json and refuses malformed input`() {
        val legacy = material.toJson().toString().toByteArray(Charsets.UTF_8)
        assertEquals(material, decodeHistoryBackupKeyStorePlaintext(owner, legacy, legacy = true))
        val bad = buildJsonObject {
            put("keyBase64Url", material.keyBase64Url)
        }.toString().toByteArray(Charsets.UTF_8)
        assertNull(decodeHistoryBackupKeyStorePlaintext(owner, bad, legacy = true))
        assertNull(encodeHistoryBackupKeyStorePlaintext(" ", material))
    }

    @Test
    fun `key material toString redacts the derived key`() {
        assertFalse(material.toString().contains(material.keyBase64Url))
    }

    private fun sealedBlob(version: JsonPrimitive?, iv: String = "iv-1", ciphertext: String = "ct-1"): String =
        buildJsonObject {
            if (version != null) put("v", version)
            put("iv", iv)
            put("ciphertext", ciphertext)
        }.toString()

    @Test
    fun `load accepts the owner bound v2 envelope`() {
        val blob = sealedBlob(JsonPrimitive(2))
        val plaintext = encodeHistoryBackupKeyStorePlaintext(owner, material)!!
        var seen: Pair<String, String>? = null
        val result = decideHistoryBackupKeyStoreLoad(owner, blob) { ciphertext, iv ->
            seen = ciphertext to iv
            plaintext
        }
        assertEquals("ct-1" to "iv-1", seen)
        assertEquals(HistoryBackupKeyStoreLoadDecision.LOADED, result.decision)
        assertEquals(material, result.material)
    }

    @Test
    fun `load keeps the sealed blob on a transient decrypt failure`() {
        val blob = sealedBlob(JsonPrimitive(2))
        val nullResult = decideHistoryBackupKeyStoreLoad(owner, blob) { _, _ -> null }
        assertEquals(HistoryBackupKeyStoreLoadDecision.KEEP_STORED, nullResult.decision)
        assertNull(nullResult.material)
        val thrownResult = decideHistoryBackupKeyStoreLoad(owner, blob) { _, _ ->
            throw IllegalStateException("keystore unavailable")
        }
        assertEquals(HistoryBackupKeyStoreLoadDecision.KEEP_STORED, thrownResult.decision)
    }

    @Test
    fun `load preserves unknown future envelope versions and shapes`() {
        var decryptCalls = 0
        val futureShape = buildJsonObject {
            put("v", 3)
            put("wrappedKey", "next-generation")
        }.toString()
        val futureInt = decideHistoryBackupKeyStoreLoad(owner, futureShape) { _, _ ->
            decryptCalls += 1
            null
        }
        assertEquals(HistoryBackupKeyStoreLoadDecision.KEEP_STORED, futureInt.decision)
        assertNull(futureInt.material)
        val futureStringVersion = sealedBlob(JsonPrimitive("3"))
        val futureString = decideHistoryBackupKeyStoreLoad(owner, futureStringVersion) { _, _ ->
            decryptCalls += 1
            null
        }
        assertEquals(HistoryBackupKeyStoreLoadDecision.KEEP_STORED, futureString.decision)
        assertEquals(0, decryptCalls)
    }

    @Test
    fun `load marks malformed or foreign decrypted payloads for removal`() {
        val blob = sealedBlob(JsonPrimitive(2))
        val foreign = encodeHistoryBackupKeyStorePlaintext(otherOwner, material)!!
        val foreignResult = decideHistoryBackupKeyStoreLoad(owner, blob) { _, _ -> foreign }
        assertEquals(HistoryBackupKeyStoreLoadDecision.REMOVE_STORED, foreignResult.decision)
        assertNull(foreignResult.material)
        val malformedResult = decideHistoryBackupKeyStoreLoad(owner, blob) { _, _ ->
            "not json".toByteArray(Charsets.UTF_8)
        }
        assertEquals(HistoryBackupKeyStoreLoadDecision.REMOVE_STORED, malformedResult.decision)
        val missingShape = buildJsonObject {
            put("v", 2)
            put("iv", "iv-1")
        }.toString()
        val shapeResult = decideHistoryBackupKeyStoreLoad(owner, missingShape) { _, _ ->
            material.toJson().toString().toByteArray(Charsets.UTF_8)
        }
        assertEquals(HistoryBackupKeyStoreLoadDecision.REMOVE_STORED, shapeResult.decision)
    }

    @Test
    fun `load upgrades a legacy owner unbound blob and wipes the plaintext`() {
        val legacyBlob = sealedBlob(version = null, iv = "iv-legacy", ciphertext = "ct-legacy")
        val legacyPlaintext = material.toJson().toString().toByteArray(Charsets.UTF_8)
        var seen: Pair<String, String>? = null
        val result = decideHistoryBackupKeyStoreLoad(owner, legacyBlob) { ciphertext, iv ->
            seen = ciphertext to iv
            legacyPlaintext
        }
        assertEquals("ct-legacy" to "iv-legacy", seen)
        assertEquals(HistoryBackupKeyStoreLoadDecision.UPGRADE_LEGACY, result.decision)
        assertEquals(material, result.material)
        assertTrue(legacyPlaintext.all { it == 0.toByte() })
        val upgraded = encodeHistoryBackupKeyStorePlaintext(owner, result.material!!)!!
        assertEquals(material, decodeHistoryBackupKeyStorePlaintext(owner, upgraded, legacy = false))
    }

    @Test
    fun `load treats absent input as nothing stored and keeps an unparseable blob`() {
        assertEquals(
            HistoryBackupKeyStoreLoadDecision.ABSENT,
            decideHistoryBackupKeyStoreLoad(owner, null) { _, _ -> null }.decision,
        )
        assertEquals(
            HistoryBackupKeyStoreLoadDecision.ABSENT,
            decideHistoryBackupKeyStoreLoad(" ", sealedBlob(JsonPrimitive(2))) { _, _ -> null }.decision,
        )
        val unparseable = decideHistoryBackupKeyStoreLoad(owner, "not json") { _, _ -> null }
        assertEquals(HistoryBackupKeyStoreLoadDecision.KEEP_STORED, unparseable.decision)
    }
}
