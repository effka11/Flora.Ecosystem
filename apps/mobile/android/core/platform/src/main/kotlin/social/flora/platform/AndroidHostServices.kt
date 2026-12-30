package social.flora.platform

import android.content.Context
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.ProtocolException
import java.net.SocketTimeoutException
import java.net.URI
import java.net.URL
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiHostCallException
import social.flora.ffi.FfiHostServices
import social.flora.ffi.FfiHostStatus
import social.flora.ffi.FloraClientFfiNative

/**
 * Android host-call boundary implementation (`ffi_abi.md` §2.5): HTTP executor, sandbox-file
 * streaming transfer, DPoP signer over [FloraDpop] and the Keystore TokenStore over
 * [AndroidTokenStore].
 *
 * The Rust worker calls these methods synchronously; the HTTP executor uses blocking
 * `HttpURLConnection` with bounded timeouts and never logs headers or bodies. Requests are
 * always resolved against the configured origin; path traversal and protocol-relative paths are
 * refused before any socket is opened.
 */
object AndroidHostServices : FfiHostServices {
    private const val CONNECT_TIMEOUT_MS = 15_000
    private const val READ_TIMEOUT_MS = 30_000
    private const val MAX_EXECUTE_RESPONSE_BYTES = 4 * 1024 * 1024
    private const val MAX_TRANSFER_DOWNLOAD_BYTES = 256L * 1024L * 1024L
    private const val STREAM_BUFFER_BYTES = 64 * 1024
    private const val SANDBOX_DIRECTORY = "flora_sandbox"
    private const val DEV_REGISTER_PATH = "/api/auth/register"
    private const val DEV_PASSWORD_RESET_START_PATH = "/api/auth/password-reset/start"
    private val ALLOWED_RESPONSE_HEADERS = setOf(
        "content-type",
        "cache-control",
        "etag",
        "retry-after",
        "x-request-id",
    )
    private val json = Json {
        ignoreUnknownKeys = false
        coerceInputValues = false
        explicitNulls = true
    }
    private val stateLock = Any()
    private val sandboxFiles = ConcurrentHashMap<String, String>()

    @Volatile
    private var origin: String? = null

    @Volatile
    private var sandboxRoot: File? = null

    @Volatile
    private var tokenDirectory: File? = null

    /** Debug-only listener of `devVerificationCode` values from local auth starts; null in release. */
    @Volatile
    private var devVerificationCodeObserver: ((pathAndQuery: String, code: String) -> Unit)? = null

    /**
     * Installs a debug-build observer of the development verification code returned by the
     * local API for registration and password-reset starts (`devVerificationCode`). The
     * observer runs on the host HTTP worker thread; release builds leave it `null`.
     */
    fun setDevVerificationCodeObserver(observer: ((pathAndQuery: String, code: String) -> Unit)?) {
        devVerificationCodeObserver = observer
    }

    fun isConfigured(): Boolean =
        origin != null && sandboxRoot != null && tokenDirectory != null

    /**
     * Configures the API origin, sandbox directory and token directory, then installs this
     * boundary into the native core. Returns `0` on success, `-1` when the native library is
     * unavailable or predates the boundary, and `FFI_INVALID_ARGUMENT` for a bad origin.
     */
    @Synchronized
    fun configure(context: Context, apiOrigin: String): Int {
        val normalized = normalizeOrigin(apiOrigin) ?: return FfiAbi.INVALID_ARGUMENT
        if (!FloraClientFfiNative.available()) {
            return -1
        }
        val application = context.applicationContext ?: context
        synchronized(stateLock) {
            origin = normalized
            sandboxRoot = File(application.filesDir, SANDBOX_DIRECTORY)
            tokenDirectory = application.noBackupFilesDir
        }
        FloraClientFfiNative.hostServices = this
        return FloraClientFfiNative.configureHostServices()
    }

