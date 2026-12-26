package social.flora.mobile.feature.messages

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import social.flora.ffi.contracts.BridgeHttpMethod

class FscpV2HistoryBackupApiTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val epoch = "22222222-2222-4222-8222-222222222222"
    private val keyId = "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
    private val device = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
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
    private val material = FscpHistoryBackupKeyMaterial(fscpHistoryBase64Url(key), kdf)

    private class FakeTransport : FscpV2Transport {
        data class Request(val method: BridgeHttpMethod, val path: String, val body: JsonElement?)
        val requests = mutableListOf<Request>()
        val responses = ArrayDeque<FscpV2HttpResponse>()
        var throwOnNext = false

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            requests += Request(method, pathAndQuery, body)
            if (throwOnNext) {
                throwOnNext = false
                throw FscpV2TransportException()
            }
            return responses.removeFirstOrNull() ?: FscpV2HttpResponse(500, null)
        }
    }

    private fun entry(body: String, wire: String = this.wire) = buildHistoryBackupEntryV2(
        wire = wire,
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
        createdAt = createdAt,
    )

    private fun record(
        entries: List<FscpHistoryBackupEntry>,
        revision: Long = 1L,
        sealKey: ByteArray = key,
        sealKdf: FscpHistoryBackupKdf = kdf,
    ): FscpHistoryBackupRecord = sealHistoryBackupRecordV2(
        plaintext = FscpHistoryBackupPlaintext(
            version = 2,
            userUuid = owner,
            primaryKeyEpochId = epoch,
            entries = entries,
        ),
        key = sealKey,
        historyRevision = revision,
        historyBackupKeyId = keyId,
        createdAt = createdAt,
        updatedAt = createdAt,
        kdf = sealKdf,
        nonce = ByteArray(24) { 5 },
    )

    private fun jsonRecordResponse(record: FscpHistoryBackupRecord) = FscpV2HttpResponse(
        200,
        buildJsonObject { put("historyBackup", record.toJson()) },
    )

    @Test
    fun `fetch returns null on 404 and parses the record otherwise`() = runBlocking {
        val transport = FakeTransport()
        transport.responses.add(FscpV2HttpResponse(404, null))
        assertNull(fetchHistoryBackupRecordV2(transport, device))
        assertEquals(
            FakeTransport.Request(
                BridgeHttpMethod.GET,
                "/api/messaging/e2e/history-backup?deviceUuid=$device",
                null,
            ),
            transport.requests.single(),
        )

        val stored = record(listOf(entry("hello")))
        transport.responses.add(jsonRecordResponse(stored))
        val fetched = fetchHistoryBackupRecordV2(transport, device)
        assertEquals(stored, fetched)
    }

    @Test
    fun `fetch surfaces status and server code on non-2xx`() = runBlocking {
        val transport = FakeTransport()
        transport.responses.add(
            FscpV2HttpResponse(
                403,
                buildJsonObject { put("code", "messaging.e2e.history_backup.forbidden") },
            ),
        )
        try {
            fetchHistoryBackupRecordV2(transport, device)
            fail("expected HTTP exception")
        } catch (error: FscpV2HistoryBackupHttpException) {
            assertEquals(403, error.status)
            assertEquals("messaging.e2e.history_backup.forbidden", error.code)
        }
    }

    @Test
    fun `upload posts the record to the device-scoped path and reports conflicts`() = runBlocking {
        val transport = FakeTransport()
        val stored = record(listOf(entry("hello")))
        transport.responses.add(FscpV2HttpResponse(204, null))
        uploadHistoryBackupRecordV2(transport, stored, device)
        assertEquals(BridgeHttpMethod.POST, transport.requests.single().method)
        assertEquals(
            "/api/messaging/e2e/history-backup?deviceUuid=$device",
            transport.requests.single().path,
        )
        assertEquals(stored.toJson(), transport.requests.single().body)

        transport.responses.add(
            FscpV2HttpResponse(409, buildJsonObject { put("code", "messaging.e2e.history_backup.revision_conflict") }),
        )
        try {
            uploadHistoryBackupRecordV2(transport, stored, device)
            fail("expected HTTP exception")
        } catch (error: FscpV2HistoryBackupHttpException) {
            assertEquals(409, error.status)
            assertEquals("messaging.e2e.history_backup.revision_conflict", error.code)
        }
    }

    @Test
    fun `create key material uses the deterministic owner KDF and validates explicit KDF`() = runBlocking {
        val first = createHistoryBackupKeyMaterialV2(
            password = "correct horse battery staple",
            ownerUserUuid = " $owner ",
        )
        val second = createHistoryBackupKeyMaterialV2(
            password = "correct horse battery staple",
            ownerUserUuid = owner,
        )
        assertEquals(first, second)
        assertEquals(defaultHistoryBackupKdfV2(owner), first.kdf)
        assertEquals(32, fscpHistoryFromBase64Url(first.keyBase64Url).size)
        assertEquals(
            "atEK-X8XRBGb1xNchRIdxYl5T5xdZGIAuK1Na-zxUIQ",
            createHistoryBackupKeyMaterialV2("correct horse battery staple", kdf = kdf).keyBase64Url,
        )
    }

    @Test
    fun `open with key rejects mismatched KDF before decrypting`() {
        val stored = record(listOf(entry("hello")))
        val otherKdf = kdf.copy(saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 3 }))
        val otherMaterial = FscpHistoryBackupKeyMaterial(fscpHistoryBase64Url(key), otherKdf)
        try {
            openHistoryBackupRecordWithKeyV2(owner, stored, otherMaterial)
            fail("expected key mismatch")
        } catch (_: FscpV2HistoryBackupKeyMismatchException) {
            // expected
        }
        val opened = openHistoryBackupRecordWithKeyV2(owner, stored, material)
        assertEquals(entry("hello"), opened.plaintext.entries.single())
    }

    @Test
    fun `merge with key creates revision one and merges existing entries`() = runBlocking {
        val transport = FakeTransport()
        val existing = record(listOf(entry("old", "fscp2:OLD")), revision = 1)
        val incoming = entry("new", "fscp2:NEW")
        transport.responses.add(jsonRecordResponse(existing))
        transport.responses.add(FscpV2HttpResponse(204, null))
        var tick = 0
        val uploaded = mergeHistoryBackupEntriesWithKeyV2(
            transport = transport,
            ownerUserUuid = owner,
            keyMaterial = material,
            deviceUuid = device,
            primaryKeyEpochId = epoch,
            entries = listOf(incoming),
            newUuid = { "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb" },
            now = { if (tick++ == 0) createdAt else "2026-12-18T11:00:00.000Z" },
        )
        assertEquals(2L, uploaded.historyRevision)
        assertEquals(keyId, uploaded.historyBackupKeyId)
        assertEquals(createdAt, uploaded.createdAt)
        assertEquals("2026-12-18T11:00:00.000Z", uploaded.updatedAt)
        val opened = openHistoryBackupRecordWithKeyV2(owner, uploaded, material)
        assertEquals(2, opened.plaintext.entries.size)
        assertTrue(opened.plaintext.entries.any { it.wireHashBase64Url == incoming.wireHashBase64Url })

        // Fresh record (no existing): revision 1 with the supplied key id.
        val freshTransport = FakeTransport()
        freshTransport.responses.add(FscpV2HttpResponse(404, null))
        freshTransport.responses.add(FscpV2HttpResponse(204, null))
        val created = mergeHistoryBackupEntriesWithKeyV2(
            transport = freshTransport,
            ownerUserUuid = owner,
            keyMaterial = material,
            deviceUuid = device,
            primaryKeyEpochId = epoch,
            entries = listOf(incoming),
            newUuid = { "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb" },
            now = { createdAt },
        )
        assertEquals(1L, created.historyRevision)
        assertEquals("bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", created.historyBackupKeyId)
        assertEquals(1, openHistoryBackupRecordWithKeyV2(owner, created, material).plaintext.entries.size)
    }

    @Test
    fun `merge with key retries a revision conflict against the latest record`() = runBlocking {
        val transport = FakeTransport()
        val incoming = entry("new", "fscp2:NEW")
        val existing = record(listOf(entry("old", "fscp2:OLD")), revision = 2)
        transport.responses.add(jsonRecordResponse(existing))
        transport.responses.add(
            FscpV2HttpResponse(409, buildJsonObject { put("code", "messaging.e2e.history_backup.revision_conflict") }),
        )
        transport.responses.add(jsonRecordResponse(existing))
        transport.responses.add(FscpV2HttpResponse(204, null))
        val uploaded = mergeHistoryBackupEntriesWithKeyV2(
            transport = transport,
            ownerUserUuid = owner,
            keyMaterial = material,
            deviceUuid = device,
            primaryKeyEpochId = epoch,
            entries = listOf(incoming),
            now = { createdAt },
        )
        assertEquals(3L, uploaded.historyRevision)
        assertEquals(2, transport.requests.count { it.method == BridgeHttpMethod.POST })
        assertEquals(2, transport.requests.count { it.method == BridgeHttpMethod.GET })
    }

    @Test
    fun `merge with password opens the stored record with its own KDF`() = runBlocking {
        val password = "correct horse battery staple"
        val sealedMaterial = createHistoryBackupKeyMaterialV2(password = password, kdf = kdf)
        val transport = FakeTransport()
        val existing = record(
            listOf(entry("old", "fscp2:OLD")),
            revision = 4,
            sealKey = fscpHistoryFromBase64Url(sealedMaterial.keyBase64Url),
            sealKdf = kdf,
        )
        transport.responses.add(jsonRecordResponse(existing))
        transport.responses.add(FscpV2HttpResponse(204, null))
        val uploaded = mergeHistoryBackupEntriesV2(
            transport = transport,
            ownerUserUuid = owner,
            password = password,
            deviceUuid = device,
            primaryKeyEpochId = epoch,
            entries = listOf(entry("new", "fscp2:NEW")),
            now = { createdAt },
        )
        assertEquals(5L, uploaded.historyRevision)
        assertEquals(kdf, uploaded.kdf)
        val opened = openHistoryBackupRecordV2(
            record = uploaded.toJson(),
            key = fscpHistoryFromBase64Url(sealedMaterial.keyBase64Url),
            expectedUserUuid = owner,
        )
        assertEquals(2, opened.plaintext.entries.size)
    }

    @Test
    fun `append builds the entry and merges it`() = runBlocking {
        val transport = FakeTransport()
        transport.responses.add(FscpV2HttpResponse(404, null))
        transport.responses.add(FscpV2HttpResponse(204, null))
        val created = appendHistoryBackupEntryV2(
            transport = transport,
            ownerUserUuid = owner,
            password = "correct horse battery staple",
            deviceUuid = device,
            primaryKeyEpochId = epoch,
            wire = wire,
            plaintext = JsonObject(
                mapOf(
                    "type" to JsonPrimitive("text"),
                    "body" to JsonPrimitive("hello"),
                    "clientCreatedAt" to JsonPrimitive(createdAt),
                ),
            ),
            now = { createdAt },
        )
        val posted = transport.requests.last()
        assertEquals(BridgeHttpMethod.POST, posted.method)
        assertNotNull(posted.body)
        val material = createHistoryBackupKeyMaterialV2(
            password = "correct horse battery staple",
            ownerUserUuid = owner,
        )
        val opened = openHistoryBackupRecordWithKeyV2(owner, created, material)
        val saved = opened.plaintext.entries.single()
        assertEquals(historyWireHashV2(wire), saved.wireHashBase64Url)
        assertEquals("hello", ((saved.plaintext.getValue("blocks") as kotlinx.serialization.json.JsonArray)[0] as JsonObject).getValue("body").let { (it as JsonPrimitive).content })
    }
}
