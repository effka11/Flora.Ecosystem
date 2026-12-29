package social.flora.ffi

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiTransferMetadataDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeHttpMethod

/**
 * Host sandbox seam for `api.download` (43): the host streams a response body into a host-owned
 * file registered by name and only the opaque handle crosses the bridge (`ffi_abi.md` §2.5).
 * `register` returns `null` when the sandbox is unavailable.
 */
interface ApiDownloadSandbox {
    fun register(name: String): String?

    fun resolve(handle: String): File?

    fun unregister(handle: String) = Unit
}

/**
 * Host sandbox seam for `api.upload` (42): the client writes a JSON request body into a
 * host-owned file registered by name and only the opaque handle crosses the bridge
 * (`ffi_abi.md` §2.5). `register` returns `null` when the sandbox is unavailable.
 */
interface ApiUploadSandbox {
    fun register(name: String): String?

    fun resolve(handle: String): File?

    fun unregister(handle: String) = Unit
}

/** Closed failure classes of [FloraApiClient]; raw bridge diagnostics are never exposed. */
enum class ApiErrorKind {
    /** Host HTTP failure (`FFI_HOST_ERROR`): network/timeout/protocol at the host boundary. */
    NETWORK,

    /** The command exceeded its timeout and was cancelled. */
    TIMEOUT,

    /** Command rejected by the core with a stable FFI code. */
    REJECTED,

    /** Request body or the response payload exceeds `FFI_MAX_PAYLOAD`. */
    OVERSIZED,

    /** The command was cancelled before completion. */
    CANCELLED,

    /** The native library is unavailable on this device. */
    UNAVAILABLE,

    /** Client-side path/body validation failed before any command was sent. */
    INVALID_REQUEST,

    /** Response body is present but is not valid JSON (or cannot be decoded). */
    INVALID_RESPONSE,

    /** HTTP response with a status outside 2xx. */
    HTTP,
}

/** Token-free failure descriptor; carries only closed kinds and numeric codes. */
data class ApiError(
    val kind: ApiErrorKind,
    val errorCode: Int? = null,
    val status: Int? = null,
)

/** Result of one authenticated API proxy call. */
sealed interface ApiResult {
    val status: Int?
    val headers: BridgeApiResponseHeadersDto?
    val rawBody: String?
    val body: JsonElement?
    val isSuccess: Boolean
    val error: ApiError?

    data class Response(
        override val status: Int,
        override val headers: BridgeApiResponseHeadersDto,
        override val rawBody: String?,
        override val body: JsonElement?,
        val parseFailed: Boolean = false,
    ) : ApiResult {
        override val isSuccess: Boolean get() = status in 200..299 && !parseFailed

        override val error: ApiError?
            get() = when {
                status !in 200..299 -> ApiError(ApiErrorKind.HTTP, status = status)
                parseFailed -> ApiError(ApiErrorKind.INVALID_RESPONSE, status = status)
                else -> null
            }
    }

    data class Failure(override val error: ApiError) : ApiResult {
        override val status: Int? get() = error.status
        override val headers: BridgeApiResponseHeadersDto? get() = null
        override val rawBody: String? get() = null
        override val body: JsonElement? get() = null
        override val isSuccess: Boolean get() = false
    }
}

/** Result of [FloraApiClient.getJson] and friends: a decoded typed body or a closed error. */
sealed interface ApiJsonResult<out T> {
    data class Success<T>(
        val value: T,
        val status: Int,
        val headers: BridgeApiResponseHeadersDto,
    ) : ApiJsonResult<T>

    data class Failure(
        val error: ApiError,
        val status: Int? = error.status,
        val headers: BridgeApiResponseHeadersDto? = null,
    ) : ApiJsonResult<Nothing>
}

/** Validation of the origin-less relative `pathAndQuery` accepted by the API proxy. */
object FloraApiPath {
    const val MAX_LENGTH = 2048

