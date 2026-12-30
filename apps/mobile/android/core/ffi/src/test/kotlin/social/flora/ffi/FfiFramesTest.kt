package social.flora.ffi

import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class FfiFramesTest {
    @Test
    fun `empty input yields no frames`() {
        assertTrue(FfiFrames.decode(ByteArray(0)).isEmpty())
    }

    @Test
    fun `decodes one frame`() {
        val bytes = encodeFrame(
            kind = 2,
            payload = "{\"status\":\"anonymous\"}",
            generation = 42,
            payloadVersion = 3,
        )
        assertEquals(
            listOf(
                FfiFrame(
                    kind = 2,
                    generation = 42,
                    payloadVersion = 3,
                    payload = "{\"status\":\"anonymous\"}",
                ),
            ),
            FfiFrames.decode(bytes),
        )
    }

    @Test
    fun `decodes concatenated frames in order`() {
        val bytes = encodeFrames(
            encodeFrame(kind = 1, payload = "a", generation = 1),
            encodeFrame(kind = 4, payload = "b", generation = 2),
        )
        val frames = FfiFrames.decode(bytes)
        assertEquals(listOf(1, 4), frames.map { it.kind })
        assertEquals(listOf("a", "b"), frames.map { it.payload })
    }

    @Test
    fun `rejects truncated envelope header`() {
        val bytes = ByteArray(FfiAbi.ENVELOPE_SIZE - 1)
        val error = assertThrows(IllegalArgumentException::class.java) {
            FfiFrames.decode(bytes)
        }
        assertTrue(error.message.orEmpty().contains("truncated envelope header"))
    }

    @Test
    fun `rejects truncated payload`() {
        val bytes = headerOnly(payloadLength = 10) + ByteArray(5)
        val error = assertThrows(IllegalArgumentException::class.java) {
            FfiFrames.decode(bytes)
        }
        assertTrue(error.message.orEmpty().contains("truncated payload"))
    }

    @Test
    fun `rejects unknown envelope version`() {
        val bytes = encodeFrame(
            kind = 1,
            payload = "{}",
            envelopeVersion = FfiAbi.ENVELOPE_VERSION + 1,
        )
        val error = assertThrows(IllegalArgumentException::class.java) {
            FfiFrames.decode(bytes)
        }
        assertTrue(error.message.orEmpty().contains("unknown envelope version 2"))
    }

    @Test
    fun `rejects payload length above MAX_PAYLOAD before reading payload`() {
        val bytes = headerOnly(payloadLength = FfiAbi.MAX_PAYLOAD + 1)
        val error = assertThrows(IllegalArgumentException::class.java) {
            FfiFrames.decode(bytes)
        }
        assertTrue(error.message.orEmpty().contains("out of range"))
    }

    @Test
    fun `rejects negative payload length`() {
        val bytes = headerOnly(payloadLength = -1)
        assertThrows(IllegalArgumentException::class.java) {
            FfiFrames.decode(bytes)
        }
    }

    private fun headerOnly(payloadLength: Int): ByteArray =
        ByteBuffer.allocate(FfiAbi.ENVELOPE_SIZE)
            .order(ByteOrder.nativeOrder())
            .putInt(FfiAbi.ENVELOPE_VERSION)
            .putInt(1)
            .putLong(0)
            .putInt(1)
            .putInt(payloadLength)
            .array()
}
