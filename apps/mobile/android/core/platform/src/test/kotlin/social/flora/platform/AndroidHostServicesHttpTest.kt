package social.flora.platform

import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketTimeoutException
import java.nio.file.Files
import java.util.Locale
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FfiHostCallException
import social.flora.ffi.FfiHostStatus

class AndroidHostServicesHttpTest {
    private data class HttpRequestData(
        val method: String,
        val path: String,
        val headers: Map<String, String>,
        val body: ByteArray,
    )

    private data class HttpResponseData(
        val status: Int,
        val reason: String = "OK",
        val headers: List<Pair<String, String>> = emptyList(),
        val body: ByteArray = ByteArray(0),
    )

    private class MiniHttpServer(
        private val keepAlive: Boolean = false,
        private val handler: (HttpRequestData) -> HttpResponseData,
    ) : AutoCloseable {
        private val serverSocket = ServerSocket(
            0,
            16,
            InetAddress.getByName("127.0.0.1"),
        )
        private val thread = Thread({ acceptLoop() }, "flora-test-http").apply {
            isDaemon = true
        }

        val port: Int
            get() = serverSocket.localPort

        @Volatile var connectionsAccepted = 0
        @Volatile var requestsAccepted = 0

        fun start() {
            thread.start()
        }

        override fun close() {
            runCatching { serverSocket.close() }
            thread.join(1_000)
        }

        private fun acceptLoop() {
            while (!serverSocket.isClosed) {
                val socket = try {
                    serverSocket.accept()
                } catch (_: IOException) {
                    return
                }
                connectionsAccepted += 1
                try {
                    socket.use { handle(it) }
                } catch (_: IOException) {
                    // The client closed the connection or the test is shutting down.
                }
            }
        }

        private fun handle(socket: Socket) {
            socket.soTimeout = 5_000
            val input = socket.getInputStream().buffered()
            val output = socket.getOutputStream()
            while (true) {
                val head = readHead(input) ?: return
                val lines = head.split("\r\n")
                val requestLine = lines.firstOrNull()?.split(" ") ?: return
                if (requestLine.size < 2) {
                    return
                }
                val headers = LinkedHashMap<String, String>()
                for (line in lines.drop(1)) {
                    val separator = line.indexOf(':')
                    if (separator <= 0) {
                        continue
                    }
                    val name = line.substring(0, separator).trim().lowercase(Locale.ROOT)
                    headers[name] = line.substring(separator + 1).trim()
                }
                val body = readBody(input, headers["content-length"]?.toIntOrNull() ?: 0)
                requestsAccepted += 1
                val response = handler(
                    HttpRequestData(
                        method = requestLine[0],
                        path = requestLine[1],
                        headers = headers,
                        body = body,
                    ),
                )
                val builder = StringBuilder()
                builder.append("HTTP/1.1 ${response.status} ${response.reason}\r\n")
                for ((name, value) in response.headers) {
                    builder.append("$name: $value\r\n")
                }
                if (response.status != 204 && response.status != 304) {
                    builder.append("Content-Length: ${response.body.size}\r\n")
                }
                builder.append(
                    if (keepAlive) "Connection: keep-alive\r\n\r\n" else "Connection: close\r\n\r\n",
                )
                output.write(builder.toString().toByteArray(Charsets.ISO_8859_1))
                if (response.body.isNotEmpty()) {
                    output.write(response.body)
                }
                output.flush()
                if (!keepAlive) return
                if (headers["connection"]?.lowercase(Locale.ROOT) == "close") return
            }
        }

        private fun readHead(input: java.io.InputStream): String? {
            val bytes = ByteArrayOutputStream()
            var matched = 0
            while (true) {
                val value = try {
                    input.read()
                } catch (_: SocketTimeoutException) {
                    return null
                }
                if (value < 0) {
                    return null
                }
                bytes.write(value)
                matched = when {
                    (matched == 0 || matched == 2) && value == '\r'.code -> matched + 1
                    (matched == 1 || matched == 3) && value == '\n'.code -> matched + 1
                    else -> if (value == '\r'.code) 1 else 0
                }
                if (matched == 4) {
                    return bytes.toString(Charsets.ISO_8859_1).removeSuffix("\r\n\r\n")
                }
            }
        }

        private fun readBody(input: java.io.InputStream, length: Int): ByteArray {
            if (length <= 0) {
                return ByteArray(0)
            }
            val body = ByteArray(length)
            var offset = 0
            while (offset < length) {
                val read = input.read(body, offset, length - offset)
                if (read < 0) {
                    break
                }
                offset += read
            }
            return if (offset == length) body else body.copyOf(offset)
        }
    }

