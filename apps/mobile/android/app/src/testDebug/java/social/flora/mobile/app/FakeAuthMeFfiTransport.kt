package social.flora.mobile.app

import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlinx.serialization.json.Json
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiTransport
import social.flora.ffi.FloraClientFfiNative
import social.flora.ffi.contracts.BridgeApiRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.ffi.contracts.CommandResultDto

/**
 * JVM fake of the FFI transport for auth-me cache tests in the app module. Answers every
 * `api.request` with a JSON 200 response and records the method/path of each call.
 */
internal class FakeAuthMeFfiTransport(
    private val respond: (BridgeHttpMethod, String) -> String = { _, _ -> ME_JSON },
) : FfiTransport {
    data class Call(val method: BridgeHttpMethod, val pathAndQuery: String)

    val calls = ArrayList<Call>()
    private val pending = ArrayDeque<ByteArray>()

    override fun available(): Boolean = true

    override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

    override fun subscribe(mask: Int): Long = 77L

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
        require(kind == FfiAbi.COMMAND_API_REQUEST) { "unexpected command kind $kind" }
        val dto = Json.decodeFromString(
            BridgeApiRequestDto.serializer(),
            String(requireNotNull(payload), Charsets.UTF_8),
        )
        calls += Call(dto.method, dto.pathAndQuery)
        enqueue(
            encodeFrame(
                FfiAbi.EVENT_API_RESPONSE,
                apiResponseJson(requestId, respond(dto.method, dto.pathAndQuery)),
            ),
            encodeFrame(FfiAbi.EVENT_COMMAND_COMPLETED, completedJson(requestId)),
        )
        FloraClientFfiNative.wakeHandler?.invoke()
        return FfiAbi.OK
    }

    override fun cancel(requestId: Long): Int = FfiAbi.OK

    override fun configureStateStore(path: String): Int = FfiAbi.OK

    private fun enqueue(vararg frames: ByteArray) {
        synchronized(pending) {
            pending.addLast(frames.reduce { acc, bytes -> acc + bytes })
        }
    }

    private fun apiResponseJson(requestId: Long, body: String): String =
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
                status = 200,
            ),
        )

    private fun completedJson(requestId: Long): String =
        Json.encodeToString(
            CommandResultDto.serializer(),
            CommandResultDto(
                requestId = requestId,
                status = BridgeCommandStatus.Ok,
                errorCode = null,
                error = null,
            ),
        )

    private fun encodeFrame(kind: Int, payload: String): ByteArray {
        val bytes = payload.toByteArray(Charsets.UTF_8)
        return ByteBuffer.allocate(FfiAbi.ENVELOPE_SIZE + bytes.size)
            .order(ByteOrder.nativeOrder())
            .putInt(FfiAbi.ENVELOPE_VERSION)
            .putInt(kind)
            .putLong(0L)
            .putInt(1)
            .putInt(bytes.size)
            .put(bytes)
            .array()
    }

    companion object {
        const val ME_JSON = """{"userUuid":"u-1","username":"alice","displayName":"Alice"}"""
    }
}
