package social.flora.ffi

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.ffi.contracts.CommandResultDto

class FloraApiClientTest {
    @Serializable
    private data class MeDto(val username: String)

    private data class MethodCase(
        val method: BridgeHttpMethod,
        val path: String,
        val call: suspend (String, JsonObject?) -> ApiResult,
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

    private fun apiResponseJson(
        requestId: Long,
        status: Int = 200,
        body: String? = null,
        contentType: String? = "application/json",
    ): String = Json.encodeToString(
        BridgeApiResponseDto.serializer(),
        BridgeApiResponseDto(
            body = body,
            headers = BridgeApiResponseHeadersDto(
                cacheControl = null,
                contentType = contentType,
                etag = null,
                requestId = "req-$requestId",
                retryAfter = null,
            ),
            requestId = requestId,
            status = status,
        ),
    )

    private fun respondWith(
        transport: FloraTestTransport,
        status: Int = 200,
        body: String? = null,
    ) {
        transport.onCommand = { _, requestId, _ ->
            transport.enqueueFrames(
                encodeFrame(
                    FfiAbi.EVENT_API_RESPONSE,
                    apiResponseJson(requestId, status, body),
                ),
                encodeFrame(
                    FfiAbi.EVENT_COMMAND_COMPLETED,
                    completedJson(requestId),
                ),
            )
            transport.wake()
            FfiAbi.OK
        }
    }

    private fun runClient(block: suspend (FfiClient, FloraTestTransport) -> Unit) {
        val transport = FloraTestTransport()
        val client = FfiClient(transport)
        assertEquals(77L, client.subscribe(FfiAbi.ALL_EVENTS_MASK))
        try {
            runBlocking { block(client, transport) }
        } finally {
            client.unsubscribe()
        }
    }

    @Test
    fun `get parses json response with status headers and body`() = runClient { client, transport ->
        respondWith(transport, 200, "{\"username\":\"alice\"}")
        val api = FloraApiClient(client)
        val result = api.get("/api/auth/me")
        val response = result as ApiResult.Response
        assertEquals(200, response.status)
        assertTrue(response.isSuccess)
        assertNull(response.error)
        assertEquals("application/json", response.headers.contentType)
        assertEquals("alice", response.body?.jsonObject?.get("username")?.jsonPrimitive?.content)
        assertEquals("{\"username\":\"alice\"}", response.rawBody)

        val call = transport.commands.single()
        assertEquals(FfiAbi.COMMAND_API_REQUEST, call.kind)
        val dto = Json.decodeFromString(
            BridgeApiRequestDto.serializer(),
            String(requireNotNull(call.payload), Charsets.UTF_8),
        )
        assertEquals(BridgeHttpMethod.GET, dto.method)
        assertEquals("/api/auth/me", dto.pathAndQuery)
        assertNull(dto.body)
        assertEquals(call.requestId, dto.requestId)
    }

    @Test
    fun `post put patch and delete encode json bodies and methods`() = runClient { client, transport ->
        val body = buildJsonObject { put("title", "hello") }
        val api = FloraApiClient(client)
        val cases = listOf(
            MethodCase(BridgeHttpMethod.POST, "/api/post?x=1") { path, payload ->
                api.post(path, payload)
            },
            MethodCase(BridgeHttpMethod.PUT, "/api/put?x=1") { path, payload ->
                api.put(path, payload)
            },
            MethodCase(BridgeHttpMethod.PATCH, "/api/patch?x=1") { path, payload ->
                api.patch(path, payload)
            },
            MethodCase(BridgeHttpMethod.DELETE, "/api/delete?x=1") { path, payload ->
                api.delete(path, payload)
            },
        )
        for (case in cases) {
            transport.commands.clear()
            respondWith(transport, 200, "{}")
            val method = case.method
            val path = case.path
            val result = case.call(path, body)
            assertTrue("$method should succeed", result.isSuccess)
            val recorded = transport.commands.single()
            val dto = Json.decodeFromString(
                BridgeApiRequestDto.serializer(),
                String(requireNotNull(recorded.payload), Charsets.UTF_8),
            )
            assertEquals(method, dto.method)
            assertEquals(path, dto.pathAndQuery)
            val sent = Json.parseToJsonElement(requireNotNull(dto.body)).jsonObject
            assertEquals("hello", sent.getValue("title").jsonPrimitive.content)
        }
    }

    @Test
    fun `non 2xx responses keep status body and expose HTTP error`() = runClient { client, transport ->
        respondWith(transport, 401, "{\"error\":\"unauthorized\"}")
        val api = FloraApiClient(client)
        val response = api.get("/api/auth/me") as ApiResult.Response
        assertEquals(401, response.status)
        assertFalse(response.isSuccess)
        assertEquals(ApiErrorKind.HTTP, response.error?.kind)
        assertEquals(401, response.error?.status)
        assertFalse(response.parseFailed)
        assertEquals(
            "unauthorized",
            response.body?.jsonObject?.get("error")?.jsonPrimitive?.content,
        )
    }

    @Test
    fun `invalid json body is an explicit parse failure`() = runClient { client, transport ->
        respondWith(transport, 200, "{\"broken\":")
        val api = FloraApiClient(client)
        val response = api.get("/api/feed") as ApiResult.Response
        assertEquals(200, response.status)
        assertTrue(response.parseFailed)
        assertNull(response.body)
        assertEquals("{\"broken\":", response.rawBody)
        assertFalse(response.isSuccess)
        assertEquals(ApiErrorKind.INVALID_RESPONSE, response.error?.kind)
    }

    @Test
    fun `empty body response succeeds without parse failure`() = runClient { client, transport ->
        respondWith(transport, 204, null)
        val api = FloraApiClient(client)
        val response = api.delete("/api/feed/1") as ApiResult.Response
        assertEquals(204, response.status)
        assertTrue(response.isSuccess)
        assertNull(response.body)
        assertNull(response.rawBody)
        assertFalse(response.parseFailed)
        assertNull(response.error)
    }

    @Test
    fun `invalid paths are rejected before any command`() = runClient { client, transport ->
        val api = FloraApiClient(client)
        val invalid = listOf(
            "",
            "api/auth/me",
            "//evil.example/api",
            "https://evil.example/api",
            "/api/../secret",
            "/api/./me",
            "/api//me",
            "/api/me x",
            "/api/me\tx",
            "/api\\me",
            "/api/me#frag",
            "/api/me://x",
            "/" + "a".repeat(FloraApiPath.MAX_LENGTH + 1),
            "/api/me\u0000",
        )
        for (path in invalid) {
            val result = api.get(path)
            val failure = result as ApiResult.Failure
            assertEquals("path=$path", ApiErrorKind.INVALID_REQUEST, failure.error.kind)
            assertFalse(result.isSuccess)
        }
        assertTrue(transport.commands.isEmpty())
        assertTrue(FloraApiPath.isValid("/api/feed?take=30&skip=0"))
        assertTrue(FloraApiPath.isValid("/api/music/genres/rock"))
    }

    @Test
    fun `oversized request body is rejected before any command`() = runClient { client, transport ->
        val api = FloraApiClient(client)
        val body = JsonPrimitive("a".repeat(FloraApiClient.MAX_BODY_CODE_POINTS + 1))
        val result = api.post("/api/feed", body)
        assertEquals(ApiErrorKind.OVERSIZED, (result as ApiResult.Failure).error.kind)
        assertTrue(transport.commands.isEmpty())
    }

    @Test
    fun `command timeout maps to timeout error`() = runClient { client, transport ->
        transport.onCommand = { _, _, _ -> FfiAbi.OK }
        val api = FloraApiClient(client, timeoutMs = 50L)
        val result = api.get("/api/feed")
        assertEquals(ApiErrorKind.TIMEOUT, (result as ApiResult.Failure).error.kind)
        val recorded = transport.commands.single()
        assertEquals(listOf(recorded.requestId), transport.cancelledIds)
    }

    @Test
    fun `rejections map host failure to network and payload limit to oversized`() =
        runClient { client, transport ->
            val api = FloraApiClient(client)
            transport.onCommand = { _, requestId, _ ->
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(requestId, BridgeCommandStatus.Rejected, FfiAbi.HOST_ERROR, "host failed"),
                    ),
                )
                transport.wake()
                FfiAbi.OK
            }
            val network = api.get("/api/feed") as ApiResult.Failure
            assertEquals(ApiErrorKind.NETWORK, network.error.kind)
            assertEquals(FfiAbi.HOST_ERROR, network.error.errorCode)

