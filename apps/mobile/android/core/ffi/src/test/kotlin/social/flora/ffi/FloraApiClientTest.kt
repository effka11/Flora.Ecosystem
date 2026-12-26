package social.flora.ffi

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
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
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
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
}
