package social.flora.ffi

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.Paths
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiTransferMetadataDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeHandshake
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.ffi.contracts.BridgeSessionStatus
import social.flora.ffi.contracts.CommandResultDto
import social.flora.ffi.contracts.SessionStateDto

class FfiClientTest {
    private data class CommandCall(
        val kind: Int,
        val requestId: Long,
        val payload: ByteArray?,
    )

    private class FakeTransport : FfiTransport {
        var availableValue = true
        var subscribeResult = 77L
        var onCommand: (Int, Long, ByteArray?) -> Int = { _, _, _ -> FfiAbi.OK }
        val commands = ArrayList<CommandCall>()
        val cancelledIds = ArrayList<Long>()
        val subscribeMasks = ArrayList<Int>()
        val unsubscribeIds = ArrayList<Long>()
        private val pending = ArrayDeque<ByteArray>()

        override fun available(): Boolean = availableValue

        override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

        override fun subscribe(mask: Int): Long {
            subscribeMasks.add(mask)
            return subscribeResult
        }

        override fun unsubscribe(id: Long): Int {
            unsubscribeIds.add(id)
            return FfiAbi.OK
        }

        override fun pollEvents(capacity: Int, report: LongArray): ByteArray? =
            synchronized(pending) {
                val bytes = pending.removeFirstOrNull()
                if (bytes == null) {
                    report[0] = FfiAbi.OK.toLong()
                    report[1] = 0L
                    null
                } else {
                    report[0] = FfiAbi.OK.toLong()
                    report[1] = bytes.size.toLong()
                    bytes
                }
            }

        override fun command(kind: Int, requestId: Long, payload: ByteArray?): Int {
            synchronized(pending) {
                commands.add(CommandCall(kind, requestId, payload))
            }
            return onCommand(kind, requestId, payload)
        }

        override fun cancel(requestId: Long): Int {
            synchronized(pending) {
                cancelledIds.add(requestId)
            }
            return FfiAbi.OK
        }

        override fun configureStateStore(path: String): Int = FfiAbi.OK

        fun enqueueFrames(vararg frames: ByteArray) {
            val combined = encodeFrames(*frames)
            synchronized(pending) {
                pending.addLast(combined)
            }
        }

        fun wake() {
            FloraClientFfiNative.wakeHandler?.invoke()
        }
    }

    @Test
    fun `handshake emits ready and session state before matching completion`() {
        val transport = FakeTransport()
        val handshakeJson = readFixture("bridge_handshake.green.json")
        val sessionJson = readFixture("session_state.authenticated.green.json")
        val resultJson = readFixture("command_result.green.json")
        transport.onCommand = { kind, requestId, _ ->
            assertEquals(FfiAbi.COMMAND_BRIDGE_HANDSHAKE, kind)
            assertEquals(7L, requestId)
            transport.enqueueFrames(
                encodeFrame(FfiAbi.EVENT_BRIDGE_READY, handshakeJson),
                encodeFrame(FfiAbi.EVENT_SESSION_STATE, sessionJson),
                encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, resultJson),
            )
            transport.wake()
            FfiAbi.OK
        }

        val outcome = runHandshake(transport, requestId = 7)

        val ready = outcome as HandshakeOutcome.Ready
        assertEquals(
            BridgeHandshake(bridgeAbiVersion = 2L, uiBuildId = "ui-2026.11.26+build.1"),
            ready.handshake,
        )
        assertEquals(
            SessionStateDto(
                status = BridgeSessionStatus.Authenticated,
                expiresAtMs = 1764500000000L,
                requiresProfileCompletion = false,
                twoFactorEnabled = true,
                challengeError = null,
            ),
            ready.state,
        )

