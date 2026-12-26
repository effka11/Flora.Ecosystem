package social.flora.ffi

import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.Paths
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiTransferMetadataDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.ffi.contracts.CommandResultDto
import social.flora.ffi.contracts.SessionAuthErrorCode
import social.flora.ffi.contracts.SessionAuthResultDto
import social.flora.ffi.contracts.SessionAuthStatus
import social.flora.ffi.contracts.SessionCompleteProfileRequest
import social.flora.ffi.contracts.SessionPasswordResetCompleteRequest
import social.flora.ffi.contracts.SessionPasswordResetStartRequest
import social.flora.ffi.contracts.SessionPasswordResetVerifyRequest
import social.flora.ffi.contracts.SessionRegisterCancelRequest
import social.flora.ffi.contracts.SessionRegisterRequest
import social.flora.ffi.contracts.SessionRegisterVerifyRequest
import social.flora.ffi.contracts.SessionSignInRequest
import social.flora.ffi.contracts.SessionTwoFactorCodeRequest
import social.flora.ffi.contracts.SessionTwoFactorPasswordRequest

class FfiClientCommandsTest {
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
        private val pending = ArrayDeque<ByteArray>()

        override fun available(): Boolean = availableValue

        override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

        override fun subscribe(mask: Int): Long = subscribeResult

        override fun unsubscribe(id: Long): Int = FfiAbi.OK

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
            cancelledIds.add(requestId)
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

    private fun encodeEvent(kind: Int, payload: String): ByteArray = encodeFrame(kind, payload)

    private fun sessionAuthJson(
        requestId: Long,
        status: SessionAuthStatus = SessionAuthStatus.Authenticated,
        errorCode: SessionAuthErrorCode? = null,
    ): String = Json.encodeToString(
        SessionAuthResultDto.serializer(),
        SessionAuthResultDto(errorCode = errorCode, requestId = requestId, status = status),
    )

    private fun completedJson(
        requestId: Long,
        status: BridgeCommandStatus = BridgeCommandStatus.Ok,
        errorCode: Int? = null,
        error: String? = null,
    ): String = Json.encodeToString(
        CommandResultDto.serializer(),
        CommandResultDto(requestId = requestId, status = status, errorCode = errorCode, error = error),
    )