    /**
     * Accepts only printable ASCII relative paths starting with a single `/`:
     * no origin, protocol-relative authority, whitespace, control characters,
     * backslashes, fragments or dot segments.
     */
    fun isValid(pathAndQuery: String): Boolean {
        if (pathAndQuery.length !in 1..MAX_LENGTH) return false
        if (!pathAndQuery.startsWith("/")) return false
        if (pathAndQuery.startsWith("//")) return false
        for (char in pathAndQuery) {
            val code = char.code
            if (code !in 0x21..0x7E) return false
        }
        if (pathAndQuery.contains('\\') || pathAndQuery.contains('#')) return false
        if (pathAndQuery.contains("://")) return false
        val pathPart = pathAndQuery.substringBefore('?')
        if (pathPart.isEmpty() || pathPart.startsWith("//")) return false
        val segments = pathPart.substring(1).split('/')
        if (segments.any { it.isEmpty() || it == "." || it == ".." }) return false
        return true
    }
}

/**
 * Kotlin client over the `api.request` bridge command (D1): the core attaches
 * Bearer/DPoP, refreshes single-flight and returns the allowlisted response.
 * This layer validates the relative path, encodes JSON bodies and maps every
 * transport outcome to a closed [ApiResult] without leaking tokens or raw
 * response diagnostics. Oversized GET responses and oversized request bodies
 * are streamed through the host sandbox (`api.download`/`api.upload`) instead
 * of crossing the bridge (K-011/K-012/K-011-R2).
 */