        val call = transport.commands.single()
        val rawPayload = String(requireNotNull(call.payload), Charsets.UTF_8)
        val payloadJson = Json.parseToJsonElement(rawPayload).jsonObject
        assertEquals(setOf("bridge_abi_version", "ui_build_id"), payloadJson.keys)
        assertEquals(2L, payloadJson.getValue("bridge_abi_version").jsonPrimitive.content.toLong())
        assertEquals("ui-2026.11.26+build.1", payloadJson.getValue("ui_build_id").jsonPrimitive.content)
        assertFalse("payload must use snake_case ABI keys", rawPayload.contains("bridgeAbiVersion"))
    }

    @Test
    fun `handshake reports a rejected completion`() {
        val transport = FakeTransport()
        transport.onCommand = { _, requestId, _ ->
            val result = CommandResultDto(
                requestId = requestId,
                status = BridgeCommandStatus.Rejected,
                errorCode = FfiAbi.UNSUPPORTED_ABI_VERSION,
                error = "bridge ABI mismatch",
            )
            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_COMMAND_COMPLETED,
                    Json.encodeToString(CommandResultDto.serializer(), result),
                ),
            )
            transport.wake()
            FfiAbi.OK
        }

        val outcome = runHandshake(transport, requestId = 1)

        assertEquals(
            HandshakeOutcome.Rejected(FfiAbi.UNSUPPORTED_ABI_VERSION, "bridge ABI mismatch"),
            outcome,
        )
    }

    @Test
    fun `handshake times out without a completion`() {
        val transport = FakeTransport()
        transport.onCommand = { _, _, _ -> FfiAbi.OK }

        val outcome = runHandshake(transport, requestId = 1, timeoutMs = 150)

        assertEquals(HandshakeOutcome.TimedOut, outcome)
    }

    @Test
    fun `handshake reports unavailable without the native library`() {
        val transport = FakeTransport().apply { availableValue = false }
        val client = FfiClient(transport)

        val outcome = runBlocking { client.handshake("ui-build") }

        assertEquals(HandshakeOutcome.Unavailable, outcome)
        assertTrue(transport.commands.isEmpty())
    }

    @Test
    fun `decodeEvent decodes the published fixtures`() {
        val client = FfiClient(FakeTransport())

        assertEquals(
            FfiEvent.BridgeReady(BridgeHandshake(2L, "ui-2026.11.26+build.1")),
            client.decodeEvent(
                FfiFrame(
                    kind = FfiAbi.EVENT_BRIDGE_READY,
                    generation = 0,
                    payloadVersion = 1,
                    payload = readFixture("bridge_handshake.green.json"),
                ),
            ),
        )
        assertEquals(
            FfiEvent.SessionState(
                SessionStateDto(
                    status = BridgeSessionStatus.Authenticated,
                    expiresAtMs = 1764500000000L,
                    requiresProfileCompletion = false,
                    twoFactorEnabled = true,
                    challengeError = null,
                ),
            ),
            client.decodeEvent(
                FfiFrame(
                    kind = FfiAbi.EVENT_SESSION_STATE,
                    generation = 0,
                    payloadVersion = 1,
                    payload = readFixture("session_state.authenticated.green.json"),
                ),
            ),
        )
        assertEquals(
            FfiEvent.CommandCompleted(
                CommandResultDto(
                    requestId = 7L,
                    status = BridgeCommandStatus.Ok,
                    errorCode = null,
                    error = null,
                ),
            ),
            client.decodeEvent(
                FfiFrame(
                    kind = FfiAbi.EVENT_COMMAND_COMPLETED,
                    generation = 0,
                    payloadVersion = 1,
                    payload = readFixture("command_result.green.json"),
                ),
            ),
        )
        assertEquals(
            FfiEvent.Unknown(kind = 99, payload = "raw"),
            client.decodeEvent(FfiFrame(kind = 99, generation = 0, payloadVersion = 1, payload = "raw")),
        )
    }

    @Test
    fun `events flow emits polled frames`() {
        val transport = FakeTransport()
        val client = FfiClient(transport)
        val firstFrame = CompletableDeferred<FfiFrame>()
        try {
            runBlocking {
                val collector = launch(start = CoroutineStart.UNDISPATCHED) {
                    firstFrame.complete(client.events().first())
                }
                assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
                transport.enqueueFrames(
                    encodeFrame(FfiAbi.EVENT_SESSION_STATE, "{}", generation = 12),
                )
                transport.wake()
                val frame = withTimeout(5_000) { firstFrame.await() }
                assertEquals(FfiAbi.EVENT_SESSION_STATE, frame.kind)
                assertEquals(12L, frame.generation)
                collector.cancel()
            }
        } finally {
            client.unsubscribe()
        }
    }

    @Test
    fun `unsubscribe by id stops only the matching subscription`() {
        val transport = FakeTransport()
        val client = FfiClient(transport)

        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        assertEquals(FfiAbi.INVALID_ARGUMENT, client.unsubscribe(78L))
        assertTrue(transport.unsubscribeIds.isEmpty())
        assertEquals(FfiAbi.OK, client.unsubscribe(77L))
        assertEquals(listOf(77L), transport.unsubscribeIds)
    }

    @Test
    fun `api request waits out backpressure and retries the same request id`() = runBlocking {
        val transport = FakeTransport()
        val client = FfiClient(transport)
        var attempts = 0
        transport.onCommand = { _, requestId, _ ->
            attempts += 1
            if (attempts < 3) {
                FfiAbi.BACKPRESSURE
            } else {
                val response = BridgeApiResponseDto(
                    body = "{\"ok\":true}",
                    headers = BridgeApiResponseHeadersDto(
                        cacheControl = null,
                        contentType = "application/json",
                        etag = null,
                        requestId = null,
                        retryAfter = null,
                    ),
                    requestId = requestId,
                    status = 200,
                )
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        Json.encodeToString(BridgeApiResponseDto.serializer(), response),
                    ),
                    encodeFrame(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        Json.encodeToString(
                            CommandResultDto.serializer(),
                            CommandResultDto(
                                requestId = requestId,
                                status = BridgeCommandStatus.Ok,
                                errorCode = null,
                                error = null,
                            ),
                        ),
                    ),
                )
                transport.wake()
                FfiAbi.OK
            }
        }
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            val outcome = client.apiRequest(
                BridgeApiRequestDto(
                    body = null,
                    method = BridgeHttpMethod.GET,
                    pathAndQuery = "/api/health",
                    requestId = 41L,
                ),
                timeoutMs = 5_000,
            )
            assertTrue(outcome is ApiOutcome.Completed)
            assertEquals(3, attempts)
            assertEquals(listOf(41L, 41L, 41L), transport.commands.map { it.requestId })
        } finally {
            client.unsubscribe()
        }
    }

    @Test
    fun `interleaved responses of parallel api requests are routed by request id`() = runBlocking {
        val transport = FakeTransport()
        val client = FfiClient(transport)
        val firstId = 911L
        val secondId = 912L
        val submitted = AtomicInteger(0)
        transport.onCommand = { _, _, _ ->
            if (submitted.incrementAndGet() == 2) {
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(secondId, "{\"slot\":\"second\"}"),
                    ),
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(firstId, "{\"slot\":\"first\"}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(secondId)),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(firstId)),
                )
                transport.wake()
            }
            FfiAbi.OK
        }
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            val first = async { client.apiRequest(apiRequestDto(firstId), timeoutMs = 5_000) }
            val second = async { client.apiRequest(apiRequestDto(secondId), timeoutMs = 5_000) }
            val firstCompleted = first.await() as ApiOutcome.Completed
            val secondCompleted = second.await() as ApiOutcome.Completed
            assertEquals(firstId, firstCompleted.response.requestId)
            assertEquals("{\"slot\":\"first\"}", firstCompleted.response.body)
            assertEquals(secondId, secondCompleted.response.requestId)
            assertEquals("{\"slot\":\"second\"}", secondCompleted.response.body)
        } finally {
            client.unsubscribe()
        }
    }

    @Test
    fun `typed event and command completed in one poll batch both reach the waiter`() = runBlocking {
        val transport = FakeTransport()
        val client = FfiClient(transport)
        val requestId = 921L
        transport.onCommand = { _, _, _ ->
            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_API_RESPONSE,
                    apiResponseJson(requestId, "{\"batch\":true}"),
                ),
                encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.wake()
            FfiAbi.OK
        }
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            val outcome = client.apiRequest(apiRequestDto(requestId), timeoutMs = 5_000)
            val completed = outcome as ApiOutcome.Completed
            assertEquals(requestId, completed.response.requestId)
            assertEquals("{\"batch\":true}", completed.response.body)
            assertEquals(1, transport.commands.size)
        } finally {
            client.unsubscribe()
        }
    }

    @Test
    fun `api download and upload retry on backpressure and complete`() = runBlocking {
        val metadata = BridgeApiTransferMetadataDto(
            contentLength = 12L,
            contentType = "application/octet-stream",
            fileName = "blob.bin",
        )
        val upload = BridgeApiUploadRequestDto(
            fileHandle = "upload-handle",
            metadata = metadata,
            method = BridgeHttpMethod.POST,
            pathAndQuery = "/api/files",
            requestId = 931L,
        )
        val download = BridgeApiDownloadRequestDto(
            fileHandle = "download-handle",
            metadata = metadata,
            method = BridgeHttpMethod.GET,
            pathAndQuery = "/api/files/1",
            requestId = 932L,
        )
        val calls: List<Triple<Int, Long, suspend (FfiClient) -> ApiOutcome>> = listOf(
            Triple(FfiAbi.COMMAND_API_UPLOAD, upload.requestId) { client ->
                client.apiUpload(upload, timeoutMs = 5_000)
            },
            Triple(FfiAbi.COMMAND_API_DOWNLOAD, download.requestId) { client ->
                client.apiDownload(download, timeoutMs = 5_000)
            },
        )
        for ((kind, expectedId, call) in calls) {
            val transport = FakeTransport()
            val client = FfiClient(transport)
            var attempts = 0
            transport.onCommand = { _, requestId, _ ->
                attempts += 1
                if (attempts < 3) {
                    FfiAbi.BACKPRESSURE
                } else {
                    transport.enqueueFrames(
                        encodeFrame(
                            FfiAbi.EVENT_API_RESPONSE,
                            apiResponseJson(requestId, "{\"ok\":true}"),
                        ),
                        encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                    )
                    transport.wake()
                    FfiAbi.OK
                }
            }
            assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
            try {
                val completed = call(client) as ApiOutcome.Completed
                assertEquals(expectedId, completed.response.requestId)
                assertEquals("{\"ok\":true}", completed.response.body)
            } finally {
                client.unsubscribe()
            }
            assertEquals(3, attempts)
            assertEquals(listOf(expectedId, expectedId, expectedId), transport.commands.map { it.requestId })
            assertEquals(listOf(kind, kind, kind), transport.commands.map { it.kind })
            assertTrue(transport.cancelledIds.isEmpty())
        }
    }

    @Test
    fun `timeout cancels the api command and reports timed out`() = runBlocking {
        val transport = FakeTransport()
        val client = FfiClient(transport)
        val requestId = 941L
        transport.onCommand = { _, _, _ -> FfiAbi.OK }
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            val outcome = client.apiRequest(apiRequestDto(requestId), timeoutMs = 100)
            assertEquals(ApiOutcome.TimedOut, outcome)
            assertEquals(listOf(requestId), transport.cancelledIds)
            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_API_RESPONSE,
                    apiResponseJson(requestId, "{\"late\":true}"),
                ),
                encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.wake()
            val nextId = 942L
            transport.onCommand = { _, id, _ ->
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(id, "{\"late\":false}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(id)),
                )
                transport.wake()
                FfiAbi.OK
            }
            val next = client.apiRequest(apiRequestDto(nextId), timeoutMs = 5_000)
            val completed = next as ApiOutcome.Completed
            assertEquals(nextId, completed.response.requestId)
            assertEquals("{\"late\":false}", completed.response.body)
        } finally {
            client.unsubscribe()
        }
    }

    private fun apiRequestDto(requestId: Long): BridgeApiRequestDto = BridgeApiRequestDto(
        body = null,
        method = BridgeHttpMethod.GET,
        pathAndQuery = "/api/health",
        requestId = requestId,
    )

    private fun apiResponseJson(requestId: Long, body: String?): String = Json.encodeToString(
        BridgeApiResponseDto.serializer(),
        BridgeApiResponseDto(
            body = body,
            headers = BridgeApiResponseHeadersDto(
                cacheControl = null,
                contentType = "application/json",
                etag = null,
                requestId = "req-$requestId",
                retryAfter = null,
            ),
            requestId = requestId,
            status = 200,
        ),
    )

    private fun completedJson(requestId: Long): String = Json.encodeToString(
        CommandResultDto.serializer(),
        CommandResultDto(
            requestId = requestId,
            status = BridgeCommandStatus.Ok,
            errorCode = null,
            error = null,
        ),
    )

    private fun runHandshake(
        transport: FakeTransport,
        uiBuildId: String = "ui-2026.11.26+build.1",
        requestId: Long = 1,
        timeoutMs: Long = 5_000,
    ): HandshakeOutcome {
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            return runBlocking {
                client.handshake(uiBuildId, requestId = requestId, timeoutMs = timeoutMs)
            }
        } finally {
            client.unsubscribe()
        }
    }

    private fun fixturesDir(): Path {
        val configured = System.getProperty("floraBridgeFixturesDir")
            ?: error("floraBridgeFixturesDir system property is not set")
        val directory = Paths.get(configured)
        check(Files.isDirectory(directory)) { "floraBridgeFixturesDir is not a directory: $configured" }
        return directory
    }

    private fun readFixture(name: String): String =
        String(Files.readAllBytes(fixturesDir().resolve(name)), Charsets.UTF_8)
}
