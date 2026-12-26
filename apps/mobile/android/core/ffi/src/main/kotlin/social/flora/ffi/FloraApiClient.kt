package social.flora.ffi

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeHttpMethod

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
 * response diagnostics.
 */
class FloraApiClient(
    private val ffiClient: FfiClient,
    private val timeoutMs: Long = FfiClient.DEFAULT_COMMAND_TIMEOUT_MS,
    json: Json = DEFAULT_JSON,
) {
    @PublishedApi
    internal val json: Json = json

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

    suspend fun request(
        method: BridgeHttpMethod,
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiResult {
        if (!FloraApiPath.isValid(pathAndQuery)) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
        }
        val bodyText = if (body == null) {
            null
        } else {
            val encoded = try {
                json.encodeToString(JsonElement.serializer(), body)
            } catch (_: Exception) {
                return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
            }
            if (encoded.length > MAX_BODY_CODE_POINTS ||
                encoded.toByteArray(Charsets.UTF_8).size > FfiAbi.MAX_PAYLOAD
            ) {
                return ApiResult.Failure(ApiError(ApiErrorKind.OVERSIZED))
            }
            encoded
        }
        val requestId = ffiClient.nextRequestId()
        val request = try {
            BridgeApiRequestDto(
                body = bodyText,
                method = method,
                pathAndQuery = pathAndQuery,
                requestId = requestId,
            )
        } catch (_: IllegalArgumentException) {
            return ApiResult.Failure(ApiError(ApiErrorKind.INVALID_REQUEST))
        }
        return mapOutcome(ffiClient.apiRequest(request, timeoutMs = timeoutMs))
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

    suspend inline fun <reified T> putJson(
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiJsonResult<T> = decodeJson(put(pathAndQuery, body))

    suspend inline fun <reified T> patchJson(
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiJsonResult<T> = decodeJson(patch(pathAndQuery, body))

    suspend inline fun <reified T> deleteJson(
        pathAndQuery: String,
        body: JsonElement? = null,
    ): ApiJsonResult<T> = decodeJson(delete(pathAndQuery, body))

    private fun mapOutcome(outcome: ApiOutcome): ApiResult = when (outcome) {
        is ApiOutcome.Completed -> mapResponse(outcome.response)
        is ApiOutcome.Rejected -> ApiResult.Failure(mapRejection(outcome.errorCode))
        ApiOutcome.Cancelled -> ApiResult.Failure(ApiError(ApiErrorKind.CANCELLED))
        ApiOutcome.Unavailable -> ApiResult.Failure(ApiError(ApiErrorKind.UNAVAILABLE))
        ApiOutcome.TimedOut -> ApiResult.Failure(ApiError(ApiErrorKind.TIMEOUT))
    }

    private fun mapResponse(response: BridgeApiResponseDto): ApiResult.Response {
        val raw = response.body
        var parsed: JsonElement? = null
        var parseFailed = false
        if (raw != null) {
            try {
                parsed = json.parseToJsonElement(raw)
            } catch (_: Exception) {
                parseFailed = true
            }
        }
        return ApiResult.Response(
            status = response.status,
            headers = response.headers,
            rawBody = raw,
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

        val DEFAULT_JSON: Json = Json {
            ignoreUnknownKeys = true
            explicitNulls = false
        }
    }
}
