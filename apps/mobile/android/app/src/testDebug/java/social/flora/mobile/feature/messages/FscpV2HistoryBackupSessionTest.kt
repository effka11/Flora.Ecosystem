package social.flora.mobile.feature.messages

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeHttpMethod

class FscpV2HistoryBackupSessionTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val epoch = "22222222-2222-4222-8222-222222222222"
    private val keyId = "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
    private val device = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    private val wire = "fscp2:AAAA"
    private val wireTwo = "fscp2:AAAB"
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

    private class MemoryKeyStore : FscpV2HistoryBackupKeyStore {
        val saved = mutableMapOf<String, FscpHistoryBackupKeyMaterial>()
        var cleared = false

        override fun load(ownerUserUuid: String): FscpHistoryBackupKeyMaterial? =
            saved[normalizeHistoryBackupOwner(ownerUserUuid)]

        override fun save(ownerUserUuid: String, material: FscpHistoryBackupKeyMaterial) {
            saved[normalizeHistoryBackupOwner(ownerUserUuid)] = material
        }

        override fun clear(ownerUserUuid: String) {
            saved.remove(normalizeHistoryBackupOwner(ownerUserUuid))
        }

        override fun clearAll() {
            saved.clear()
            cleared = true
        }
    }

    private class FakeTransport : FscpV2Transport {
        data class Request(val method: BridgeHttpMethod, val path: String, val body: JsonElement?)
        val requests = mutableListOf<Request>()
        var responder: (Request) -> FscpV2HttpResponse = { FscpV2HttpResponse(404, null) }

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            val request = Request(method, pathAndQuery, body)
            requests += request
            return responder(request)
        }
    }

    private class BlockingTransport : FscpV2Transport {
        val started = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            started.complete(Unit)
            release.await()
            return FscpV2HttpResponse(404, null)
        }
    }

    private class CountingBlockingTransport : FscpV2Transport {
        val started = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        @Volatile var requests = 0

        override suspend fun request(
            method: BridgeHttpMethod,
            pathAndQuery: String,
            body: JsonElement?,
        ): FscpV2HttpResponse {
            requests += 1
            started.complete(Unit)
            release.await()
            return FscpV2HttpResponse(404, null)
        }
    }

    private fun plaintextObj(body: String): JsonObject = buildJsonObject {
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
    }

    private fun entry(body: String, wire: String = this.wire) = buildHistoryBackupEntryV2(
        wire = wire,
        plaintext = plaintextObj(body),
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

    private fun session(
        transport: FscpV2Transport,
        keyStore: FscpV2HistoryBackupKeyStore? = MemoryKeyStore(),
        password: String? = null,
        getDeviceUuid: (String) -> String = { device },
        getPrimaryKeyEpochId: (suspend (String) -> String?)? = { epoch },
        nowMs: () -> Long = { 1_000L },
    ): FscpV2HistoryBackupSession = FscpV2HistoryBackupSession(
        transport = transport,
        getPassword = { password },
        getDeviceUuid = getDeviceUuid,
        keyStore = keyStore,
        getPrimaryKeyEpochId = getPrimaryKeyEpochId,
        scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Dispatchers.Unconfined),
        now = { createdAt },
        nowMs = nowMs,
        flushDelayMs = 0L,
    )

    @Test
    fun `sync opens the stored record with cached material and indexes entries`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val stored = record(listOf(entry("hello")))
        transport.responder = { jsonRecordResponse(stored) }
        val session = session(transport, keyStore = keyStore)
        session.sync(owner)
        val looked = session.lookup(owner, wire)
        assertNotNull(looked)
        assertEquals(
            "hello",
            ((looked!!.getValue("blocks") as kotlinx.serialization.json.JsonArray)[0] as JsonObject)
                .getValue("body").let { (it as JsonPrimitive).content },
        )
        assertNull(session.lookup(owner, wireTwo))
        assertEquals(1, transport.requests.size)
        assertEquals(BridgeHttpMethod.GET, transport.requests.single().method)
    }

    @Test
    fun `sync without key store and password is a no-op request-free`() = runBlocking {
        val transport = FakeTransport()
        val session = session(transport, keyStore = null, password = null)
        session.sync(owner)
        assertTrue(transport.requests.isEmpty())
        assertNull(session.lookup(owner, wire))
    }

    @Test
    fun `sync with password creates and persists the owner default key when no record exists`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore()
        transport.responder = { FscpV2HttpResponse(404, null) }
        val session = session(transport, keyStore = keyStore, password = "correct horse battery staple")
        session.sync(owner)
        val saved = keyStore.saved[owner]
        assertNotNull(saved)
        assertEquals(defaultHistoryBackupKdfV2(owner), saved!!.kdf)
        assertEquals(1, transport.requests.size)
    }

    @Test
    fun `capture queues an entry and flush uploads it within a fresh record`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        var getCount = 0
        transport.responder = { request ->
            when (request.method) {
                BridgeHttpMethod.GET -> {
                    getCount += 1
                    FscpV2HttpResponse(404, null)
                }
                else -> FscpV2HttpResponse(204, null)
            }
        }
        val session = session(transport, keyStore = keyStore)
        session.capture(owner, wire, plaintextObj("captured"))
        assertNotNull(session.lookup(owner, wire))
        session.flush(owner)
        val post = transport.requests.last()
        assertEquals(BridgeHttpMethod.POST, post.method)
        val postedBody = post.body as JsonObject
        val uploaded = parseHistoryBackupRecordV2(postedBody)
        assertEquals(1L, uploaded.historyRevision)
        assertEquals(kdf, uploaded.kdf)
        val opened = openHistoryBackupRecordWithKeyV2(owner, uploaded, material)
        assertEquals(historyWireHashV2(wire), opened.plaintext.entries.single().wireHashBase64Url)
        // A second flush with nothing pending performs no request.
        val requestCount = transport.requests.size
        session.flush(owner)
        assertEquals(requestCount, transport.requests.size)
    }

    @Test
    fun `flush retries once with the record KDF on key mismatch`() = runBlocking {
        val password = "correct horse battery staple"
        val newKdf = FscpHistoryBackupKdf(
            name = "argon2id",
            memoryKiB = 65_536,
            iterations = 3,
            parallelism = 1,
            saltBase64Url = fscpHistoryBase64Url(ByteArray(16) { 3 }),
        )
        val newMaterial = createHistoryBackupKeyMaterialV2(password = password, kdf = newKdf)
        val stored = record(
            listOf(entry("remote", wireTwo)),
            revision = 2,
            sealKey = fscpHistoryFromBase64Url(newMaterial.keyBase64Url),
            sealKdf = newKdf,
        )
        val transport = FakeTransport()
        var posted = 0
        transport.responder = { request ->
            when (request.method) {
                BridgeHttpMethod.GET -> jsonRecordResponse(stored)
                else -> {
                    posted += 1
                    FscpV2HttpResponse(204, null)
                }
            }
        }
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val session = session(transport, keyStore = keyStore, password = password)
        session.capture(owner, wire, plaintextObj("local"))
        // Capture might already flush in its own coroutine (delay 0); wait until it settles.
        session.flush(owner)
        assertEquals(1, posted)
        assertEquals(newMaterial.kdf, keyStore.saved[owner]?.kdf)
        assertEquals(newMaterial.keyBase64Url, keyStore.saved[owner]?.keyBase64Url)
        val postBody = transport.requests.last { it.method == BridgeHttpMethod.POST }.body as JsonObject
        val uploaded = parseHistoryBackupRecordV2(postBody)
        assertEquals(3L, uploaded.historyRevision)
        val opened = openHistoryBackupRecordWithKeyV2(owner, uploaded, newMaterial)
        assertEquals(2, opened.plaintext.entries.size)
    }

    @Test
    fun `lookupOrSync fetches once then respects the throttle`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val stored = record(listOf(entry("from history")))
        var clock = 10_000L
        transport.responder = { jsonRecordResponse(stored) }
        val session = session(transport, keyStore = keyStore, nowMs = { clock })
        val found = session.lookupOrSync(owner, wire)
        assertNotNull(found)
        assertEquals(1, transport.requests.size)

        val sessionMiss = session(transport, keyStore = keyStore, nowMs = { clock })
        assertNull(sessionMiss.lookupOrSync(owner, wireTwo))
        assertEquals(2, transport.requests.size)
        // Within the throttle window the second miss does not hit the server again.
        assertNull(sessionMiss.lookupOrSync(owner, wireTwo))
        assertEquals(2, transport.requests.size)
        // After the window it does.
        clock += V2_HISTORY_LOOKUP_SYNC_THROTTLE_MS
        assertNull(sessionMiss.lookupOrSync(owner, wireTwo))
        assertEquals(3, transport.requests.size)
    }

    @Test
    fun `lookupOrSync anchors the throttle at sync completion`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val stored = record(listOf(entry("from history")))
        var clock = 10_000L
        var slow = true
        transport.responder = { request ->
            if (request.method == BridgeHttpMethod.GET && slow) {
                slow = false
                clock += V2_HISTORY_LOOKUP_SYNC_THROTTLE_MS
            }
            jsonRecordResponse(stored)
        }
        val session = session(transport, keyStore = keyStore, nowMs = { clock })
        assertNull(session.lookupOrSync(owner, wireTwo))
        assertEquals(1, transport.requests.size)
        // The slow pass outlasted a throttle window; the next miss still waits a full window
        // measured from completion instead of fetching again immediately.
        assertNull(session.lookupOrSync(owner, wireTwo))
        assertEquals(1, transport.requests.size)
        clock += V2_HISTORY_LOOKUP_SYNC_THROTTLE_MS
        assertNull(session.lookupOrSync(owner, wireTwo))
        assertEquals(2, transport.requests.size)
    }

    @Test
    fun `rememberContext supplies the epoch for a flush without a resolver`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        transport.responder = { request ->
            when (request.method) {
                BridgeHttpMethod.GET -> FscpV2HttpResponse(404, null)
                else -> FscpV2HttpResponse(204, null)
            }
        }
        val session = session(transport, keyStore = keyStore, getPrimaryKeyEpochId = null)
        session.capture(owner, wire, plaintextObj("queued"))
        session.flush(owner)
        assertTrue(transport.requests.none { it.method == BridgeHttpMethod.POST })
        session.rememberContext(owner, epoch)
        session.flush(owner)
        assertTrue(transport.requests.any { it.method == BridgeHttpMethod.POST })
    }

    @Test
    fun `network failures are swallowed by sync capture and lookupOrSync`() = runBlocking {
        val transport = FakeTransport()
        transport.responder = { throw FscpV2TransportException() }
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val session = session(transport, keyStore = keyStore)
        session.sync(owner)
        session.capture(owner, wire, plaintextObj("local"))
        session.flush(owner)
        assertNull(session.lookupOrSync(owner, wireTwo))
        assertNotNull(session.lookup(owner, wire))
        session.reset()
        assertNull(session.lookup(owner, wire))
    }

    @Test
    fun `reset drops the process-local state`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        transport.responder = { jsonRecordResponse(record(listOf(entry("hello")))) }
        val session = session(transport, keyStore = keyStore)
        session.sync(owner)
        assertNotNull(session.lookup(owner, wire))
        session.reset()
        assertNull(session.lookup(owner, wire))
    }

    @Test
    fun `reset during an in-flight sync prevents a late key save`() = runBlocking {
        val transport = BlockingTransport()
        val keyStore = MemoryKeyStore()
        val session = session(transport, keyStore = keyStore, password = "correct horse battery staple")
        val job = launch(Dispatchers.Default) { session.sync(owner) }
        transport.started.await()
        session.reset()
        transport.release.complete(Unit)
        job.join()
        assertTrue(keyStore.saved.isEmpty())
    }

    @Test
    fun `requestSync is single flight and does not block the caller`() = runBlocking {
        val transport = CountingBlockingTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val session = session(transport, keyStore = keyStore)

        session.requestSync(owner)
        withTimeout(5_000L) { transport.started.await() }
        session.requestSync(owner)
        assertEquals(1, transport.requests)

        transport.release.complete(Unit)
        session.flush(owner)
        assertEquals(1, transport.requests)
        assertNull(session.lookup(owner, wire))
    }

    @Test
    fun `requestSync swallows transport failures`() = runBlocking {
        val transport = FakeTransport()
        transport.responder = { throw FscpV2TransportException() }
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val session = session(transport, keyStore = keyStore)

        session.requestSync(owner)

        assertNull(session.lookup(owner, wire))
    }

    @Test
    fun `unchanged history revision does not reopen or merge the record`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        var served = record(listOf(entry("first")))
        transport.responder = { jsonRecordResponse(served) }
        var opens = 0
        val session = FscpV2HistoryBackupSession(
            transport = transport,
            getPassword = { null },
            getDeviceUuid = { device },
            keyStore = keyStore,
            getPrimaryKeyEpochId = { epoch },
            scope = kotlinx.coroutines.CoroutineScope(Dispatchers.Unconfined),
            now = { createdAt },
            nowMs = { 1_000L },
            flushDelayMs = 0L,
            cryptoDispatcher = Dispatchers.Unconfined,
            openRecord = { ownerUserUuid, record, keyMaterial ->
                opens += 1
                openHistoryBackupRecordWithKeyV2(ownerUserUuid, record, keyMaterial)
            },
        )

        session.sync(owner)
        assertEquals(1, opens)
        assertNotNull(session.lookup(owner, wire))

        // Same revision with a different payload: the cached open is reused, so the new entry
        // never enters the index and the record is not opened again.
        served = record(listOf(entry("second", wireTwo)))
        session.sync(owner)
        assertEquals(1, opens)
        assertNull(session.lookup(owner, wireTwo))
        assertEquals(2, transport.requests.count { it.method == BridgeHttpMethod.GET })

        // A newer revision is opened and indexed again.
        served = record(listOf(entry("first"), entry("second", wireTwo)), revision = 2L)
        session.sync(owner)
        assertEquals(2, opens)
        assertNotNull(session.lookup(owner, wireTwo))
    }

    @Test
    fun `unchanged revision still flushes pending entries`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val stored = record(listOf(entry("hello")))
        transport.responder = { request ->
            when (request.method) {
                BridgeHttpMethod.GET -> jsonRecordResponse(stored)
                else -> FscpV2HttpResponse(204, null)
            }
        }
        var deviceUuid = device
        var opens = 0
        val session = FscpV2HistoryBackupSession(
            transport = transport,
            getPassword = { null },
            getDeviceUuid = { deviceUuid },
            keyStore = keyStore,
            getPrimaryKeyEpochId = { epoch },
            scope = kotlinx.coroutines.CoroutineScope(Dispatchers.Unconfined),
            now = { createdAt },
            nowMs = { 1_000L },
            flushDelayMs = 0L,
            cryptoDispatcher = Dispatchers.Unconfined,
            openRecord = { ownerUserUuid, record, keyMaterial ->
                opens += 1
                openHistoryBackupRecordWithKeyV2(ownerUserUuid, record, keyMaterial)
            },
        )

        session.sync(owner)
        assertEquals(1, opens)

        deviceUuid = ""
        session.capture(owner, wireTwo, plaintextObj("queued"))
        assertEquals(0, transport.requests.count { it.method == BridgeHttpMethod.POST })

        deviceUuid = device
        session.sync(owner)

        assertEquals(1, opens)
        val post = transport.requests.single { it.method == BridgeHttpMethod.POST }
        val uploaded = parseHistoryBackupRecordV2(post.body as JsonObject)
        assertEquals(2L, uploaded.historyRevision)
        val opened = openHistoryBackupRecordWithKeyV2(owner, uploaded, material)
        assertTrue(opened.plaintext.entries.any { it.wireHashBase64Url == historyWireHashV2(wireTwo) })
    }

    @Test
    fun `reset clears the opened revision so the next sync reopens`() = runBlocking {
        val transport = FakeTransport()
        val keyStore = MemoryKeyStore().also { it.save(owner, material) }
        val stored = record(listOf(entry("hello")))
        transport.responder = { jsonRecordResponse(stored) }
        var opens = 0
        val session = FscpV2HistoryBackupSession(
            transport = transport,
            getPassword = { null },
            getDeviceUuid = { device },
            keyStore = keyStore,
            getPrimaryKeyEpochId = { epoch },
            scope = kotlinx.coroutines.CoroutineScope(Dispatchers.Unconfined),
            now = { createdAt },
            nowMs = { 1_000L },
            flushDelayMs = 0L,
            cryptoDispatcher = Dispatchers.Unconfined,
            openRecord = { ownerUserUuid, record, keyMaterial ->
                opens += 1
                openHistoryBackupRecordWithKeyV2(ownerUserUuid, record, keyMaterial)
            },
        )

        session.sync(owner)
        assertEquals(1, opens)
        session.sync(owner)
        assertEquals(1, opens)

        session.reset()
        session.sync(owner)

        assertEquals(2, opens)
        assertNotNull(session.lookup(owner, wire))
    }
}