    /**
     * Registers a sandbox file by its base name and returns an opaque handle. The handle is the
     * only value that crosses the bridge; the caller resolves it with [resolveSandboxFile] to
     * create or read the file.
     */
    fun registerSandboxFile(name: String): String? {
        val safe = sanitizeSandboxName(name) ?: return null
        val root = sandboxRoot ?: return null
        if (!root.isDirectory && !root.mkdirs()) {
            return null
        }
        return registerSandboxName(safe)
    }

    /** Registers an existing file that lives directly inside the sandbox directory. */
    fun registerSandboxFile(file: File): String? {
        val root = sandboxRoot ?: return null
        val canonicalRoot = try {
            root.canonicalFile
        } catch (_: Exception) {
            return null
        }
        val canonicalFile = try {
            file.canonicalFile
        } catch (_: Exception) {
            return null
        }
        if (canonicalFile.parentFile != canonicalRoot) {
            return null
        }
        val name = sanitizeSandboxName(canonicalFile.name) ?: return null
        return registerSandboxName(name)
    }

    /** Drops an opaque handle after a completed/cancelled transfer; the file stays on disk. */
    fun unregisterSandboxFile(handle: String) {
        sandboxFiles.remove(handle)
    }

    /** Deletes staged sandbox files and forgets every handle (logout / account switch). */
    fun clearSandboxFiles() {
        synchronized(stateLock) {
            sandboxFiles.clear()
            val root = sandboxRoot
            if (root != null && root.isDirectory) {
                root.listFiles()?.forEach { it.deleteRecursively() }
            }
        }
    }

    /** Resolves an opaque handle to its sandbox file, or `null` for an unknown handle. */
    fun resolveSandboxFile(handle: String): File? {
        if (handle.isEmpty() || handle.length > 256) {
            return null
        }
        val name = sandboxFiles[handle] ?: return null
        val root = sandboxRoot ?: return null
        return try {
            val canonicalRoot = root.canonicalFile
            val file = File(root, name).canonicalFile
            if (file.parentFile == canonicalRoot) file else null
        } catch (_: Exception) {
            null
        }
    }

    override fun httpExecute(requestJson: ByteArray): ByteArray? {
        val baseOrigin = requireConfiguredOrigin()
        val request = parseHttpRequest(requestJson)
        val url = buildUrl(baseOrigin, request.pathAndQuery)
        val conn = try {
            openConnection(url, request.method)
        } catch (error: Exception) {
            throw mapHostHttpError(error)
        }
        var completed = false
        try {
            applyHeaders(conn, request.headers, acceptJson = true)
            if (request.body != null) {
                val body = request.body.toByteArray(Charsets.UTF_8)
                conn.doOutput = true
                conn.setFixedLengthStreamingMode(body.size)
                restoreMethodIfNeeded(conn, request.method)
                conn.outputStream.use { it.write(body) }
            }
            val status = responseStatus(conn)
            val headers = responseHeaders(conn)
            val body = readResponseBody(conn, status)
            notifyDevVerificationCode(request.pathAndQuery, status, body)
            val response = encodeHttpResponse(status, headers, body)
            completed = true
            return response
        } catch (error: Exception) {
            throw mapHostHttpError(error)
        } finally {
            // A fully consumed response keeps its socket in the keep-alive pool;
            // disconnect() would close it and force a new TCP/TLS handshake per request.
            if (!completed) conn.disconnect()
        }
    }