            transport.onCommand = { _, requestId, _ ->
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(
                            requestId,
                            BridgeCommandStatus.Rejected,
                            FfiAbi.PAYLOAD_TOO_LARGE,
                            "too large",
                        ),
                    ),
                )
                transport.wake()
                FfiAbi.OK
            }
            val oversized = api.get("/api/feed") as ApiResult.Failure
            assertEquals(ApiErrorKind.OVERSIZED, oversized.error.kind)
            assertEquals(FfiAbi.PAYLOAD_TOO_LARGE, oversized.error.errorCode)

            transport.onCommand = { _, requestId, _ ->
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_COMMAND_COMPLETED,
                        completedJson(
                            requestId,
                            BridgeCommandStatus.Rejected,
                            FfiAbi.INVALID_ARGUMENT,
                            "bad argument",
                        ),
                    ),
                )
                transport.wake()
                FfiAbi.OK
            }
            val rejected = api.get("/api/feed") as ApiResult.Failure
            assertEquals(ApiErrorKind.REJECTED, rejected.error.kind)
            assertEquals(FfiAbi.INVALID_ARGUMENT, rejected.error.errorCode)
        }

    @Test
    fun `unavailable transport maps to unavailable`() = runClient { client, transport ->
        transport.availableValue = false
        val api = FloraApiClient(client)
        val result = api.get("/api/feed")
        assertEquals(ApiErrorKind.UNAVAILABLE, (result as ApiResult.Failure).error.kind)
        assertTrue(transport.commands.isEmpty())
    }

    @Test
    fun `typed getJson decodes body and reports closed failures`() = runClient { client, transport ->
        val api = FloraApiClient(client)
        respondWith(transport, 200, "{\"username\":\"alice\"}")
        val success = api.getJson<MeDto>("/api/auth/me")
        val value = success as ApiJsonResult.Success
        assertEquals(MeDto("alice"), value.value)
        assertEquals(200, value.status)

        respondWith(transport, 500, "{\"username\":\"alice\"}")
        val httpFailure = api.getJson<MeDto>("/api/auth/me") as ApiJsonResult.Failure
        assertEquals(ApiErrorKind.HTTP, httpFailure.error.kind)
        assertEquals(500, httpFailure.status)

        respondWith(transport, 200, "{\"wrong\":1}")
        val shapeFailure = api.getJson<MeDto>("/api/auth/me") as ApiJsonResult.Failure
        assertEquals(ApiErrorKind.INVALID_RESPONSE, shapeFailure.error.kind)

        respondWith(transport, 201, "{\"username\":\"bob\"}")
        val post = api.postJson<MeDto>("/api/auth/me", buildJsonObject { put("x", 1) })
        assertEquals(MeDto("bob"), (post as ApiJsonResult.Success).value)

        respondWith(transport, 200, "{\"username\":\"carol\"}")
        val patch = api.patchJson<MeDto>("/api/auth/me", buildJsonObject { put("x", 2) })
        assertEquals(MeDto("carol"), (patch as ApiJsonResult.Success).value)
    }

    private fun respondRejected(
        transport: FloraTestTransport,
        requestId: Long,
        errorCode: Int,
    ) {
        transport.enqueueFrames(
            encodeFrame(
                FfiAbi.EVENT_COMMAND_COMPLETED,
                completedJson(requestId, BridgeCommandStatus.Rejected, errorCode, "rejected"),
            ),
        )
        transport.wake()
    }

    private class TestDownloadSandbox(private val root: File) : ApiDownloadSandbox, ApiUploadSandbox {
        val files = LinkedHashMap<String, File>()
        val unregistered = ArrayList<String>()
        var lastFile: File? = null
        var refuseRegister = false

        override fun register(name: String): String? {
            if (refuseRegister) return null
            val handle = "handle:$name"
            val file = File(root, name)
            files[handle] = file
            lastFile = file
            return handle
        }

        override fun resolve(handle: String): File? = files[handle]

        override fun unregister(handle: String) {
            unregistered += handle
            files.remove(handle)
        }
    }

    private suspend fun <T> withTempDir(block: suspend (File) -> T): T {
        val dir = Files.createTempDirectory("flora-api-download-test").toFile()
        try {
            return block(dir)
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `getOrDownload streams an oversized response through api download and parses the file`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, downloadSandbox = sandbox)
                val wire = "fscp2:" + "A".repeat(299_994)
                val body = "{\"items\":[{\"messageUuid\":\"m1\",\"encryptedPayload\":\"$wire\"}]}"
                transport.onCommand = { kind, requestId, payload ->
                    when (kind) {
                        FfiAbi.COMMAND_API_REQUEST -> respondRejected(
                            transport,
                            requestId,
                            FfiAbi.PAYLOAD_TOO_LARGE,
                        )
                        FfiAbi.COMMAND_API_DOWNLOAD -> {
                            val dto = Json.decodeFromString(
                                BridgeApiDownloadRequestDto.serializer(),
                                String(requireNotNull(payload), Charsets.UTF_8),
                            )
                            requireNotNull(sandbox.files[dto.fileHandle]).writeText(body)
                            transport.enqueueFrames(
                                encodeFrame(
                                    FfiAbi.EVENT_API_RESPONSE,
                                    apiResponseJson(requestId, 200, body = null),
                                ),
                                encodeFrame(
                                    FfiAbi.EVENT_COMMAND_COMPLETED,
                                    completedJson(requestId),
                                ),
                            )
                            transport.wake()
                        }
                        else -> error("unexpected command kind $kind")
                    }
                    FfiAbi.OK
                }
                val path = "/api/messaging/conversations/c1/messages?take=1"
                val response = api.getOrDownload(path) as ApiResult.Response
                assertEquals(200, response.status)
                assertTrue(response.isSuccess)
                assertEquals("application/json", response.headers.contentType)
                assertEquals(body, response.rawBody)

                assertEquals(2, transport.commands.size)
                assertEquals(FfiAbi.COMMAND_API_REQUEST, transport.commands[0].kind)
                val download = transport.commands[1]
                assertEquals(FfiAbi.COMMAND_API_DOWNLOAD, download.kind)
                val dto = Json.decodeFromString(
                    BridgeApiDownloadRequestDto.serializer(),
                    String(requireNotNull(download.payload), Charsets.UTF_8),
                )
                assertEquals(BridgeHttpMethod.GET, dto.method)
                assertEquals(path, dto.pathAndQuery)
                assertEquals("application/json", dto.metadata.contentType)
                assertEquals(download.requestId, dto.requestId)
                assertEquals(listOf(dto.fileHandle), sandbox.unregistered)
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `downloaded response above the body bound fails oversized and releases the file`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(
                    client,
                    downloadSandbox = sandbox,
                    maxDownloadedBodyBytes = 32L,
                )
                transport.onCommand = { kind, requestId, payload ->
                    if (kind == FfiAbi.COMMAND_API_DOWNLOAD) {
                        val dto = Json.decodeFromString(
                            BridgeApiDownloadRequestDto.serializer(),
                            String(requireNotNull(payload), Charsets.UTF_8),
                        )
                        requireNotNull(sandbox.files[dto.fileHandle]).writeText("x".repeat(64))
                        transport.enqueueFrames(
                            encodeFrame(
                                FfiAbi.EVENT_API_RESPONSE,
                                apiResponseJson(requestId, 200, body = null),
                            ),
                            encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                        )
                        transport.wake()
                    }
                    FfiAbi.OK
                }
                val result = api.getDownloaded("/api/messaging/x") as ApiResult.Failure
                assertEquals(ApiErrorKind.OVERSIZED, result.error.kind)
                assertEquals(1, sandbox.unregistered.size)
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `downloaded non 2xx response keeps status and parsed error body`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, downloadSandbox = sandbox)
                transport.onCommand = { kind, requestId, payload ->
                    if (kind == FfiAbi.COMMAND_API_DOWNLOAD) {
                        val dto = Json.decodeFromString(
                            BridgeApiDownloadRequestDto.serializer(),
                            String(requireNotNull(payload), Charsets.UTF_8),
                        )
                        requireNotNull(sandbox.files[dto.fileHandle])
                            .writeText("{\"error\":\"forbidden\"}")
                        transport.enqueueFrames(
                            encodeFrame(
                                FfiAbi.EVENT_API_RESPONSE,
                                apiResponseJson(requestId, 403, body = null),
                            ),
                            encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                        )
                        transport.wake()
                    }
                    FfiAbi.OK
                }
                val response = api.getDownloaded("/api/messaging/x") as ApiResult.Response
                assertEquals(403, response.status)
                assertFalse(response.isSuccess)
                assertEquals(ApiErrorKind.HTTP, response.error?.kind)
                assertEquals(
                    "forbidden",
                    response.body?.jsonObject?.get("error")?.jsonPrimitive?.content,
                )
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `getOrDownload keeps the original oversized failure without a usable sandbox`() =
        runClient { client, transport ->
            transport.onCommand = { _, requestId, _ ->
                respondRejected(transport, requestId, FfiAbi.PAYLOAD_TOO_LARGE)
                FfiAbi.OK
            }
            val withoutSandbox = FloraApiClient(client)
            val direct = withoutSandbox.getOrDownload("/api/feed") as ApiResult.Failure
            assertEquals(ApiErrorKind.OVERSIZED, direct.error.kind)
            assertEquals(1, transport.commands.size)

            withTempDir { dir ->
                val refused = TestDownloadSandbox(dir).apply { refuseRegister = true }
                val api = FloraApiClient(client, downloadSandbox = refused)
                transport.commands.clear()
                val result = api.getOrDownload("/api/feed") as ApiResult.Failure
                assertEquals(ApiErrorKind.OVERSIZED, result.error.kind)
                assertEquals(1, transport.commands.size)
                assertTrue(refused.unregistered.isEmpty())
            }
        }

    @Test
    fun `getDownloaded rejects invalid paths and a completed download without a file`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, downloadSandbox = sandbox)
                val invalid = api.getDownloaded("api/../feed") as ApiResult.Failure
                assertEquals(ApiErrorKind.INVALID_REQUEST, invalid.error.kind)
                assertTrue(transport.commands.isEmpty())

                transport.onCommand = { kind, requestId, _ ->
                    if (kind == FfiAbi.COMMAND_API_DOWNLOAD) {
                        transport.enqueueFrames(
                            encodeFrame(
                                FfiAbi.EVENT_API_RESPONSE,
                                apiResponseJson(requestId, 200, body = null),
                            ),
                            encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                        )
                        transport.wake()
                    }
                    FfiAbi.OK
                }
                val missing = api.getDownloaded("/api/feed") as ApiResult.Failure
                assertEquals(ApiErrorKind.INVALID_RESPONSE, missing.error.kind)
                assertEquals(200, missing.error.status)
                assertEquals(1, sandbox.unregistered.size)
            }
        }

    @Test
    fun `postOrUpload sends an oversized body through api upload and maps the response`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                val body = buildJsonObject { put("payload", "x".repeat(300_000)) }
                val expected = Json.encodeToString(JsonElement.serializer(), body)
                var uploadedBytes: String? = null
                var uploadedHandle: String? = null
                transport.onCommand = { kind, requestId, payload ->
                    assertEquals(FfiAbi.COMMAND_API_UPLOAD, kind)
                    val dto = Json.decodeFromString(
                        BridgeApiUploadRequestDto.serializer(),
                        String(requireNotNull(payload), Charsets.UTF_8),
                    )
                    uploadedHandle = dto.fileHandle
                    uploadedBytes = requireNotNull(sandbox.files[dto.fileHandle]).readText()
                    assertEquals(BridgeHttpMethod.POST, dto.method)
                    assertEquals("/api/messaging/conversations/c1/messages", dto.pathAndQuery)
                    assertEquals("application/json", dto.metadata.contentType)
                    assertEquals(expected.length.toLong(), dto.metadata.contentLength)
                    assertEquals(requestId, dto.requestId)
                    transport.enqueueFrames(
                        encodeFrame(
                            FfiAbi.EVENT_API_RESPONSE,
                            apiResponseJson(requestId, 201, body = null),
                        ),
                        encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                    )
                    transport.wake()
                    FfiAbi.OK
                }
                val response = api.postOrUpload(
                    "/api/messaging/conversations/c1/messages",
                    body,
                ) as ApiResult.Response
                assertEquals(201, response.status)
                assertTrue(response.isSuccess)
                assertNull(response.rawBody)
                assertNull(response.body)
                assertEquals(
                    listOf(FfiAbi.COMMAND_API_UPLOAD),
                    transport.commands.map { it.kind },
                )
                assertEquals(expected, uploadedBytes)
                assertEquals(listOf(uploadedHandle), sandbox.unregistered)
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `postOrUpload keeps api request for a body within the payload limit`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                respondWith(transport, 201, "{\"messageUuid\":\"m1\"}")
                val response = api.postOrUpload(
                    "/api/messaging/conversations/c1/messages",
                    buildJsonObject { put("x", 1) },
                ) as ApiResult.Response
                assertEquals(201, response.status)
                assertEquals(
                    "m1",
                    response.body?.jsonObject?.get("messageUuid")?.jsonPrimitive?.content,
                )
                assertEquals(
                    listOf(FfiAbi.COMMAND_API_REQUEST),
                    transport.commands.map { it.kind },
                )
                assertTrue(sandbox.unregistered.isEmpty())
            }
        }

    @Test
    fun `postOrUpload keeps the original oversized failure without a usable upload sandbox`() =
        runClient { client, transport ->
            val body = buildJsonObject { put("payload", "x".repeat(300_000)) }
            val withoutSandbox = FloraApiClient(client)
            val direct = withoutSandbox.postOrUpload(
                "/api/messaging/conversations/c1/messages",
                body,
            ) as ApiResult.Failure
            assertEquals(ApiErrorKind.OVERSIZED, direct.error.kind)
            assertTrue(transport.commands.isEmpty())

            withTempDir { dir ->
                val refused = TestDownloadSandbox(dir).apply { refuseRegister = true }
                val api = FloraApiClient(client, uploadSandbox = refused)
                val result = api.postOrUpload(
                    "/api/messaging/conversations/c1/messages",
                    body,
                ) as ApiResult.Failure
                assertEquals(ApiErrorKind.OVERSIZED, result.error.kind)
                assertTrue(transport.commands.isEmpty())
                assertTrue(refused.unregistered.isEmpty())
            }
        }

    @Test
    fun `uploadBody maps a host rejection and releases the sandbox file`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                transport.onCommand = { kind, requestId, _ ->
                    assertEquals(FfiAbi.COMMAND_API_UPLOAD, kind)
                    respondRejected(transport, requestId, FfiAbi.HOST_ERROR)
                    FfiAbi.OK
                }
                val result = api.uploadBody(
                    BridgeHttpMethod.POST,
                    "/api/messaging/conversations/c1/messages",
                    buildJsonObject { put("payload", "x".repeat(300_000)) },
                ) as ApiResult.Failure
                assertEquals(ApiErrorKind.NETWORK, result.error.kind)
                assertEquals(FfiAbi.HOST_ERROR, result.error.errorCode)
                assertEquals(1, sandbox.unregistered.size)
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `uploadBody keeps a non 2xx status without a response body`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                transport.onCommand = { kind, requestId, _ ->
                    assertEquals(FfiAbi.COMMAND_API_UPLOAD, kind)
                    transport.enqueueFrames(
                        encodeFrame(
                            FfiAbi.EVENT_API_RESPONSE,
                            apiResponseJson(requestId, 403, body = null),
                        ),
                        encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                    )
                    transport.wake()
                    FfiAbi.OK
                }
                val response = api.uploadBody(
                    BridgeHttpMethod.POST,
                    "/api/messaging/conversations/c1/messages",
                    buildJsonObject { put("x", 1) },
                ) as ApiResult.Response
                assertEquals(403, response.status)
                assertFalse(response.isSuccess)
                assertEquals(ApiErrorKind.HTTP, response.error?.kind)
                assertEquals(403, response.error?.status)
                assertEquals(1, sandbox.unregistered.size)
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `get streams an oversized response through api download`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, downloadSandbox = sandbox)
                val body = "{\"ok\":true,\"wire\":\"${"A".repeat(300_000)}\"}"
                transport.onCommand = { kind, requestId, payload ->
                    when (kind) {
                        FfiAbi.COMMAND_API_REQUEST -> respondRejected(
                            transport,
                            requestId,
                            FfiAbi.PAYLOAD_TOO_LARGE,
                        )
                        FfiAbi.COMMAND_API_DOWNLOAD -> {
                            val dto = Json.decodeFromString(
                                BridgeApiDownloadRequestDto.serializer(),
                                String(requireNotNull(payload), Charsets.UTF_8),
                            )
                            requireNotNull(sandbox.files[dto.fileHandle]).writeText(body)
                            transport.enqueueFrames(
                                encodeFrame(
                                    FfiAbi.EVENT_API_RESPONSE,
                                    apiResponseJson(requestId, 200, body = null),
                                ),
                                encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                            )
                            transport.wake()
                        }
                        else -> error("unexpected command kind $kind")
                    }
                    FfiAbi.OK
                }
                val response = api.get("/api/auth/feed") as ApiResult.Response
                assertEquals(200, response.status)
                assertEquals(body, response.rawBody)
                assertEquals(
                    listOf(FfiAbi.COMMAND_API_REQUEST, FfiAbi.COMMAND_API_DOWNLOAD),
                    transport.commands.map { it.kind },
                )
                assertFalse(requireNotNull(sandbox.lastFile).exists())
            }
        }

    @Test
    fun `put patch and delete upload oversized bodies with the same method`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                val big = buildJsonObject { put("payload", "x".repeat(300_000)) }
                val cases = listOf(
                    MethodCase(
                        BridgeHttpMethod.PUT,
                        "/api/messaging/e2e/epochs/e/devices/d/bundle",
                    ) { path, payload ->
                        api.put(path, payload)
                    },
                    MethodCase(BridgeHttpMethod.PATCH, "/api/auth/posts/p1") { path, payload ->
                        api.patch(path, payload)
                    },
                    MethodCase(BridgeHttpMethod.DELETE, "/api/auth/posts/p1") { path, payload ->
                        api.delete(path, payload)
                    },
                )
                for (case in cases) {
                    val uploaded = ArrayList<Pair<BridgeHttpMethod, String>>()
                    transport.onCommand = { kind, requestId, payload ->
                        assertEquals(FfiAbi.COMMAND_API_UPLOAD, kind)
                        val dto = Json.decodeFromString(
                            BridgeApiUploadRequestDto.serializer(),
                            String(requireNotNull(payload), Charsets.UTF_8),
                        )
                        uploaded += dto.method to dto.pathAndQuery
                        transport.enqueueFrames(
                            encodeFrame(
                                FfiAbi.EVENT_API_RESPONSE,
                                apiResponseJson(requestId, 200, body = null),
                            ),
                            encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                        )
                        transport.wake()
                        FfiAbi.OK
                    }
                    val response = case.call(case.path, big)
                    assertEquals(200, (response as ApiResult.Response).status)
                    assertEquals(listOf(case.method to case.path), uploaded)
                    transport.commands.clear()
                }
                assertEquals(3, sandbox.unregistered.size)
            }
        }

    @Test
    fun `request measures the serialized bridge payload not the raw body`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                val cases = listOf(
                    // Raw encoded body is exactly 262_144 chars; the DTO envelope pushes it over.
                    JsonPrimitive("a".repeat(FloraApiClient.MAX_BODY_CODE_POINTS - 2)),
                    // Raw encoded body stays below the limit; DTO re-escaping doubles it.
                    JsonPrimitive("\"".repeat(120_000)),
                )
                for (body in cases) {
                    val expected = Json.encodeToString(JsonElement.serializer(), body)
                    var uploadedText: String? = null
                    var uploadedMethod: BridgeHttpMethod? = null
                    transport.onCommand = { kind, requestId, payload ->
                        assertEquals(FfiAbi.COMMAND_API_UPLOAD, kind)
                        val dto = Json.decodeFromString(
                            BridgeApiUploadRequestDto.serializer(),
                            String(requireNotNull(payload), Charsets.UTF_8),
                        )
                        uploadedMethod = dto.method
                        uploadedText = requireNotNull(sandbox.files[dto.fileHandle]).readText()
                        transport.enqueueFrames(
                            encodeFrame(
                                FfiAbi.EVENT_API_RESPONSE,
                                apiResponseJson(requestId, 200, body = null),
                            ),
                            encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                        )
                        transport.wake()
                        FfiAbi.OK
                    }
                    val response = api.post("/api/messaging/e2e/key-backup", body)
                    assertEquals(200, (response as ApiResult.Response).status)
                    assertEquals(BridgeHttpMethod.POST, uploadedMethod)
                    assertEquals(expected, uploadedText)
                    assertEquals(
                        listOf(FfiAbi.COMMAND_API_UPLOAD),
                        transport.commands.map { it.kind },
                    )
                    transport.commands.clear()
                }

                respondWith(transport, 200, "{}")
                val fitting = api.post(
                    "/api/messaging/e2e/key-backup",
                    JsonPrimitive("a".repeat(240_000)),
                )
                assertEquals(200, (fitting as ApiResult.Response).status)
                assertEquals(
                    listOf(FfiAbi.COMMAND_API_REQUEST),
                    transport.commands.map { it.kind },
                )
                assertEquals(2, sandbox.unregistered.size)
            }
        }

    @Test
    fun `oversized response to a mutation is not replayed through upload`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                transport.onCommand = { kind, requestId, _ ->
                    assertEquals(FfiAbi.COMMAND_API_REQUEST, kind)
                    respondRejected(transport, requestId, FfiAbi.PAYLOAD_TOO_LARGE)
                    FfiAbi.OK
                }
                val result = api.post("/api/feed", buildJsonObject { put("x", 1) })
                assertEquals(ApiErrorKind.OVERSIZED, (result as ApiResult.Failure).error.kind)
                assertEquals(
                    listOf(FfiAbi.COMMAND_API_REQUEST),
                    transport.commands.map { it.kind },
                )
                assertTrue(sandbox.unregistered.isEmpty())
            }
        }

    @Test
    fun `request streams an oversized provisioning PUT through upload with its method`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, uploadSandbox = sandbox)
                val bundle = buildJsonObject { put("bundle", "x".repeat(300_000)) }
                transport.onCommand = { kind, requestId, payload ->
                    assertEquals(FfiAbi.COMMAND_API_UPLOAD, kind)
                    val dto = Json.decodeFromString(
                        BridgeApiUploadRequestDto.serializer(),
                        String(requireNotNull(payload), Charsets.UTF_8),
                    )
                    assertEquals(BridgeHttpMethod.PUT, dto.method)
                    assertEquals("/api/messaging/e2e/epochs/e/devices/d/bundle", dto.pathAndQuery)
                    transport.enqueueFrames(
                        encodeFrame(
                            FfiAbi.EVENT_API_RESPONSE,
                            apiResponseJson(requestId, 200, body = null),
                        ),
                        encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                    )
                    transport.wake()
                    FfiAbi.OK
                }
                val response = api.request(
                    BridgeHttpMethod.PUT,
                    "/api/messaging/e2e/epochs/e/devices/d/bundle",
                    bundle,
                )
                assertEquals(200, (response as ApiResult.Response).status)
                assertEquals(listOf(FfiAbi.COMMAND_API_UPLOAD), transport.commands.map { it.kind })
            }
        }

    @Test
    fun `request streams an oversized provisioning GET through download`() =
        runClient { client, transport ->
            withTempDir { dir ->
                val sandbox = TestDownloadSandbox(dir)
                val api = FloraApiClient(client, downloadSandbox = sandbox)
                val body = "{\"envelope\":{\"payload\":\"${"A".repeat(300_000)}\"}}"
                transport.onCommand = { kind, requestId, payload ->
                    when (kind) {
                        FfiAbi.COMMAND_API_REQUEST -> respondRejected(
                            transport,
                            requestId,
                            FfiAbi.PAYLOAD_TOO_LARGE,
                        )
                        FfiAbi.COMMAND_API_DOWNLOAD -> {
                            val dto = Json.decodeFromString(
                                BridgeApiDownloadRequestDto.serializer(),
                                String(requireNotNull(payload), Charsets.UTF_8),
                            )
                            assertEquals(BridgeHttpMethod.GET, dto.method)
                            assertEquals(
                                "/api/messaging/e2e/epochs/e/devices/d/recover-key",
                                dto.pathAndQuery,
                            )
                            requireNotNull(sandbox.files[dto.fileHandle]).writeText(body)
                            transport.enqueueFrames(
                                encodeFrame(
                                    FfiAbi.EVENT_API_RESPONSE,
                                    apiResponseJson(requestId, 200, body = null),
                                ),
                                encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                            )
                            transport.wake()
                        }
                        else -> error("unexpected command kind $kind")
                    }
                    FfiAbi.OK
                }
                val response = api.request(
                    BridgeHttpMethod.GET,
                    "/api/messaging/e2e/epochs/e/devices/d/recover-key",
                    null,
                ) as ApiResult.Response
                assertEquals(200, response.status)
                assertEquals(body, response.rawBody)
                assertEquals(
                    listOf(FfiAbi.COMMAND_API_REQUEST, FfiAbi.COMMAND_API_DOWNLOAD),
                    transport.commands.map { it.kind },
                )
            }
        }

    @Test
    fun `auth me single flights concurrent calls into one api request`() =
        runClient { client, transport ->
            val pending = ArrayList<Long>()
            transport.onCommand = { kind, requestId, _ ->
                if (kind == FfiAbi.COMMAND_API_REQUEST) pending += requestId
                FfiAbi.OK
            }
            val api = FloraApiClient(client, clock = { 0L })
            coroutineScope {
                val first = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                val second = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                assertEquals(1, transport.commands.size)
                val requestId = pending.single()
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(requestId, 200, "{\"userUuid\":\"u1\"}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                )
                transport.wake()
                val results = listOf(first.await(), second.await())
                assertTrue(results.all { it is ApiResult.Response && it.isSuccess })
            }
            assertEquals(
                listOf(FfiAbi.COMMAND_API_REQUEST),
                transport.commands.map { it.kind },
            )
        }

    @Test
    fun `auth me caches success for the ttl and refetches after expiry`() =
        runClient { client, transport ->
            respondWith(transport, 200, "{\"userUuid\":\"u1\"}")
            var now = 1_000L
            val api = FloraApiClient(client, clock = { now })
            val first = api.getAuthMe() as ApiResult.Response
            assertEquals("u1", first.body?.jsonObject?.get("userUuid")?.jsonPrimitive?.content)
            val cached = api.getAuthMe() as ApiResult.Response
            assertEquals(first.rawBody, cached.rawBody)
            assertEquals(1, transport.commands.size)

            now += FloraApiClient.AUTH_ME_TTL_MS - 1
            api.getAuthMe()
            assertEquals(1, transport.commands.size)

            now += 1
            api.getAuthMe()
            assertEquals(2, transport.commands.size)
        }

    @Test
    fun `invalidateAuthMe drops the cached response so the next call goes to the network`() =
        runClient { client, transport ->
            respondWith(transport, 200, "{\"userUuid\":\"u1\"}")
            val api = FloraApiClient(client, clock = { 0L })
            api.getAuthMe()
            api.getAuthMe()
            assertEquals(1, transport.commands.size)

            api.invalidateAuthMe()

            api.getAuthMe()
            assertEquals(2, transport.commands.size)
        }

    @Test
    fun `invalidateAuthMe detaches an in flight call so a late response is not cached`() =
        runClient { client, transport ->
            val requests = ArrayList<Long>()
            transport.onCommand = { kind, requestId, _ ->
                if (kind == FfiAbi.COMMAND_API_REQUEST) requests += requestId
                FfiAbi.OK
            }
            val api = FloraApiClient(client, clock = { 0L })
            coroutineScope {
                val late = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                assertEquals(1, requests.size)
                val lateId = requests.single()
                api.invalidateAuthMe()
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(lateId, 200, "{\"userUuid\":\"stale\"}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(lateId)),
                )
                transport.wake()
                val lateResult = late.await() as ApiResult.Response
                assertEquals(
                    "stale",
                    lateResult.body?.jsonObject?.get("userUuid")?.jsonPrimitive?.content,
                )

                val next = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                assertEquals(2, requests.size)
                val nextId = requests.last()
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(nextId, 200, "{\"userUuid\":\"fresh\"}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(nextId)),
                )
                transport.wake()
                val fresh = next.await() as ApiResult.Response
                assertEquals(
                    "fresh",
                    fresh.body?.jsonObject?.get("userUuid")?.jsonPrimitive?.content,
                )
            }
            assertEquals(2, transport.commands.size)
        }

    @Test
    fun `auth me does not cache non 2xx responses`() = runClient { client, transport ->
        respondWith(transport, 503, "{\"error\":\"unavailable\"}")
        val api = FloraApiClient(client, clock = { 0L })
        val failed = api.getAuthMe() as ApiResult.Response
        assertEquals(503, failed.status)
        assertFalse(failed.isSuccess)
        assertEquals(1, transport.commands.size)

        respondWith(transport, 200, "{\"userUuid\":\"u1\"}")
        val retried = api.getAuthMe() as ApiResult.Response
        assertTrue(retried.isSuccess)
        assertEquals(2, transport.commands.size)

        api.getAuthMe()
        assertEquals(2, transport.commands.size)
    }

    @Test
    fun `auth me force bypasses the cache and refreshes the stored response`() =
        runClient { client, transport ->
            var version = 1
            transport.onCommand = { _, requestId, _ ->
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(requestId, 200, "{\"v\":$version}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
                )
                transport.wake()
                FfiAbi.OK
            }
            val api = FloraApiClient(client, clock = { 0L })
            fun versionOf(result: ApiResult): String? =
                result.body?.jsonObject?.get("v")?.jsonPrimitive?.content
            assertEquals("1", versionOf(api.getAuthMe()))
            assertEquals("1", versionOf(api.getAuthMe()))
            assertEquals(1, transport.commands.size)

            version = 2
            assertEquals("2", versionOf(api.getAuthMe(force = true)))
            assertEquals(2, transport.commands.size)
            assertEquals("2", versionOf(api.getAuthMe()))
            assertEquals(2, transport.commands.size)
        }

    @Test
    fun `cancelling the auth me owner fails waiters with cancelled and clears the in flight slot`() =
        runClient { client, transport ->
            val pending = ArrayList<Long>()
            transport.onCommand = { kind, requestId, _ ->
                if (kind == FfiAbi.COMMAND_API_REQUEST) pending += requestId
                FfiAbi.OK
            }
            val api = FloraApiClient(client, clock = { 0L })
            coroutineScope {
                val owner = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                val waiter = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                assertEquals(1, transport.commands.size)
                owner.cancelAndJoin()

                val waiterFailure = waiter.await() as ApiResult.Failure
                assertEquals(ApiErrorKind.CANCELLED, waiterFailure.error.kind)

                val next = async(start = CoroutineStart.UNDISPATCHED) { api.getAuthMe() }
                assertEquals(2, transport.commands.size)
                val nextId = pending.last()
                transport.enqueueFrames(
                    encodeFrame(
                        FfiAbi.EVENT_API_RESPONSE,
                        apiResponseJson(nextId, 200, "{\"userUuid\":\"u1\"}"),
                    ),
                    encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(nextId)),
                )
                transport.wake()
                val fresh = next.await() as ApiResult.Response
                assertEquals(
                    "u1",
                    fresh.body?.jsonObject?.get("userUuid")?.jsonPrimitive?.content,
                )
            }
            assertEquals(2, transport.commands.size)
        }
}
