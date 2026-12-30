package social.flora.mobile.feature.messages

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class FscpV2HistoryBackupCryptoTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val epoch = "22222222-2222-4222-8222-222222222222"
    private val keyId = "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
    private val wire = "fscp2:AAAA"
    private val createdAt = "2026-12-18T10:00:00.000Z"

    private val kdf = FscpHistoryBackupKdf(
        name = "argon2id",
        memoryKiB = 65_536,
        iterations = 3,
        parallelism = 1,
        saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 7 }),
    )
    private val key = ByteArray(32) { 9 }
    private val nonce = ByteArray(24) { 5 }

    private fun textEntry(body: String, wire: String = this.wire, createdAt: String = this.createdAt) =
        buildHistoryBackupEntryV2(
            wire = wire,
            createdAt = createdAt,
            plaintext = buildJsonObject {
                put("type", "blocks")
                put("version", 1)
                put(
                    "blocks",
                    kotlinx.serialization.json.buildJsonArray {
                        add(buildJsonObject {
                            put("kind", "text")
                            put("body", body)
                        })
                    },
                )
                put("clientCreatedAt", createdAt)
            },
        )

    private fun plaintext(entries: List<FscpHistoryBackupEntry>) =
        FscpHistoryBackupPlaintext(
            version = 2,
            userUuid = owner,
            primaryKeyEpochId = epoch,
            entries = entries,
        )

    private fun seal(
        entries: List<FscpHistoryBackupEntry>,
        revision: Long = 1L,
        plaintextOverride: FscpHistoryBackupPlaintext = plaintext(entries),
    ): FscpHistoryBackupRecord = sealHistoryBackupRecordV2(
        plaintext = plaintextOverride,
        key = key,
        historyRevision = revision,
        historyBackupKeyId = keyId,
        createdAt = createdAt,
        updatedAt = createdAt,
        kdf = kdf,
        nonce = nonce,
    )

    private fun assertThrowsCode(
        expected: FscpHistoryBackupErrorCode,
        block: () -> Unit,
    ) {
        try {
            block()
            fail("Expected FscpHistoryBackupException($expected)")
        } catch (error: FscpHistoryBackupException) {
            assertEquals(expected, error.code)
        }
    }

    @Test
    fun `hashes the exact wire into a stable 32-byte base64url id`() {
        val hash = historyWireHashV2("  $wire  ")
        assertEquals(historyWireHashV2(wire), hash)
        assertTrue(Regex("^[A-Za-z0-9_-]{43}$").matches(hash))
        assertNotEquals(historyWireHashV2("fscp2:AAAB"), hash)
        assertThrowsCode(FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT) {
            historyWireHashV2("   ")
        }
    }

    @Test
    fun `seals and opens a record with bound AAD and canonical entry limits`() {
        val entry = textEntry("hello")
        val record = seal(listOf(entry))
        val opened = openHistoryBackupRecordV2(
            record = record.toJson(),
            key = key,
            expectedUserUuid = owner,
            expectedPrimaryKeyEpochId = epoch,
        )

        assertEquals(2, record.version)
        assertEquals(2, record.historyFormatVersion)
        assertEquals(keyId, record.historyBackupKeyId)
        assertEquals(kdf, record.kdf)
        assertEquals(FscpHistoryBackupAead("xchacha20-poly1305", fscpHistoryBase64Url(nonce)), record.aead)
        assertEquals(plaintext(listOf(entry)), opened.plaintext)
        assertEquals(entry, opened.plaintext.entries.single())
        assertEquals(
            "flora.messaging.history-backup.v2 | $owner | 1 | $keyId | $epoch | argon2id | 65536 | 3 | 1 | ${kdf.saltBase64Url} | xchacha20-poly1305",
            buildHistoryBackupAadV2(
                userUuid = owner,
                historyRevision = 1L,
                historyBackupKeyId = keyId,
                primaryKeyEpochId = epoch,
                kdf = kdf,
                aeadName = "xchacha20-poly1305",
            ),
        )
    }

    @Test
    fun `xchacha20-poly1305 matches the libsodium reference vector`() {
        val vectorKey = ByteArray(32) { 9 }
        val vectorNonce = ByteArray(24) { 5 }
        val aad = "flora.messaging.history-backup.v2 | test".toByteArray(Charsets.UTF_8)
        val pt = "{\"a\":1}".toByteArray(Charsets.UTF_8)
        val ciphertext = xChaCha20Poly1305(true, vectorKey, vectorNonce, aad, pt)
        assertEquals("v-QVso0337lzAXNlXcSB2VS2cFITFwk", fscpHistoryBase64Url(ciphertext))
        assertArrayEquals(pt, xChaCha20Poly1305(false, vectorKey, vectorNonce, aad, ciphertext))
    }

    @Test
    fun `argon2id matches the libsodium reference vector`() = runBlocking {
        val vectorKdf = FscpHistoryBackupKdf(
            name = "argon2id",
            memoryKiB = 65_536,
            iterations = 3,
            parallelism = 1,
            saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 7 }),
        )
        val derived = deriveHistoryBackupKeyV2("correct horse battery staple", vectorKdf)
        assertEquals(32, derived.size)
        assertEquals("atEK-X8XRBGb1xNchRIdxYl5T5xdZGIAuK1Na-zxUIQ", fscpHistoryBase64Url(derived))
    }

    @Test
    fun `derives the key from the account password with the record KDF`() = runBlocking {
        val first = deriveHistoryBackupKeyV2("correct horse battery staple", kdf)
        val second = deriveHistoryBackupKeyV2("correct horse battery staple", kdf)
        val other = deriveHistoryBackupKeyV2("other password", kdf)
        assertEquals(32, first.size)
        assertArrayEquals(first, second)
        assertTrue(!first.contentEquals(other))
    }

    @Test
    fun `rejects a wrong key and any tampered AAD or ciphertext field`() {
        val record = seal(listOf(textEntry("secret")))
        assertThrowsCode(FscpHistoryBackupErrorCode.DECRYPT_FAILED) {
            openHistoryBackupRecordV2(record.toJson(), ByteArray(32) { 1 })
        }

        val tampers: List<Pair<String, (JsonObject) -> JsonObject>> = listOf(
            "historyRevision" to { obj -> JsonObject(obj + ("historyRevision" to JsonPrimitive(2))) },
            "historyBackupKeyId" to { obj ->
                JsonObject(obj + ("historyBackupKeyId" to JsonPrimitive("44444444-4444-4444-8444-444444444444")))
            },
            "primaryKeyEpochId" to { obj ->
                JsonObject(obj + ("primaryKeyEpochId" to JsonPrimitive("55555555-5555-4555-8555-555555555555")))
            },
            "userUuid" to { obj ->
                JsonObject(obj + ("userUuid" to JsonPrimitive("66666666-6666-4666-8666-666666666666")))
            },
            "kdf" to { obj ->
                val rawKdf = obj.getValue("kdf") as JsonObject
                JsonObject(obj + ("kdf" to JsonObject(rawKdf + ("memoryKiB" to JsonPrimitive(131_072)))))
            },
        )
        for ((_, tamper) in tampers) {
            assertThrowsCode(FscpHistoryBackupErrorCode.DECRYPT_FAILED) {
                openHistoryBackupRecordV2(tamper(record.toJson()), key)
            }
        }

        val cipher = fscpHistoryFromBase64Url(record.ciphertextBase64Url)
        cipher[0] = (cipher[0].toInt() xor 0x01).toByte()
        val tamperedCiphertext = record.toJson().let { obj ->
            JsonObject(obj + ("ciphertextBase64Url" to JsonPrimitive(fscpHistoryBase64Url(cipher))))
        }
        assertThrowsCode(FscpHistoryBackupErrorCode.DECRYPT_FAILED) {
            openHistoryBackupRecordV2(tamperedCiphertext, key)
        }
    }

    @Test
    fun `rejects unknown record fields, versions and ids`() {
        val record = seal(listOf(textEntry("hello")))
        val base = record.toJson()
        fun with(key: String, value: JsonElement) = JsonObject(base + (key to value))

        val cases: List<Pair<JsonElement, FscpHistoryBackupErrorCode>> = listOf(
            with("extra", JsonPrimitive(true)) to FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            with("version", JsonPrimitive(1)) to FscpHistoryBackupErrorCode.UNSUPPORTED_VERSION,
            with("historyFormatVersion", JsonPrimitive(1)) to FscpHistoryBackupErrorCode.UNSUPPORTED_VERSION,
            with("historyRevision", JsonPrimitive(0)) to FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            with("historyBackupKeyId", JsonPrimitive(keyId.uppercase())) to FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            with("createdAt", JsonPrimitive("")) to FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            with("ciphertextBase64Url", JsonPrimitive("AAAA=")) to FscpHistoryBackupErrorCode.MALFORMED_RECORD,
        )
        for ((candidate, code) in cases) {
            assertThrowsCode(code) { parseHistoryBackupRecordV2(candidate) }
        }
    }

    @Test
    fun `rejects KDF and AEAD values outside the allowed window`() {
        val record = seal(listOf(textEntry("hello")))
        val base = record.toJson()
        val rawKdf = base.getValue("kdf") as JsonObject
        fun withKdf(update: Map<String, JsonElement>): JsonElement =
            JsonObject(base + ("kdf" to JsonObject(rawKdf + update)))

        val badKdf: List<JsonElement> = listOf(
            withKdf(mapOf("name" to JsonPrimitive("scrypt"))),
            withKdf(mapOf("memoryKiB" to JsonPrimitive(65_535))),
            withKdf(mapOf("memoryKiB" to JsonPrimitive(262_145))),
            withKdf(mapOf("iterations" to JsonPrimitive(2))),
            withKdf(mapOf("iterations" to JsonPrimitive(17))),
            withKdf(mapOf("parallelism" to JsonPrimitive(2))),
            withKdf(mapOf("saltBase64Url" to JsonPrimitive(fscpHistoryBase64Url(ByteArray(15))))),
        )
        for (candidate in badKdf) {
            assertThrowsCode(FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED) {
                parseHistoryBackupRecordV2(candidate)
            }
        }
        val rawAead = base.getValue("aead") as JsonObject
        val nonceValue = rawAead.getValue("nonceBase64Url")
        val badAead: List<JsonElement> = listOf(
            JsonObject(base + ("aead" to buildJsonObject {
                put("name", "aes-gcm")
                put("nonceBase64Url", nonceValue)
            })),
            JsonObject(base + ("aead" to buildJsonObject {
                put("name", "xchacha20-poly1305")
                put("nonceBase64Url", fscpHistoryBase64Url(ByteArray(12)))
            })),
        )
        for (candidate in badAead) {
            assertThrowsCode(FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED) {
                parseHistoryBackupRecordV2(candidate)
            }
        }
    }

    @Test
    fun `rejects expected owner and epoch mismatches before returning data`() {
        val record = seal(listOf(textEntry("hello")))
        assertThrowsCode(FscpHistoryBackupErrorCode.OWNER_MISMATCH) {
            openHistoryBackupRecordV2(
                record = record.toJson(),
                key = key,
                expectedUserUuid = "77777777-7777-4777-8777-777777777777",
            )
        }
        assertThrowsCode(FscpHistoryBackupErrorCode.EPOCH_MISMATCH) {
            openHistoryBackupRecordV2(
                record = record.toJson(),
                key = key,
                expectedPrimaryKeyEpochId = "88888888-8888-4888-8888-888888888888",
            )
        }
    }

    @Test
    fun `merges by wire hash with existing entries winning and prunes the oldest first`() {
        val first = textEntry("first", "fscp2:ONE", "2026-12-18T09:00:00.000Z")
        val second = textEntry("second", "fscp2:TWO", "2026-12-18T10:00:00.000Z")
        val third = textEntry("third", "fscp2:THREE", "2026-12-18T11:00:00.000Z")
        val conflictingPlaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 1)
            put("blocks", kotlinx.serialization.json.buildJsonArray {
                add(buildJsonObject {
                    put("kind", "text")
                    put("body", "remote")
                })
            })
            put("clientCreatedAt", first.createdAt)
        }
        val conflicting = first.copy(plaintext = conflictingPlaintext)

        val merged = mergeHistoryBackupPlaintextV2(
            userUuid = owner,
            primaryKeyEpochId = epoch,
            existing = listOf(first),
            incoming = listOf(conflicting, second, third),
        )
        assertEquals(
            listOf(first, second, third).map { it.wireHashBase64Url },
            merged.entries.map { it.wireHashBase64Url },
        )
        assertEquals(first, merged.entries.first())

        val capped = mergeHistoryBackupPlaintextV2(
            userUuid = owner,
            primaryKeyEpochId = epoch,
            existing = listOf(first, second),
            incoming = listOf(third),
            maxEntries = 2,
        )
        assertEquals(
            listOf("2026-12-18T10:00:00.000Z", "2026-12-18T11:00:00.000Z"),
            capped.entries.map { it.createdAt },
        )

        val byteCapped = mergeHistoryBackupPlaintextV2(
            userUuid = owner,
            primaryKeyEpochId = epoch,
            existing = listOf(first, second),
            incoming = emptyList(),
            maxPlaintextBytes = 200,
        )
        assertTrue(byteCapped.entries.size <= 1)

        assertEquals(4096, FSCP_V2_MAX_HISTORY_ENTRIES)
        assertEquals(4 * 1024 * 1024, FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES)
    }

    @Test
    fun `rejects duplicate entries and unknown plaintext fields on seal`() {
        val entry = textEntry("hello")
        assertThrowsCode(FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT) {
            seal(listOf(entry, entry))
        }
        val withExtra = JsonObject(
            plaintext(listOf(entry)).toJson() + ("extra" to JsonPrimitive(1)),
        )
        val parsed = runCatching {
            validateHistoryBackupPlaintextV2(withExtra)
        }.exceptionOrNull() as? FscpHistoryBackupException
        assertEquals(FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT, parsed?.code)
    }

    @Test
    fun `derives one deterministic default KDF per owner for a brand-new record`() {
        val first = defaultHistoryBackupKdfV2(owner)
        val second = defaultHistoryBackupKdfV2(" ${owner.uppercase()} ")
        val other = defaultHistoryBackupKdfV2(epoch)
        assertEquals(first, second)
        assertEquals("argon2id", first.name)
        assertEquals(65_536, first.memoryKiB)
        assertEquals(3, first.iterations)
        assertEquals(1, first.parallelism)
        assertEquals(16, fscpHistoryFromBase64Url(first.saltBase64Url).size)
        assertNotEquals(first.saltBase64Url, other.saltBase64Url)
        assertThrowsCode(FscpHistoryBackupErrorCode.MALFORMED_RECORD) {
            defaultHistoryBackupKdfV2("not-a-uuid")
        }
    }

    @Test
    fun `key material round-trips through strict validation`() {
        val material = FscpHistoryBackupKeyMaterial(
            keyBase64Url = fscpHistoryBase64Url(key),
            kdf = kdf,
        )
        val parsed = parseHistoryBackupKeyMaterialV2(material.toJson())
        assertEquals(material, parsed)
        val withExtra = JsonObject(material.toJson() + ("extra" to JsonPrimitive(true)))
        assertNull(parseHistoryBackupKeyMaterialV2(withExtra))
        val badKey = JsonObject(
            material.toJson() + ("keyBase64Url" to JsonPrimitive(fscpHistoryBase64Url(ByteArray(31)))),
        )
        assertNull(parseHistoryBackupKeyMaterialV2(badKey))
    }

    @Test
    fun `key material refuses a non-canonical kdf salt and redacts toString`() {
        val canonicalSalt = fscpHistoryBase64Url(ByteArray(16) { 1 })
        val nonCanonicalSalt = canonicalSalt.dropLast(1) + 'R'
        val nonCanonicalKdf = kdf.copy(saltBase64Url = nonCanonicalSalt)
        val nonCanonical = FscpHistoryBackupKeyMaterial(
            keyBase64Url = fscpHistoryBase64Url(key),
            kdf = nonCanonicalKdf,
        )
        assertNull(parseHistoryBackupKeyMaterialV2(nonCanonical.toJson()))

        val material = FscpHistoryBackupKeyMaterial(fscpHistoryBase64Url(key), kdf)
        assertNotNull(parseHistoryBackupKeyMaterialV2(material.toJson()))
        assertFalse(material.toString().contains(material.keyBase64Url))
    }

    @Test
    fun `drops malformed blocks and keeps unknown kinds forward-compatible`() {
        val normalized = normalizeFscpMessagePlaintextV2(
            Json.parseToJsonElement(
                """
                {
                  "type": "blocks",
                  "version": 1,
                  "clientCreatedAt": "2026-12-18T10:00:00.000Z",
                  "blocks": [
                    {"kind": "text", "body": "hi"},
                    {"kind": "poll", "question": "?"},
                    {"kind": "image", "assetUuid": "a", "contentType": "image/png", "encryption": {"algorithm": "aes-gcm", "keyBase64Url": "k", "nonceBase64Url": "n"}}
                  ]
                }
                """.trimIndent(),
            ),
        )
        val blocks = normalized.getValue("blocks") as JsonArray
        assertEquals(3, blocks.size)
        assertEquals("unknown", (blocks[1] as JsonObject).getValue("kind").let { (it as JsonPrimitive).content })
        assertEquals("poll", (blocks[1] as JsonObject).getValue("originalKind").let { (it as JsonPrimitive).content })
        assertEquals("image", (blocks[2] as JsonObject).getValue("kind").let { (it as JsonPrimitive).content })
    }

    @Test
    fun `applies reader defaults to wire media blocks without display fields`() {
        val normalized = normalizeFscpMessagePlaintextV2(
            Json.parseToJsonElement(
                """
                {
                  "type": "blocks",
                  "version": 2,
                  "clientCreatedAt": "2025-12-20T12:00:00.000Z",
                  "frankingKeyBase64Url": null,
                  "blocks": [
                    {"kind": "image", "assetUuid": "a", "encryption": {"algorithm": "aes-gcm", "keyBase64Url": "k", "nonceBase64Url": "n"}},
                    {"kind": "voice", "assetUuid": "b", "encryption": {"algorithm": "aes-gcm", "keyBase64Url": "k", "nonceBase64Url": "n"}},
                    {"kind": "video", "assetUuid": "c", "encryption": {"algorithm": "aes-gcm", "keyBase64Url": "k", "nonceBase64Url": "n"}}
                  ]
                }
                """.trimIndent(),
            ),
        )
        val blocks = normalized.getValue("blocks") as JsonArray
        assertEquals(3, blocks.size)
        val image = blocks[0] as JsonObject
        assertEquals("image", image.getValue("kind").let { (it as JsonPrimitive).content })
        assertEquals("image/x-flora-frc-i", image.getValue("contentType").let { (it as JsonPrimitive).content })
        val voice = blocks[1] as JsonObject
        assertEquals("voice", voice.getValue("kind").let { (it as JsonPrimitive).content })
        assertEquals("application/octet-stream", voice.getValue("contentType").let { (it as JsonPrimitive).content })
        assertEquals(0L, voice.getValue("durationMs").let { (it as JsonPrimitive).content.toLong() })
        val video = blocks[2] as JsonObject
        assertEquals("video", video.getValue("kind").let { (it as JsonPrimitive).content })
        assertEquals("application/octet-stream", video.getValue("contentType").let { (it as JsonPrimitive).content })
        assertEquals(0L, video.getValue("width").let { (it as JsonPrimitive).content.toLong() })
        assertEquals(0L, video.getValue("height").let { (it as JsonPrimitive).content.toLong() })
    }
}