    override fun httpTransfer(requestJson: ByteArray): ByteArray? {
        val baseOrigin = requireConfiguredOrigin()
        val request = parseTransferRequest(requestJson)
        val file = resolveSandboxFile(request.fileHandle)
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        val url = buildUrl(baseOrigin, request.pathAndQuery)
        val conn = try {
            openConnection(url, request.method)
        } catch (error: Exception) {
            throw mapHostHttpError(error)
        }
        var completed = false
        try {
            applyHeaders(conn, request.headers, acceptJson = false)
            if (request.direction == "upload") {
                if (!file.isFile) {
                    throw FfiHostCallException(FfiHostStatus.INTERNAL)
                }
                if (request.contentType != null &&
                    request.headers.keys.none { it.equals("content-type", ignoreCase = true) }
                ) {
                    conn.setRequestProperty("Content-Type", request.contentType)
                }
                val source = try {
                    file.inputStream()
                } catch (_: Exception) {
                    throw FfiHostCallException(FfiHostStatus.INTERNAL)
                }
                conn.doOutput = true
                conn.setFixedLengthStreamingMode(file.length())
                restoreMethodIfNeeded(conn, request.method)
                source.use { input ->
                    conn.outputStream.use { output ->
                        input.copyTo(output, STREAM_BUFFER_BYTES)
                    }
                }
                val status = responseStatus(conn)
                val headers = responseHeaders(conn)
                val body = readResponseBody(conn, status)
                val response = encodeHttpResponse(status, headers, body)
                completed = true
                return response
            }
            if (request.direction != "download") {
                throw FfiHostCallException(FfiHostStatus.PROTOCOL)
            }
            val status = responseStatus(conn)
            val headers = responseHeaders(conn)
            if (status == 204 || status == 304) {
                closeEmptyBody(conn)
                writeDownloadFile(file, ByteArrayInputStream(ByteArray(0)))
            } else {
                val stream = if (status >= 400) conn.errorStream else conn.inputStream
                if (stream == null) {
                    writeDownloadFile(file, ByteArrayInputStream(ByteArray(0)))
                } else {
                    stream.use { source -> writeDownloadFile(file, source) }
                }
            }
            val response = encodeHttpResponse(status, headers, null)
            completed = true
            return response
        } catch (error: Exception) {
            throw mapHostHttpError(error)
        } finally {
            if (!completed) conn.disconnect()
        }
    }

    private fun mapHostHttpError(error: Exception): FfiHostCallException = when (error) {
        is FfiHostCallException -> error
        is SocketTimeoutException -> FfiHostCallException(FfiHostStatus.TIMEOUT)
        is IOException -> FfiHostCallException(FfiHostStatus.NETWORK)
        else -> FfiHostCallException(FfiHostStatus.INTERNAL)
    }

    override fun dpopSign(requestJson: ByteArray): ByteArray? {
        val baseOrigin = requireConfiguredOrigin()
        val obj = parseObject(requestJson)
        val method = requireString(obj, "method")
        val pathAndQuery = requireString(obj, "pathAndQuery")
        val accessToken = optionalString(obj, "accessToken")
        if (DpopProof.normalizeMethod(method) == null ||
            !DpopProof.isValidRelativePath(pathAndQuery) ||
            DpopProof.normalizeHtu(baseOrigin + pathAndQuery) == null
        ) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        val publicKey = try {
            FloraDpop.ensureKey()
        } catch (_: Exception) {
            return null
        }
        val proof = DpopProof.buildProof(
            method = method,
            pathAndQuery = pathAndQuery,
            origin = baseOrigin,
            accessToken = accessToken,
            publicKey = publicKey,
            sign = { input ->
                try {
                    FloraDpop.sign(input)
                } catch (_: Exception) {
                    null
                }
            },
        ) ?: return null
        return proof.toByteArray(Charsets.UTF_8)
    }

    override fun tokenLoad(): ByteArray? {
        val directory = tokenDirectory ?: throw FfiHostCallException(FfiHostStatus.INTERNAL)
        return AndroidTokenStore.load(directory)
    }

    override fun tokenStore(bytes: ByteArray) {
        val directory = tokenDirectory ?: throw FfiHostCallException(FfiHostStatus.INTERNAL)
        val hadTokens = AndroidTokenStore.exists(directory)
        AndroidTokenStore.store(directory, bytes)
        // A fresh login into an empty store invalidates the previous owner binding;
        // token rotation keeps the binding of the same authenticated session.
        if (!hadTokens) AndroidSessionOwnerStore.clear(directory)
    }

