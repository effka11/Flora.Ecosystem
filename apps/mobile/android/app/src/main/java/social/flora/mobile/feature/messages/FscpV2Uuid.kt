package social.flora.mobile.feature.messages

import java.nio.ByteBuffer
import java.security.SecureRandom
import java.util.UUID

private val FSCP_V2_UUID_RANDOM = SecureRandom()

/**
 * RFC 9562 UUIDv7 for FSCP v2 message ids (`messageUuid`/`messageKeyId`, §5a/§8).
 *
 * 48-bit Unix milliseconds, version 7, RFC 4122 variant and 74 random bits, formatted as the
 * lowercase canonical UUID the core's exact wire parser requires (TS `uuid.v7` parity).
 */
internal fun newFscpV2UuidV7(
    nowMillis: Long = System.currentTimeMillis(),
    random: ByteArray = ByteArray(10).also(FSCP_V2_UUID_RANDOM::nextBytes),
): String {
    require(random.size >= 10) { "UUIDv7 needs 10 random bytes" }
    val bytes = ByteArray(16)
    val millis = nowMillis and 0xFFFF_FFFF_FFFFL
    bytes[0] = (millis ushr 40).toByte()
    bytes[1] = (millis ushr 32).toByte()
    bytes[2] = (millis ushr 24).toByte()
    bytes[3] = (millis ushr 16).toByte()
    bytes[4] = (millis ushr 8).toByte()
    bytes[5] = millis.toByte()
    bytes[6] = ((random[0].toInt() and 0x0F) or 0x70).toByte()
    bytes[7] = random[1]
    bytes[8] = ((random[2].toInt() and 0x3F) or 0x80).toByte()
    for (index in 3..9) {
        bytes[index + 6] = random[index]
    }
    val buffer = ByteBuffer.wrap(bytes)
    return UUID(buffer.long, buffer.long).toString()
}