    private fun requestJson(
        method: String,
        pathAndQuery: String,
        headers: Map<String, String>,
        body: String?,
    ): ByteArray = buildJsonObject {
        put("method", method)
        put("pathAndQuery", pathAndQuery)
        put("headers", buildJsonObject {
            headers.forEach { (name, value) -> put(name, value) }
        })
        put("body", body?.let(::JsonPrimitive) ?: JsonNull)
    }.toString().toByteArray(Charsets.UTF_8)

    private fun transferJson(
        direction: String,
        method: String,
        pathAndQuery: String,
        headers: Map<String, String>,
        fileHandle: String,
        contentType: String? = null,
        contentLength: Long? = null,
    ): ByteArray = buildJsonObject {
        put("direction", direction)
        put("method", method)
        put("pathAndQuery", pathAndQuery)
        put("headers", buildJsonObject {
            headers.forEach { (name, value) -> put(name, value) }
        })
        put("fileHandle", fileHandle)
        put("metadata", buildJsonObject {
            put("contentType", contentType?.let(::JsonPrimitive) ?: JsonNull)
            put("contentLength", contentLength?.let(::JsonPrimitive) ?: JsonNull)
            put("fileName", JsonNull)
        })
    }.toString().toByteArray(Charsets.UTF_8)

    private fun withConfigured(
        origin: String,
        block: (sandbox: java.io.File) -> Unit,
    ) {
        val root = Files.createTempDirectory("flora-host-services").toFile()
        val sandbox = java.io.File(root, "sandbox")
        val tokens = java.io.File(root, "tokens")
        try {
            assertTrue(AndroidHostServices.configureForTests(origin, sandbox, tokens))
            block(sandbox)
        } finally {
            AndroidHostServices.resetForTests()
            root.deleteRecursively()
        }
    }

    private fun parseResponse(bytes: ByteArray?): kotlinx.serialization.json.JsonObject =
        Json.parseToJsonElement(String(requireNotNull(bytes), Charsets.UTF_8)).jsonObject