    override fun tokenClear() {
        val directory = tokenDirectory ?: throw FfiHostCallException(FfiHostStatus.INTERNAL)
        AndroidTokenStore.clear(directory)
        AndroidSessionOwnerStore.clear(directory)
    }

    /** Owner uuid bound to the stored token pair, used for D1 cold-start hydration. */
    fun storedSessionOwner(): String? {
        val directory = tokenDirectory ?: return null
        return AndroidSessionOwnerStore.load(directory)
    }

    /** Encrypted public account label bound to the same token session as the owner. */
    fun storedSessionIdentity(): StoredSessionIdentity? {
        val directory = tokenDirectory ?: return null
        return AndroidSessionOwnerStore.loadIdentity(directory)
    }

    /** Cheap existence probe (no keystore decrypt) for deciding whether to gate first frame. */
    fun hasStoredSessionOwner(): Boolean {
        val directory = tokenDirectory ?: return false
        return AndroidSessionOwnerStore.hasFile(directory)
    }

    /** Binds a verified `/me` owner uuid to the active token session. */
    fun rememberSessionOwner(owner: String) {
        val directory = tokenDirectory ?: return
        AndroidSessionOwnerStore.store(directory, owner)
    }

    /** Binds the verified public account label next to the owner uuid. */
    fun rememberSessionIdentity(identity: StoredSessionIdentity) {
        val directory = tokenDirectory ?: return
        AndroidSessionOwnerStore.storeIdentity(directory, identity)
    }

    /** Drops the owner binding on logout or explicit session wipe. */
    fun clearSessionOwner() {
        val directory = tokenDirectory ?: return
        AndroidSessionOwnerStore.clear(directory)
    }