class FloraApiClient(
    private val ffiClient: FfiClient,
    private val timeoutMs: Long = FfiClient.DEFAULT_COMMAND_TIMEOUT_MS,
    json: Json = DEFAULT_JSON,
    private val downloadSandbox: ApiDownloadSandbox? = null,
    private val downloadTimeoutMs: Long = DOWNLOAD_TIMEOUT_MS,
    private val maxDownloadedBodyBytes: Long = MAX_DOWNLOADED_BODY_BYTES,
    private val uploadSandbox: ApiUploadSandbox? = null,
    private val uploadTimeoutMs: Long = UPLOAD_TIMEOUT_MS,
    private val clock: () -> Long = { System.nanoTime() / 1_000_000L },
) {
    @PublishedApi
    internal val json: Json = json
    private val authMeLock = Any()
    private var authMeCache: AuthMeCacheEntry? = null
    private var authMeInFlight: CompletableDeferred<ApiResult>? = null

    suspend fun get(pathAndQuery: String): ApiResult =
        request(BridgeHttpMethod.GET, pathAndQuery, body = null)

    suspend fun post(pathAndQuery: String, body: JsonElement? = null): ApiResult =
        request(BridgeHttpMethod.POST, pathAndQuery, body)

    suspend fun put(pathAndQuery: String, body: JsonElement? = null): ApiResult =
        request(BridgeHttpMethod.PUT, pathAndQuery, body)

    suspend fun patch(pathAndQuery: String, body: JsonElement? = null): ApiResult =
        request(BridgeHttpMethod.PATCH, pathAndQuery, body)

    suspend fun delete(pathAndQuery: String, body: JsonElement? = null): ApiResult =
        request(BridgeHttpMethod.DELETE, pathAndQuery, body)

    /**
     * Shared auth-me read: one in-flight request is shared by concurrent callers and a successful
     * 2xx response is reused for [AUTH_ME_TTL_MS]. The 15 s window covers one preload
     * PROFILE/SETTINGS pass plus menu/screen opens while bounding profile staleness; session
     * changes and profile mutations clear it through [invalidateAuthMe]. Failures are not cached;
     * [force] skips a cached response and joins an in-flight read when one exists.
     */
    suspend fun getAuthMe(force: Boolean = false): ApiResult {
        var owner = false
        val deferred: CompletableDeferred<ApiResult>
        synchronized(authMeLock) {
            val cached = authMeCache
            if (!force && cached != null && clock() < cached.expiresAtMs) {
                return cached.result
            }
            val existing = authMeInFlight
            if (existing != null) {
                deferred = existing
            } else {
                val created = CompletableDeferred<ApiResult>()
                authMeInFlight = created
                authMeCache = null
                deferred = created
                owner = true
            }
        }
        if (!owner) return deferred.await()
        return try {
            val result = get(AUTH_ME_PATH)
            synchronized(authMeLock) {
                if (authMeInFlight === deferred) {
                    if (result.isSuccess) {
                        authMeCache = AuthMeCacheEntry(result, clock() + AUTH_ME_TTL_MS)
                    }
                    authMeInFlight = null
                }
            }
            deferred.complete(result)
            result
        } catch (cancelled: CancellationException) {
            synchronized(authMeLock) {
                if (authMeInFlight === deferred) authMeInFlight = null
            }
            deferred.complete(ApiResult.Failure(ApiError(ApiErrorKind.CANCELLED)))
            throw cancelled
        } catch (failure: Throwable) {
            synchronized(authMeLock) {
                if (authMeInFlight === deferred) authMeInFlight = null
            }
            deferred.completeExceptionally(failure)
            throw failure
        }
    }

    /**
     * Clears the cached auth-me response and detaches any in-flight read so a late response
     * still completes waiting callers without writing into the cache.
     */
    fun invalidateAuthMe() {
        synchronized(authMeLock) {
            authMeCache = null
            authMeInFlight = null
        }
    }

    private data class AuthMeCacheEntry(
        val result: ApiResult,
        val expiresAtMs: Long,
    )

    /**
     * One authenticated request through `api.request`, with streaming fallbacks applied whenever
     * the bridge cannot carry the payload (K-011-R2):
     *  - a GET whose `api.response` exceeds `FFI_MAX_PAYLOAD` (`ApiErrorKind.OVERSIZED`) is
     *    retried through `api.download` into a host sandbox file (GET is idempotent);
     *  - a POST/PUT/PATCH/DELETE whose serialized `api.request` payload (envelope plus the
     *    JSON-escaped body) would exceed `FFI_MAX_PAYLOAD` is streamed through `api.upload` with
     *    the same method before anything is sent.
     * The huge-response path is only for GET: an oversized response to a mutation is never
     * replayed (the server may have applied it) and stays [ApiErrorKind.OVERSIZED]. Without a
     * configured sandbox, a refused handle or an unwritable file the original failure is
     * returned unchanged.
     */
    suspend fun request(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiResult {
        if (!FloraApiPath.isValid(pathAndQuery)) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
        }
        val oversized = ApiResult.Failure(ApiError(ApiErrorKind.OVERSIZED))
        return when (val prepared = prepareRequest(method, pathAndQuery, body)) {
            PreparedRequest.Failed -> ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
            PreparedRequest.TooLarge -> when (method) {
                BridgeHttpMethod.POST,
                BridgeHttpMethod.PUT,
                BridgeHttpMethod.PATCH,
                BridgeHttpMethod.DELETE,
                -> if (body == null) {
                    oversized
                } else {
                    uploadFallback(method, pathAndQuery, body, oversized)
                }
                else -> oversized
            }
            is PreparedRequest.Ok -> {
                val direct = mapOutcome(
                    ffiClient.apiRequest(prepared.request, timeoutMs = timeoutMs),
                )
                if (method == BridgeHttpMethod.GET && direct.isOversized()) {
                    downloadFallback(pathAndQuery, direct)
                } else {
                    direct
                }
            }
        }
    }

    /** Compatibility alias of [get]: the `api.download` fallback is built into [request] now. */
    suspend fun getOrDownload(pathAndQuery: String): ApiResult = get(pathAndQuery)

    /** Compatibility alias of [post]: the `api.upload` fallback is built into [request] now. */
    suspend fun postOrUpload(pathAndQuery: String, body: JsonElement? = null): ApiResult =
        post(pathAndQuery, body)

    private sealed interface PreparedRequest {
        data object Failed : PreparedRequest
        data object TooLarge : PreparedRequest
        data class Ok(val request: BridgeApiRequestDto) : PreparedRequest
    }

    /**
     * Builds the `api.request` command and measures the exact payload the bridge will carry:
     * the core enforces `FFI_MAX_PAYLOAD` on the serialized [BridgeApiRequestDto] (envelope plus
     * the JSON-escaped body), not on the raw body alone. Serialization uses
     * [FfiClient.STRICT_JSON], the configuration [FfiClient.apiRequest] encodes with, so
     * [PreparedRequest.Ok] is guaranteed to fit the bridge without re-encoding.
     */
    private fun prepareRequest(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement?,
    ): PreparedRequest {
        val bodyText = if (body == null) {
            null
        } else {
            val encoded = try {
                json.encodeToString(JsonElement.serializer(), body)
            } catch (_: Exception) {
                return PreparedRequest.Failed
            }
            if (encoded.codePointCount(0, encoded.length) > MAX_BODY_CODE_POINTS) {
                return PreparedRequest.TooLarge
            }
            encoded
        }
        val request = try {
            BridgeApiRequestDto(
                body = bodyText,
                method = method,
                pathAndQuery = pathAndQuery,
                requestId = ffiClient.nextRequestId(),
            )
        } catch (_: IllegalArgumentException) {
            return PreparedRequest.Failed
        }
        val payloadBytes = try {
            FfiClient.STRICT_JSON.encodeToString(BridgeApiRequestDto.serializer(), request)
                .toByteArray(Charsets.UTF_8).size
        } catch (_: Exception) {
            return PreparedRequest.Failed
        }
        if (payloadBytes > FfiAbi.MAX_PAYLOAD) {
            return PreparedRequest.TooLarge
        }
        return PreparedRequest.Ok(request)
    }

    private fun ApiResult.isOversized(): Boolean =
        this is ApiResult.Failure && error.kind == ApiErrorKind.OVERSIZED

    private suspend fun downloadFallback(pathAndQuery: String, original: ApiResult): ApiResult {
        if (downloadSandbox == null) return original
        val downloaded = getDownloaded(pathAndQuery)
        if (downloaded is ApiResult.Failure && downloaded.error.kind == ApiErrorKind.UNAVAILABLE) {
            return original
        }
        return downloaded
    }

    private suspend fun uploadFallback(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement,
        original: ApiResult,
    ): ApiResult {
        if (uploadSandbox == null) return original
        val uploaded = uploadBody(method, pathAndQuery, body)
        if (uploaded is ApiResult.Failure && uploaded.error.kind == ApiErrorKind.UNAVAILABLE) {
            return original
        }
        return uploaded
    }

    /**
     * Streams [body] through `api.upload`: the JSON-encoded body is written to a host sandbox
     * file, the core authorizes and streams it to [pathAndQuery] with [method] (the host applies
     * the metadata content type as `Content-Type`) and the outcome maps to the same [ApiResult]
     * shape as [request]. The file and handle are released on every outcome.
     */
    internal suspend fun uploadBody(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement,
    ): ApiResult {
        if (!FloraApiPath.isValid(pathAndQuery)) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
        }
        val sandbox = uploadSandbox
            ?: return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        val encoded = try {
            json.encodeToString(JsonElement.serializer(), body)
        } catch (_: Exception) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
        }
        val bytes = encoded.toByteArray(Charsets.UTF_8)
        val requestId = ffiClient.nextRequestId()
        val handle = sandbox.register("api-upload-$requestId")
            ?: return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        val file = sandbox.resolve(handle)
        if (file == null) {
            sandbox.unregister(handle)
            return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        }
        try {
            try {
                FileOutputStream(file).use { it.write(bytes) }
            } catch (_: IOException) {
                return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
            }
            val request = try {
                BridgeApiUploadRequestDto(
                    fileHandle = handle,
                    metadata = BridgeApiTransferMetadataDto(
                        contentLength = bytes.size.toLong(),
                        contentType = "application/json",
                        fileName = null,
                    ),
                    method = method,
                    pathAndQuery = pathAndQuery,
                    requestId = requestId,
                )
            } catch (_: IllegalArgumentException) {
                return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
            }
            return when (val outcome = ffiClient.apiUpload(request, timeoutMs = uploadTimeoutMs)) {
                is ApiOutcome.Completed -> mapResponse(outcome.response)
                is ApiOutcome.Rejected -> ApiResult.Failure(mapRejection(outcome.errorCode))
                ApiOutcome.Cancelled -> ApiResult.Failure(ApiError(ApiErrorKind.CANCELLED))
                ApiOutcome.Unavailable -> ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
                ApiOutcome.TimedOut -> ApiResult.Failure(ApiError(ApiErrorKind.TIMEOUT))
            }
        } finally {
            runCatching { file.delete() }
            sandbox.unregister(handle)
        }
    }

    /**
     * GET through `api.download`: the response bytes stream into a host sandbox file, are read
     * back up to [maxDownloadedBodyBytes] and mapped to the same [ApiResult] shape as [get].
     * A body above the bound is [ApiErrorKind.OVERSIZED]. A 2xx download with no readable file is
     * [ApiErrorKind.INVALID_RESPONSE]; a non-2xx download with no file keeps its status with a
     * null body, and an unreadable downloaded file is [ApiErrorKind.INVALID_RESPONSE]. The file
     * and handle are released on every outcome.
     */
    internal suspend fun getDownloaded(pathAndQuery: String): ApiResult {
        if (!FloraApiPath.isValid(pathAndQuery)) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
        }
        val sandbox = downloadSandbox
            ?: return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        val requestId = ffiClient.nextRequestId()
        val handle = sandbox.register("api-download-$requestId")
            ?: return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        val file = sandbox.resolve(handle)
        if (file == null) {
            sandbox.unregister(handle)
            return ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        }
        try {
            file.delete()
            val request = try {
                BridgeApiDownloadRequestDto(
                    fileHandle = handle,
                    metadata = BridgeApiTransferMetadataDto(
                        contentLength = null,
                        contentType = "application/json",
                        fileName = null,
                    ),
                    method = BridgeHttpMethod.GET,
                    pathAndQuery = pathAndQuery,
                    requestId = requestId,
                )
            } catch (_: IllegalArgumentException) {
                return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
            }
            return when (val outcome = ffiClient.apiDownload(request, timeoutMs = downloadTimeoutMs)) {
                is ApiOutcome.Completed -> readDownloadedResponse(outcome.response, file)
                is ApiOutcome.Rejected -> ApiResult.Failure(mapRejection(outcome.errorCode))
                ApiOutcome.Cancelled -> ApiResult.Failure(ApiError(ApiErrorKind.CANCELLED))
                ApiOutcome.Unavailable -> ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
                ApiOutcome.TimedOut -> ApiResult.Failure(ApiError(ApiErrorKind.TIMEOUT))
            }
        } finally {
            runCatching { file.delete() }
            sandbox.unregister(handle)
        }
    }

    private fun readDownloadedResponse(response: BridgeApiResponseDto, file: File): ApiResult {
        if (!file.isFile) {
            return if (response.status in 200..299) {
                ApiResult.Failure(ApiError(ApiErrorKind.INVALID_RESPONSE, status = response.status))
            } else {
                buildResponse(response.status, response.headers, rawBody = null)
            }
        }
        val bytes = try {
            readBounded(file, maxDownloadedBodyBytes)
        } catch (_: IOException) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_RESPONSE, status = response.status))
        } ?: return ApiResult.Failure(ApiError(ApiErrorKind.OVERSIZED))
        val rawBody = if (bytes.isEmpty() || response.status == 204 || response.status == 304) {
            null
        } else {
            String(bytes, Charsets.UTF_8)
        }
        return buildResponse(response.status, response.headers, rawBody)
    }

    private fun readBounded(file: File, limit: Long): ByteArray? {
        if (file.length() > limit) return null
        file.inputStream().use { input ->
            val output = ByteArrayOutputStream()
            val buffer = ByteArray(READ_BUFFER_BYTES)
            var total = 0L
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                total += read
                if (total > limit) return null
                output.write(buffer, 0, read)
            }
            return output.toByteArray()
        }
    }

    inline fun <reified T> decodeJson(result: ApiResult): ApiJsonResult<T> = when (result) {
        is ApiResult.Failure -> ApiJsonResult.Failure(result.error)
        is ApiResult.Response -> {
            if (result.status !in 200..299) {
                ApiJsonResult.Failure(
                    ApiError(ApiErrorKind.HTTP, status = result.status),
                    result.status,
                    result.headers,
                )
            } else if (result.parseFailed || result.body == null) {
                ApiJsonResult.Failure(
                    ApiError(ApiErrorKind.INVALID_RESPONSE, status = result.status),
                    result.status,
                    result.headers,
                )
            } else {
                try {
                    ApiJsonResult.Success(
                        value = json.decodeFromJsonElement<T>(result.body),
                        status = result.status,
                        headers = result.headers,
                    )
                } catch (_: Exception) {
                    ApiJsonResult.Failure(
                        ApiError(ApiErrorKind.INVALID_RESPONSE, status = result.status),
                        result.status,
                        result.headers,
                    )
                }
            }
        }
    }

    suspend inline fun <reified T> getJson(pathAndQuery: String): ApiJsonResult<T> =
        decodeJson(get(pathAndQuery))

    suspend inline fun <reified T> postJson(
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiJsonResult<T> = decodeJson(post(pathAndQuery, body))

    suspend inline fun <reified T> patchJson(
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiJsonResult<T> = decodeJson(patch(pathAndQuery, body))

    private fun mapOutcome(outcome: ApiOutcome): ApiResult = when (outcome) {
        is ApiOutcome.Completed -> mapResponse(outcome.response)
        is ApiOutcome.Rejected -> ApiResult.Failure(mapRejection(outcome.errorCode))
        ApiOutcome.Cancelled -> ApiResult.Failure(ApiError(ApiErrorKind.CANCELLED))
        ApiOutcome.Unavailable -> ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        ApiOutcome.TimedOut -> ApiResult.Failure(ApiError(ApiErrorKind.TIMEOUT))
    }

    private fun mapResponse(response: BridgeApiResponseDto): ApiResult.Response =
        buildResponse(response.status, response.headers, response.body)

    private fun buildResponse(
        status: Int,
        headers: BridgeApiResponseHeadersDto,
        rawBody: String?,
    ): ApiResult.Response {
        var parsed: JsonElement? = null
        var parseFailed = false
        if (rawBody != null) {
            try {
                parsed = json.parseToJsonElement(rawBody)
            } catch (_: Exception) {
                parseFailed = true
            }
        }
        return ApiResult.Response(
            status = status,
            headers = headers,
            rawBody = rawBody,
            body = parsed,
            parseFailed = parseFailed,
        )
    }

    private fun mapRejection(errorCode: Int?): ApiError = when (errorCode) {
        FfiAbi.PAYLOAD_TOO_LARGE -> ApiError(ApiErrorKind.OVERSIZED, errorCode = errorCode)
        FfiAbi.HOST_ERROR -> ApiError(ApiErrorKind.NETWORK, errorCode = errorCode)
        else -> ApiError(ApiErrorKind.REJECTED, errorCode = errorCode)
    }

    companion object {
        const val MAX_BODY_CODE_POINTS = 262_144
        const val MAX_DOWNLOADED_BODY_BYTES = 8L * 1024L * 1024L
        const val DOWNLOAD_TIMEOUT_MS = 60_000L
        const val UPLOAD_TIMEOUT_MS = 60_000L
        const val AUTH_ME_TTL_MS = 15_000L
        private const val AUTH_ME_PATH = "/api/auth/me"
        private const val READ_BUFFER_BYTES = 8 * 1024

        val DEFAULT_JSON: Json = Json {
            ignoreUnknownKeys = true
            explicitNulls = false
        }
    }
}