    @Test
    fun `httpExecute sends headers and body and allows only response headers`() {
        var seen: HttpRequestData? = null
        val server = MiniHttpServer { request ->
            seen = request
            HttpResponseData(
                status = 200,
                headers = listOf(
                    "Content-Type" to "application/json",
                    "Cache-Control" to "no-store",
                    "Set-Cookie" to "secret=1",
                    "X-Request-Id" to "req-1",
                ),
                body = "{\"ok\":true}".toByteArray(),
            )
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                val response = AndroidHostServices.httpExecute(
                    requestJson(
                        method = "POST",
                        pathAndQuery = "/api/echo?x=1",
                        headers = mapOf(
                            "authorization" to "Bearer token",
                            "dpop" to "header.payload.signature",
                            "content-type" to "application/json",
                        ),
                        body = "{\"a\":1}",
                    ),
                )
                val parsed = parseResponse(response)
                assertEquals(200, parsed.getValue("status").jsonPrimitive.content.toInt())
                assertEquals("{\"ok\":true}", parsed.getValue("body").jsonPrimitive.content)
                val headers = parsed.getValue("headers").jsonObject
                assertEquals(setOf("content-type", "cache-control", "x-request-id"), headers.keys)
                assertEquals("application/json", headers.getValue("content-type").jsonPrimitive.content)
                assertEquals("no-store", headers.getValue("cache-control").jsonPrimitive.content)
                assertEquals("req-1", headers.getValue("x-request-id").jsonPrimitive.content)
            }
            val request = requireNotNull(seen)
            assertEquals("POST", request.method)
            assertEquals("/api/echo?x=1", request.path)
            assertEquals("{\"a\":1}", String(request.body, Charsets.UTF_8))
            assertEquals("Bearer token", request.headers["authorization"])
            assertEquals("header.payload.signature", request.headers["dpop"])
            assertEquals("application/json", request.headers["accept"])
            assertEquals("application/json", request.headers["content-type"])
        } finally {
            server.close()
        }
    }

    @Test
    fun `httpExecute reuses one keep-alive connection across requests`() {
        val server = MiniHttpServer(keepAlive = true) {
            HttpResponseData(status = 200, body = "ok".toByteArray())
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                repeat(3) {
                    val response = AndroidHostServices.httpExecute(
                        requestJson("GET", "/api/echo", emptyMap(), null),
                    )
                    assertEquals(200, parseResponse(response).getValue("status").jsonPrimitive.content.toInt())
                }
            }
            assertEquals(3, server.requestsAccepted)
            assertEquals(1, server.connectionsAccepted)
        } finally {
            server.close()
        }
    }

    @Test
    fun `httpExecute reuses one keep-alive connection for 204 and 304 responses`() {
        val server = MiniHttpServer(keepAlive = true) { request ->
            when (request.path) {
                "/api/no-content" -> HttpResponseData(status = 204, reason = "No Content")
                "/api/not-modified" -> HttpResponseData(status = 304, reason = "Not Modified")
                else -> HttpResponseData(status = 404, reason = "Not Found")
            }
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                listOf(
                    "/api/no-content" to 204,
                    "/api/not-modified" to 304,
                    "/api/no-content" to 204,
                    "/api/not-modified" to 304,
                ).forEach { (path, expectedStatus) ->
                    val response = AndroidHostServices.httpExecute(
                        requestJson("GET", path, emptyMap(), null),
                    )
                    val parsed = parseResponse(response)
                    assertEquals(
                        expectedStatus,
                        parsed.getValue("status").jsonPrimitive.content.toInt(),
                    )
                    assertTrue(parsed.getValue("body") is JsonNull)
                }
            }
            assertEquals(4, server.requestsAccepted)
            assertEquals(1, server.connectionsAccepted)
        } finally {
            server.close()
        }
    }

    @Test
    fun `httpTransfer download reuses one keep-alive connection across requests`() {
        val downloadBytes = ByteArray(32 * 1024) { ((it * 7) % 251).toByte() }
        val server = MiniHttpServer(keepAlive = true) { request ->
            if (request.path == "/api/download") {
                HttpResponseData(
                    status = 200,
                    headers = listOf("Content-Type" to "application/octet-stream"),
                    body = downloadBytes,
                )
            } else {
                HttpResponseData(status = 404, reason = "Not Found")
            }
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                repeat(3) { index ->
                    val handle = requireNotNull(
                        AndroidHostServices.registerSandboxFile("download-$index.bin"),
                    )
                    val file = requireNotNull(AndroidHostServices.resolveSandboxFile(handle))
                    val response = AndroidHostServices.httpTransfer(
                        transferJson(
                            direction = "download",
                            method = "GET",
                            pathAndQuery = "/api/download",
                            headers = mapOf("authorization" to "Bearer token"),
                            fileHandle = handle,
                        ),
                    )
                    val parsed = parseResponse(response)
                    assertEquals(200, parsed.getValue("status").jsonPrimitive.content.toInt())
                    assertTrue(parsed.getValue("body") is JsonNull)
                    assertArrayEquals(downloadBytes, file.readBytes())
                }
            }
            assertEquals(3, server.requestsAccepted)
            assertEquals(1, server.connectionsAccepted)
        } finally {
            server.close()
        }
    }

    @Test
    fun `httpExecute supports PATCH and empty response bodies`() {
        var seenMethod: String? = null
        val server = MiniHttpServer { request ->
            seenMethod = request.method
            HttpResponseData(status = 204, reason = "No Content")
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                val response = AndroidHostServices.httpExecute(
                    requestJson("PATCH", "/api/patch", emptyMap(), null),
                )
                val parsed = parseResponse(response)
                assertEquals(204, parsed.getValue("status").jsonPrimitive.content.toInt())
                assertTrue(parsed.getValue("body") is JsonNull)
            }
            assertEquals("PATCH", seenMethod)
        } finally {
            server.close()
        }
    }

    @Test
    fun `httpExecute reports dev verification codes only for successful auth starts`() {
        val seen = mutableListOf<Pair<String, String>>()
        val server = MiniHttpServer { request ->
            when (request.path) {
                "/api/auth/register" -> HttpResponseData(
                    status = 200,
                    body = "{\"verificationToken\":\"t\",\"expiresAt\":\"2030-01-01T00:00:00.000Z\",\"devVerificationCode\":\"111111\"}".toByteArray(),
                )
                "/api/auth/password-reset/start?locale=ru" -> HttpResponseData(
                    status = 200,
                    body = "{\"resetToken\":\"r\",\"expiresAt\":\"2030-01-01T00:00:00.000Z\",\"DevVerificationCode\":\"222222\"}".toByteArray(),
                )
                "/api/auth/password-reset/start" -> HttpResponseData(
                    status = 200,
                    body = "{\"resetToken\":\"r2\",\"expiresAt\":\"2030-01-01T00:00:00.000Z\",\"devVerificationCode\":\"\"}".toByteArray(),
                )
                "/api/auth/register?fail=1" -> HttpResponseData(
                    status = 500,
                    body = "{\"devVerificationCode\":\"444444\"}".toByteArray(),
                )
                "/api/auth/register?malformed=1" -> HttpResponseData(
                    status = 200,
                    body = "not json".toByteArray(),
                )
                "/api/auth/login" -> HttpResponseData(
                    status = 200,
                    body = "{\"devVerificationCode\":\"333333\"}".toByteArray(),
                )
                else -> HttpResponseData(status = 404, reason = "Not Found")
            }
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                AndroidHostServices.setDevVerificationCodeObserver { path, code ->
                    seen += path to code
                }
                listOf(
                    "/api/auth/register",
                    "/api/auth/password-reset/start?locale=ru",
                    "/api/auth/password-reset/start",
                    "/api/auth/register?fail=1",
                    "/api/auth/register?malformed=1",
                    "/api/auth/login",
                ).forEach { path ->
                    AndroidHostServices.httpExecute(requestJson("POST", path, emptyMap(), "{}"))
                }
                assertEquals(
                    listOf(
                        "/api/auth/register" to "111111",
                        "/api/auth/password-reset/start" to "222222",
                    ),
                    seen,
                )
            }
        } finally {
            AndroidHostServices.setDevVerificationCodeObserver(null)
            server.close()
        }
    }

    @Test
    fun `httpExecute maps connection failures and protocol errors`() {
        val port = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { it.localPort }
        withConfigured("http://127.0.0.1:$port") {
            val network = assertThrows(FfiHostCallException::class.java) {
                AndroidHostServices.httpExecute(requestJson("GET", "/api/echo", emptyMap(), null))
            }
            assertEquals(FfiHostStatus.NETWORK, network.status)

            val protocol = assertThrows(FfiHostCallException::class.java) {
                AndroidHostServices.httpExecute(
                    requestJson("GET", "//evil.example/x", emptyMap(), null),
                )
            }
            assertEquals(FfiHostStatus.PROTOCOL, protocol.status)

            val malformed = assertThrows(FfiHostCallException::class.java) {
                AndroidHostServices.httpExecute("not json".toByteArray())
            }
            assertEquals(FfiHostStatus.PROTOCOL, malformed.status)
        }
    }

    @Test
    fun `httpTransfer streams upload and download through sandbox handles`() {
        val uploadBytes = ByteArray(128 * 1024) { (it % 251).toByte() }
        val downloadBytes = ByteArray(96 * 1024) { ((it * 13) % 253).toByte() }
        var uploaded: ByteArray? = null
        var seenContentType: String? = null
        val server = MiniHttpServer { request ->
            when (request.path) {
                "/api/upload" -> {
                    uploaded = request.body
                    seenContentType = request.headers["content-type"]
                    HttpResponseData(
                        status = 201,
                        reason = "Created",
                        headers = listOf("Content-Type" to "application/json"),
                        body = "{\"mediaAssetUuid\":\"asset-1\"}".toByteArray(),
                    )
                }
                "/api/download" -> HttpResponseData(
                    status = 200,
                    headers = listOf("Content-Type" to "application/octet-stream"),
                    body = downloadBytes,
                )
                else -> HttpResponseData(status = 404, reason = "Not Found")
            }
        }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                val uploadHandle = requireNotNull(AndroidHostServices.registerSandboxFile("upload.bin"))
                val uploadFile = requireNotNull(AndroidHostServices.resolveSandboxFile(uploadHandle))
                uploadFile.writeBytes(uploadBytes)
                val uploadResponse = AndroidHostServices.httpTransfer(
                    transferJson(
                        direction = "upload",
                        method = "PUT",
                        pathAndQuery = "/api/upload",
                        headers = mapOf("authorization" to "Bearer token"),
                        fileHandle = uploadHandle,
                        contentType = "application/octet-stream",
                        contentLength = uploadBytes.size.toLong(),
                    ),
                )
                val uploadParsed = parseResponse(uploadResponse)
                assertEquals(201, uploadParsed.getValue("status").jsonPrimitive.content.toInt())
                assertEquals(
                    "{\"mediaAssetUuid\":\"asset-1\"}",
                    uploadParsed.getValue("body").jsonPrimitive.content,
                )

                val downloadHandle = requireNotNull(
                    AndroidHostServices.registerSandboxFile("download.bin"),
                )
                val downloadFile = requireNotNull(
                    AndroidHostServices.resolveSandboxFile(downloadHandle),
                )
                assertFalse(downloadFile.exists())
                val downloadResponse = AndroidHostServices.httpTransfer(
                    transferJson(
                        direction = "download",
                        method = "GET",
                        pathAndQuery = "/api/download",
                        headers = mapOf("authorization" to "Bearer token"),
                        fileHandle = downloadHandle,
                    ),
                )
                val downloadParsed = parseResponse(downloadResponse)
                assertEquals(200, downloadParsed.getValue("status").jsonPrimitive.content.toInt())
                assertTrue(downloadParsed.getValue("body") is JsonNull)
                assertArrayEquals(downloadBytes, downloadFile.readBytes())
                assertFalse(
                    downloadFile.parentFile?.listFiles().orEmpty().any { it.name.endsWith(".tmp") },
                )
            }
            assertArrayEquals(uploadBytes, uploaded)
            assertEquals("application/octet-stream", seenContentType)
        } finally {
            server.close()
        }
    }

    @Test
    fun `httpTransfer refuses unknown handles and traversal names`() {
        val server = MiniHttpServer { HttpResponseData(status = 404, reason = "Not Found") }
        server.start()
        try {
            withConfigured("http://127.0.0.1:${server.port}") {
                assertNull(AndroidHostServices.registerSandboxFile("../escape"))
                val unknown = assertThrows(FfiHostCallException::class.java) {
                    AndroidHostServices.httpTransfer(
                        transferJson(
                            direction = "download",
                            method = "GET",
                            pathAndQuery = "/api/download",
                            headers = emptyMap(),
                            fileHandle = "unknown-handle",
                        ),
                    )
                }
                assertEquals(FfiHostStatus.PROTOCOL, unknown.status)
            }
        } finally {
            server.close()
        }
    }
}