    /** Validates and canonicalizes an API origin: scheme, host and optional non-default port. */
    internal fun normalizeOrigin(raw: String): String? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) {
            return null
        }
        val uri = try {
            URI(trimmed)
        } catch (_: Exception) {
            return null
        }
        val scheme = uri.scheme?.lowercase(Locale.ROOT) ?: return null
        if (scheme != "http" && scheme != "https") {
            return null
        }
        if (scheme == "http" && !isLoopbackHost(uri.host)) {
            return null
        }
        if (uri.rawUserInfo != null || uri.host == null) {
            return null
        }
        val path = uri.rawPath ?: ""
        if ((path.isNotEmpty() && path != "/") || uri.rawQuery != null || uri.rawFragment != null) {
            return null
        }
        val port = uri.port
        if (port != -1 && (port < 1 || port > 65535)) {
            return null
        }
        val authority = uri.rawAuthority ?: return null
        if (authority.isEmpty() || authority.contains('@')) {
            return null
        }
        var authorityText = authority.lowercase(Locale.ROOT)
        if (port == (if (scheme == "https") 443 else 80)) {
            val suffix = ":$port"
            if (authorityText.endsWith(suffix)) {
                authorityText = authorityText.dropLast(suffix.length)
            }
        }
        return "$scheme://$authorityText"
    }

    private fun isLoopbackHost(host: String?): Boolean {
        val normalized = host?.lowercase(Locale.ROOT)
            ?.removePrefix("[")
            ?.removeSuffix("]")
            ?: return false
        return normalized == "localhost" || normalized == "127.0.0.1" || normalized == "::1"
    }

    internal fun sanitizeSandboxName(name: String): String? {
        if (name.isEmpty() || name.length > 255 || name == "." || name == "..") {
            return null
        }
        if (name.any { it == '/' || it == '\\' || it == '\u0000' || it.isISOControl() }) {
            return null
        }
        return name
    }

    /** JVM-test seam: points the boundary at a local origin and temporary directories. */
    internal fun configureForTests(apiOrigin: String, sandbox: File, tokens: File): Boolean {
        val normalized = normalizeOrigin(apiOrigin) ?: return false
        synchronized(stateLock) {
            origin = normalized
            sandboxRoot = sandbox
            tokenDirectory = tokens
        }
        return true
    }

    /** Clears the test seam configuration and the in-memory sandbox handle registry. */
    internal fun resetForTests() {
        synchronized(stateLock) {
            origin = null
            sandboxRoot = null
            tokenDirectory = null
        }
        devVerificationCodeObserver = null
        sandboxFiles.clear()
    }

    private fun notifyDevVerificationCode(pathAndQuery: String, status: Int, body: String?) {
        val observer = devVerificationCodeObserver ?: return
        if (status != 200 || body == null) return
        val path = pathAndQuery.substringBefore('?')
        if (path != DEV_REGISTER_PATH && path != DEV_PASSWORD_RESET_START_PATH) return
        val code = parseDevVerificationCode(body) ?: return
        runCatching { observer(path, code) }
    }

    private fun parseDevVerificationCode(body: String): String? {
        val obj = try {
            json.parseToJsonElement(body) as? JsonObject
        } catch (_: Exception) {
            null
        } ?: return null
        val raw = obj["devVerificationCode"] ?: obj["DevVerificationCode"]
        val code = (raw as? JsonPrimitive)?.takeIf { it.isString }?.content?.trim()
        return code?.takeIf { it.isNotEmpty() }
    }

    private fun registerSandboxName(name: String): String? {
        if (sanitizeSandboxName(name) == null) {
            return null
        }
        val handle = UUID.randomUUID().toString().replace("-", "")
        sandboxFiles[handle] = name
        return handle
    }

    private fun requireConfiguredOrigin(): String =
        origin ?: throw FfiHostCallException(FfiHostStatus.INTERNAL)

    private data class HttpRequest(
        val method: String,
        val pathAndQuery: String,
        val headers: Map<String, String>,
        val body: String?,
    )

    private data class TransferRequest(
        val direction: String,
        val method: String,
        val pathAndQuery: String,
        val headers: Map<String, String>,
        val fileHandle: String,
        val contentType: String?,
    )

    private fun parseHttpRequest(bytes: ByteArray): HttpRequest {
        val obj = parseObject(bytes)
        return HttpRequest(
            method = normalizeHttpMethod(requireString(obj, "method")),
            pathAndQuery = requireString(obj, "pathAndQuery"),
            headers = parseHeaders(obj),
            body = optionalString(obj, "body"),
        )
    }

    private fun parseTransferRequest(bytes: ByteArray): TransferRequest {
        val obj = parseObject(bytes)
        val direction = requireString(obj, "direction")
        if (direction != "upload" && direction != "download") {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        val fileHandle = requireString(obj, "fileHandle")
        if (fileHandle.isEmpty() || fileHandle.length > 256) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        val metadata = obj["metadata"] as? JsonObject
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        optionalLong(metadata, "contentLength")
        optionalString(metadata, "fileName")
        return TransferRequest(
            direction = direction,
            method = normalizeHttpMethod(requireString(obj, "method")),
            pathAndQuery = requireString(obj, "pathAndQuery"),
            headers = parseHeaders(obj),
            fileHandle = fileHandle,
            contentType = optionalString(metadata, "contentType"),
        )
    }

    private fun parseObject(bytes: ByteArray): JsonObject = try {
        json.parseToJsonElement(String(bytes, Charsets.UTF_8)).jsonObject
    } catch (_: Exception) {
        throw FfiHostCallException(FfiHostStatus.PROTOCOL)
    }

    private fun requireString(obj: JsonObject, key: String): String {
        val element = obj[key] ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        val primitive = element as? JsonPrimitive
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        if (!primitive.isString) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        return primitive.content
    }

    private fun optionalString(obj: JsonObject, key: String): String? {
        val element = obj[key] ?: return null
        if (element is JsonNull) {
            return null
        }
        val primitive = element as? JsonPrimitive
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        if (!primitive.isString) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        return primitive.content
    }

    private fun optionalLong(obj: JsonObject, key: String): Long? {
        val element = obj[key] ?: return null
        if (element is JsonNull) {
            return null
        }
        val primitive = element as? JsonPrimitive
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        if (primitive.isString) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        val value = primitive.content.toLongOrNull()
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        if (value < 0 || value > MAX_SAFE_INTEGER) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        return value
    }

    private fun parseHeaders(obj: JsonObject): Map<String, String> {
        val element = obj["headers"] as? JsonObject
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        val headers = LinkedHashMap<String, String>(element.size)
        for ((name, value) in element) {
            val primitive = value as? JsonPrimitive
                ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
            if (!primitive.isString) {
                throw FfiHostCallException(FfiHostStatus.PROTOCOL)
            }
            val text = primitive.content
            if (!isValidHeaderName(name) || !isValidHeaderValue(text)) {
                throw FfiHostCallException(FfiHostStatus.PROTOCOL)
            }
            headers[name] = text
        }
        return headers
    }

    private fun isValidHeaderName(name: String): Boolean =
        name.isNotEmpty() && name.all { it.code in 0x21..0x7e && it != ':' }

    private fun isValidHeaderValue(value: String): Boolean =
        value.none { it == '\r' || it == '\n' || it == '\u0000' }

    private fun normalizeHttpMethod(raw: String): String {
        val method = raw.trim().uppercase(Locale.ROOT)
        if (method.isEmpty() || !method.all { it in 'A'..'Z' }) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        return method
    }

    private fun buildUrl(origin: String, pathAndQuery: String): URL {
        if (!DpopProof.isValidRelativePath(pathAndQuery)) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        return try {
            URI(origin + pathAndQuery).toURL()
        } catch (_: Exception) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
    }

    private fun openConnection(url: URL, method: String): HttpURLConnection {
        val connection = url.openConnection() as? HttpURLConnection
            ?: throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        connection.useCaches = false
        connection.instanceFollowRedirects = false
        connection.connectTimeout = CONNECT_TIMEOUT_MS
        connection.readTimeout = READ_TIMEOUT_MS
        applyMethod(connection, method)
        return connection
    }

    private fun applyMethod(connection: HttpURLConnection, method: String) {
        if (method == "PATCH") {
            forceMethod(connection, method)
            return
        }
        try {
            connection.requestMethod = method
        } catch (_: ProtocolException) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
    }

    private fun forceMethod(connection: HttpURLConnection, method: String) {
        try {
            val field = HttpURLConnection::class.java.getDeclaredField("method")
            field.isAccessible = true
            field.set(connection, method)
        } catch (_: Exception) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
    }

    private fun restoreMethodIfNeeded(connection: HttpURLConnection, method: String) {
        val current = try {
            connection.requestMethod
        } catch (_: Exception) {
            null
        }
        if (current == method) {
            return
        }
        if (method == "PATCH" || current == null) {
            forceMethod(connection, method)
        } else {
            try {
                connection.requestMethod = method
            } catch (_: Exception) {
                forceMethod(connection, method)
            }
        }
    }

    private fun applyHeaders(
        connection: HttpURLConnection,
        headers: Map<String, String>,
        acceptJson: Boolean,
    ) {
        var hasAccept = false
        for ((name, value) in headers) {
            if (name.equals("accept", ignoreCase = true)) {
                hasAccept = true
            }
            connection.setRequestProperty(name, value)
        }
        if (acceptJson && !hasAccept) {
            connection.setRequestProperty("Accept", "application/json")
        }
    }

    private fun responseStatus(connection: HttpURLConnection): Int {
        val status = connection.responseCode
        if (status !in 100..599) {
            throw FfiHostCallException(FfiHostStatus.PROTOCOL)
        }
        return status
    }

    private fun responseHeaders(connection: HttpURLConnection): Map<String, String> {
        val fields = connection.headerFields ?: return emptyMap()
        val result = LinkedHashMap<String, String>()
        for ((rawName, values) in fields) {
            if (rawName == null) {
                continue
            }
            val name = rawName.lowercase(Locale.ROOT)
            if (name !in ALLOWED_RESPONSE_HEADERS) {
                continue
            }
            result[name] = values.joinToString(", ")
        }
        return result
    }

    private fun closeEmptyBody(connection: HttpURLConnection) {
        runCatching { connection.inputStream?.close() }
    }

    private fun readResponseBody(connection: HttpURLConnection, status: Int): String? {
        if (status == 204 || status == 304) {
            closeEmptyBody(connection)
            return null
        }
        val stream = if (status >= 400) connection.errorStream else connection.inputStream
        if (stream == null) {
            return null
        }
        return stream.use { input ->
            val output = ByteArrayOutputStream()
            val chunk = ByteArray(8192)
            while (true) {
                val read = input.read(chunk)
                if (read < 0) {
                    break
                }
                if (output.size() + read > MAX_EXECUTE_RESPONSE_BYTES) {
                    throw FfiHostCallException(FfiHostStatus.PROTOCOL)
                }
                output.write(chunk, 0, read)
            }
            val bytes = output.toByteArray()
            if (bytes.isEmpty()) null else String(bytes, Charsets.UTF_8)
        }
    }

    internal fun writeDownloadFile(
        target: File,
        source: InputStream,
        maxBytes: Long = MAX_TRANSFER_DOWNLOAD_BYTES,
    ) {
        val directory = target.parentFile
            ?: throw FfiHostCallException(FfiHostStatus.INTERNAL)
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw FfiHostCallException(FfiHostStatus.INTERNAL)
        }
        val temp = File(directory, ".${target.name}.${UUID.randomUUID()}.tmp")
        try {
            val output = try {
                FileOutputStream(temp)
            } catch (_: Exception) {
                throw FfiHostCallException(FfiHostStatus.INTERNAL)
            }
            output.use { sink ->
                val buffer = ByteArray(STREAM_BUFFER_BYTES)
                var total = 0L
                while (true) {
                    val read = try {
                        source.read(buffer)
                    } catch (error: SocketTimeoutException) {
                        throw error
                    } catch (_: IOException) {
                        throw FfiHostCallException(FfiHostStatus.NETWORK)
                    }
                    if (read < 0) {
                        break
                    }
                    total += read.toLong()
                    if (total > maxBytes) {
                        throw FfiHostCallException(FfiHostStatus.PROTOCOL)
                    }
                    try {
                        sink.write(buffer, 0, read)
                    } catch (_: IOException) {
                        throw FfiHostCallException(FfiHostStatus.INTERNAL)
                    }
                }
            }
            if (!temp.renameTo(target) && !(target.delete() && temp.renameTo(target))) {
                throw FfiHostCallException(FfiHostStatus.INTERNAL)
            }
        } catch (error: FfiHostCallException) {
            temp.delete()
            throw error
        } catch (error: SocketTimeoutException) {
            temp.delete()
            throw error
        } catch (_: Exception) {
            temp.delete()
            throw FfiHostCallException(FfiHostStatus.INTERNAL)
        }
    }

    private fun encodeHttpResponse(
        status: Int,
        headers: Map<String, String>,
        body: String?,
    ): ByteArray = buildJsonObject {
        put("status", status)
        put("headers", buildJsonObject {
            headers.forEach { (name, value) -> put(name, value) }
        })
        put("body", body?.let { JsonPrimitive(it) } ?: JsonNull)
    }.toString().toByteArray(Charsets.UTF_8)

    private const val MAX_SAFE_INTEGER = 9_007_199_254_740_991L
}
