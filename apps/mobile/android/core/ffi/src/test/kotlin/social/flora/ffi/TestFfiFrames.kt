package social.flora.ffi

import java.nio.ByteBuffer
import java.nio.ByteOrder

internal fun encodeFrame(
    kind: Int,
    payload: String,
    generation: Long = 0,
    payloadVersion: Int = 1,
    envelopeVersion: Int = FfiAbi.ENVELOPE_VERSION,
): ByteArray {
    val payloadBytes = payload.toByteArray(Charsets.UTF_8)
    return ByteBuffer.allocate(FfiAbi.ENVELOPE_SIZE + payloadBytes.size)
        .order(ByteOrder.nativeOrder())
        .putInt(envelopeVersion)
        .putInt(kind)
        .putLong(generation)
        .putInt(payloadVersion)
        .putInt(payloadBytes.size)
        .put(payloadBytes)
        .array()
}

internal fun encodeFrames(vararg frames: ByteArray): ByteArray =
    frames.reduce { acc, bytes -> acc + bytes }