    private fun apiResponseJson(requestId: Long, status: Int = 200, body: String? = null): String =
        Json.encodeToString(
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
                status = status,
            ),
        )

    private fun <T> assertPayload(
        call: CommandCall,
        serializer: KSerializer<T>,
        value: T,
    ) {
        val raw = String(requireNotNull(call.payload), Charsets.UTF_8)
        assertEquals(
            Json.parseToJsonElement(Json.encodeToString(serializer, value)),
            Json.parseToJsonElement(raw),
        )
    }

    private fun <T> runSubscribed(
        transport: FakeTransport,
        block: suspend (FfiClient) -> T,
    ): T {
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            return runBlocking { block(client) }
        } finally {
            client.unsubscribe()
        }
    }

    private fun fakeSessionCompletion(
        transport: FakeTransport,
        typedStatus: SessionAuthStatus = SessionAuthStatus.Authenticated,
        typedError: SessionAuthErrorCode? = null,
    ): FakeTransport = transport.apply {
        onCommand = { _, requestId, _ ->
            transport.enqueueFrames(
                encodeEvent(FfiAbi.EVENT_SESSION_STATE, "{\"status\":\"anonymous\",\"expiresAtMs\":null,\"requiresProfileCompletion\":null,\"twoFactorEnabled\":null,\"challengeError\":null}"),
                encodeEvent(
                    FfiAbi.EVENT_SESSION_AUTH,
                    sessionAuthJson(requestId, typedStatus, typedError),
                ),
                encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.wake()
            FfiAbi.OK
        }
    }

    @Test
    fun `signIn sends command 30 and returns the typed session auth result`() {
        val transport = FakeTransport()
        val request = SessionSignInRequest(identifier = "user@example.com", password = "secret")
        fakeSessionCompletion(transport)
        val outcome = runSubscribed(transport) { client ->
            client.signIn(request, requestId = 42)
        }
        assertEquals(
            SessionAuthOutcome.Completed(
                SessionAuthResultDto(
                    errorCode = null,
                    requestId = 42L,
                    status = SessionAuthStatus.Authenticated,
                ),
            ),
            outcome,
        )
        val call = transport.commands.single()
        assertEquals(FfiAbi.COMMAND_SESSION_SIGN_IN, call.kind)
        assertEquals(42L, call.requestId)
        assertPayload(call, SessionSignInRequest.serializer(), request)
    }

    @Test
    fun `every session command maps to its kind and payload`() {
        data class Case<T>(
            val kind: Int,
            val serializer: KSerializer<T>?,
            val request: T?,
            val call: suspend (FfiClient, Long) -> SessionAuthOutcome,
        )

        val cases = listOf(
            Case(
                FfiAbi.COMMAND_SESSION_SIGN_IN,
                SessionSignInRequest.serializer(),
                SessionSignInRequest("user@example.com", "secret"),
                { client, id -> client.signIn(SessionSignInRequest("user@example.com", "secret"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_TWO_FACTOR_PASSWORD,
                SessionTwoFactorPasswordRequest.serializer(),
                SessionTwoFactorPasswordRequest("secret"),
                { client, id -> client.twoFactorPassword(SessionTwoFactorPasswordRequest("secret"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_TWO_FACTOR_CODE,
                SessionTwoFactorCodeRequest.serializer(),
                SessionTwoFactorCodeRequest("123456"),
                { client, id -> client.twoFactorCode(SessionTwoFactorCodeRequest("123456"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_REGISTER,
                SessionRegisterRequest.serializer(),
                SessionRegisterRequest("new@example.com", "secret"),
                { client, id -> client.register(SessionRegisterRequest("new@example.com", "secret"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_REGISTER_VERIFY,
                SessionRegisterVerifyRequest.serializer(),
                SessionRegisterVerifyRequest("123456", "new@example.com"),
                { client, id -> client.registerVerify(SessionRegisterVerifyRequest("123456", "new@example.com"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_REGISTER_CANCEL,
                SessionRegisterCancelRequest.serializer(),
                SessionRegisterCancelRequest("new@example.com"),
                { client, id -> client.registerCancel(SessionRegisterCancelRequest("new@example.com"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_PASSWORD_RESET_START,
                SessionPasswordResetStartRequest.serializer(),
                SessionPasswordResetStartRequest("user@example.com"),
                { client, id -> client.passwordResetStart(SessionPasswordResetStartRequest("user@example.com"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_PASSWORD_RESET_VERIFY,
                SessionPasswordResetVerifyRequest.serializer(),
                SessionPasswordResetVerifyRequest("123456", "user@example.com"),
                { client, id -> client.passwordResetVerify(SessionPasswordResetVerifyRequest("123456", "user@example.com"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_PASSWORD_RESET_COMPLETE,
                SessionPasswordResetCompleteRequest.serializer(),
                SessionPasswordResetCompleteRequest("user@example.com", "new-secret"),
                { client, id -> client.passwordResetComplete(SessionPasswordResetCompleteRequest("user@example.com", "new-secret"), requestId = id) },
            ),
            Case(
                FfiAbi.COMMAND_SESSION_COMPLETE_PROFILE,
                SessionCompleteProfileRequest.serializer(),
                SessionCompleteProfileRequest("Flora User", "flora_user"),
                { client, id -> client.completeProfile(SessionCompleteProfileRequest("Flora User", "flora_user"), requestId = id) },
            ),
            Case<Unit>(
                FfiAbi.COMMAND_SESSION_REFRESH,
                serializer = null,
                request = null,
                call = { client, id -> client.refresh(requestId = id) },
            ),
        )

        for ((index, case) in cases.withIndex()) {
            val transport = FakeTransport()
            fakeSessionCompletion(transport, SessionAuthStatus.Completed)
            val requestId = 100L + index
            val outcome = runSubscribed(transport) { client -> case.call(client, requestId) }
            assertTrue("case $index must complete", outcome is SessionAuthOutcome.Completed)
            val call = transport.commands.single()
            assertEquals(case.kind, call.kind)
            assertEquals(requestId, call.requestId)
            if (case.request == null) {
                assertNull("refresh must carry no payload", call.payload)
            } else {
                @Suppress("UNCHECKED_CAST")
                assertPayload(call, case.serializer as KSerializer<Any>, case.request as Any)
            }
        }
    }

    @Test
    fun `typed rejected session auth is a completed command outcome`() {
        val transport = FakeTransport()
        fakeSessionCompletion(transport, SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCredentials)
        val outcome = runSubscribed(transport) { client ->
            client.signIn(SessionSignInRequest("user@example.com", "wrong"), requestId = 5)
        }
        val completed = outcome as SessionAuthOutcome.Completed
        assertEquals(SessionAuthStatus.Rejected, completed.result.status)
        assertEquals(SessionAuthErrorCode.InvalidCredentials, completed.result.errorCode)
    }

    @Test
    fun `command rejection and cancellation map to outcomes`() {
        val rejected = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(requestId, BridgeCommandStatus.Rejected, FfiAbi.HOST_ERROR, "host failed"),
                    ),
                )
                wake()
                FfiAbi.OK
            }
        }
        val rejectedOutcome = runSubscribed(rejected) { client ->
            client.refresh(requestId = 9)
        }
        assertEquals(SessionAuthOutcome.Rejected(FfiAbi.HOST_ERROR, "host failed"), rejectedOutcome)

        val cancelled = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(requestId, BridgeCommandStatus.Cancelled),
                    ),
                )
                wake()
                FfiAbi.OK
            }
        }
        val cancelledOutcome = runSubscribed(cancelled) { client ->
            client.refresh(requestId = 10)
        }
        assertEquals(SessionAuthOutcome.Cancelled, cancelledOutcome)
    }

    @Test
    fun `synchronous command refusal maps to rejected error code`() {
        val transport = FakeTransport().apply {
            onCommand = { _, _, _ -> FfiAbi.BACKPRESSURE }
        }
        val outcome = runSubscribed(transport) { client ->
            client.refresh(requestId = 11)
        }
        assertEquals(SessionAuthOutcome.Rejected(FfiAbi.BACKPRESSURE, null), outcome)
    }

    @Test
    fun `typed event for another request id is ignored`() {
        val transport = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_SESSION_AUTH,
                        sessionAuthJson(requestId + 1, SessionAuthStatus.Authenticated),
                    ),
                    encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                )
                wake()
                FfiAbi.OK
            }
        }
        val outcome = runSubscribed(transport) { client ->
            client.signIn(SessionSignInRequest("user@example.com", "secret"), requestId = 12)
        }
        assertEquals(
            SessionAuthOutcome.Rejected(null, "typed result missing before command.completed"),
            outcome,
        )
    }

    @Test
    fun `timeout cancels the in-flight request`() {
        val transport = FakeTransport()
        val outcome = runSubscribed(transport) { client ->
            client.refresh(requestId = 21, timeoutMs = 100)
        }
        assertEquals(SessionAuthOutcome.TimedOut, outcome)
        assertEquals(listOf(21L), transport.cancelledIds)
    }

    @Test
    fun `coroutine cancellation cancels the in-flight request and rethrows`() {
        val transport = FakeTransport()
        val submitted = CompletableDeferred<Long>()
        transport.onCommand = { _, requestId, _ ->
            submitted.complete(requestId)
            FfiAbi.OK
        }
        val client = FfiClient(transport)
        runBlocking {
            val job = launch(start = CoroutineStart.UNDISPATCHED) {
                client.refresh(requestId = 31, timeoutMs = 60_000)
            }
            val requestId = submitted.await()
            job.cancelAndJoin()
            assertTrue(job.isCancelled)
            assertEquals(listOf(31L), transport.cancelledIds)
            assertEquals(31L, requestId)
        }
    }

    @Test
    fun `unavailable transport refuses session and api commands`() {
        val transport = FakeTransport().apply { availableValue = false }
        val client = FfiClient(transport)
        runBlocking {
            assertEquals(SessionAuthOutcome.Unavailable, client.refresh(requestId = 1))
            val request = BridgeApiRequestDto(
                body = null,
                method = BridgeHttpMethod.GET,
                pathAndQuery = "/api/auth/me",
                requestId = 2,
            )
            assertEquals(ApiOutcome.Unavailable, client.apiRequest(request))
        }
        assertTrue(transport.commands.isEmpty())
    }

    @Test
    fun `apiRequest sends command 41 and correlates api response`() {
        val transport = FakeTransport()
        val request = BridgeApiRequestDto(
            body = "{\"x\":1}",
            method = BridgeHttpMethod.POST,
            pathAndQuery = "/api/feed",
            requestId = 501,
        )
        transport.onCommand = { _, requestId, _ ->
            transport.enqueueFrames(
                encodeEvent(FfiAbi.EVENT_API_RESPONSE, apiResponseJson(requestId, 201, "{\"ok\":true}")),
                encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.wake()
            FfiAbi.OK
        }
        val outcome = runSubscribed(transport) { client -> client.apiRequest(request) }
        val completed = outcome as ApiOutcome.Completed
        assertEquals(501L, completed.response.requestId)
        assertEquals(201, completed.response.status)
        assertEquals("{\"ok\":true}", completed.response.body)
        val call = transport.commands.single()
        assertEquals(FfiAbi.COMMAND_API_REQUEST, call.kind)
        assertEquals(501L, call.requestId)
        assertPayload(call, BridgeApiRequestDto.serializer(), request)
    }

    @Test
    fun `api upload and download use command kinds 42 and 43`() {
        val metadata = BridgeApiTransferMetadataDto(
            contentLength = 12L,
            contentType = "application/octet-stream",
            fileName = "voice.bin",
        )
        val upload = BridgeApiUploadRequestDto(
            fileHandle = "handle-upload",
            metadata = metadata,
            method = BridgeHttpMethod.POST,
            pathAndQuery = "/api/files",
            requestId = 601,
        )
        val download = BridgeApiDownloadRequestDto(
            fileHandle = "handle-download",
            metadata = metadata,
            method = BridgeHttpMethod.GET,
            pathAndQuery = "/api/files/1",
            requestId = 602,
        )
        val calls: List<Triple<Int, Long, suspend (FfiClient) -> ApiOutcome>> = listOf(
            Triple(FfiAbi.COMMAND_API_UPLOAD, 601L) { client -> client.apiUpload(upload) },
            Triple(FfiAbi.COMMAND_API_DOWNLOAD, 602L) { client -> client.apiDownload(download) },
        )
        for ((kind, requestId, call) in calls) {
            val transport = FakeTransport()
            transport.onCommand = { _, requestedId, _ ->
                transport.enqueueFrames(
                    encodeEvent(FfiAbi.EVENT_API_RESPONSE, apiResponseJson(requestedId, 200, null)),
                    encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestedId)),
                )
                transport.wake()
                FfiAbi.OK
            }
            val outcome = runSubscribed(transport) { client -> call(client) }
            val completed = outcome as ApiOutcome.Completed
            assertNull(completed.response.body)
            val recorded = transport.commands.single()
            assertEquals(kind, recorded.kind)
            assertEquals(requestId, recorded.requestId)
            if (kind == FfiAbi.COMMAND_API_UPLOAD) {
                assertPayload(recorded, BridgeApiUploadRequestDto.serializer(), upload)
            } else {
                assertPayload(recorded, BridgeApiDownloadRequestDto.serializer(), download)
            }
        }
    }

    @Test
    fun `api rejection reports the host error code`() {
        val transport = FakeTransport().apply {
            onCommand = { _, requestId, _ ->
                enqueueFrames(
                    encodeEvent(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(requestId, BridgeCommandStatus.Rejected, FfiAbi.HOST_ERROR, "api failed"),
                    ),
                )
                wake()
                FfiAbi.OK
            }
        }
        val request = BridgeApiRequestDto(
            body = null,
            method = BridgeHttpMethod.GET,
            pathAndQuery = "/api/auth/me",
            requestId = 701,
        )
        val outcome = runSubscribed(transport) { client -> client.apiRequest(request) }
        assertEquals(ApiOutcome.Rejected(FfiAbi.HOST_ERROR, "api failed"), outcome)
    }

    @Test
    fun `replayed request id returns the replayed typed response`() {
        val transport = FakeTransport()
        val request = BridgeApiRequestDto(
            body = null,
            method = BridgeHttpMethod.GET,
            pathAndQuery = "/api/auth/me",
            requestId = 801,
        )
        transport.onCommand = { _, requestId, _ ->
            transport.enqueueFrames(
                encodeEvent(FfiAbi.EVENT_API_RESPONSE, apiResponseJson(requestId, 200, "{\"id\":1}")),
                encodeEvent(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
            )
            transport.wake()
            FfiAbi.OK
        }
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            runBlocking {
                val first = client.apiRequest(request)
                val second = client.apiRequest(request)
                assertTrue(first is ApiOutcome.Completed)
                assertEquals(first, second)
            }
        } finally {
            client.unsubscribe()
        }
        assertEquals(2, transport.commands.size)
    }

    @Test
    fun `decodeEvent decodes session auth and api response fixtures`() {
        val client = FfiClient(FakeTransport())
        val authFrame = FfiFrame(
            kind = FfiAbi.EVENT_SESSION_AUTH,
            generation = 0,
            payloadVersion = 1,
            payload = readFixture("session_auth_result.authenticated.green.json"),
        )
        val authEvent = client.decodeEvent(authFrame)
        val auth = authEvent as FfiEvent.SessionAuth
        assertEquals(601L, auth.result.requestId)
        assertEquals(SessionAuthStatus.Authenticated, auth.result.status)
        assertNull(auth.result.errorCode)

        val responseFrame = FfiFrame(
            kind = FfiAbi.EVENT_API_RESPONSE,
            generation = 0,
            payloadVersion = 1,
            payload = readFixture("bridge_api_response.green.json"),
        )
        val responseEvent = client.decodeEvent(responseFrame)
        val response = responseEvent as FfiEvent.ApiResponse
        assertEquals(501L, response.response.requestId)
        assertEquals(200, response.response.status)
        assertEquals("application/json", response.response.headers.contentType)
        assertEquals("no-store", response.response.headers.cacheControl)
        assertEquals("req-42", response.response.headers.requestId)
        assertNull(response.response.headers.etag)
        assertNull(response.response.headers.retryAfter)
        assertEquals(
            "{\"userUuid\":\"3f1a2b3c-4d5e-4f60-8a1b-2c3d4e5f6a7b\"}",
            response.response.body,
        )
    }

    @Test
    fun `nextRequestId is unique and skips the handshake default`() {
        val client = FfiClient(FakeTransport())
        val first = client.nextRequestId()
        val second = client.nextRequestId()
        assertNotEquals(first, second)
        assertTrue(first > 1L)
        assertTrue(second > first)
    }

    @Test
    fun `cancellation exception is not swallowed`() {
        val transport = FakeTransport()
        val submitted = CompletableDeferred<Long>()
        transport.onCommand = { _, requestId, _ ->
            submitted.complete(requestId)
            FfiAbi.OK
        }
        val client = FfiClient(transport)
        var error: Throwable? = null
        runBlocking {
            val job = launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    client.apiRequest(
                        BridgeApiRequestDto(
                            body = null,
                            method = BridgeHttpMethod.GET,
                            pathAndQuery = "/api/auth/me",
                            requestId = 901,
                        ),
                    )
                } catch (caught: CancellationException) {
                    error = caught
                    throw caught
                }
            }
            submitted.await()
            job.cancelAndJoin()
        }
        assertTrue(error is CancellationException)
        assertEquals(listOf(901L), transport.cancelledIds)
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
