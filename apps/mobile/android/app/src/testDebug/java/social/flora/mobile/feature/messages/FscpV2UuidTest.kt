package social.flora.mobile.feature.messages

import java.util.UUID
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FscpV2UuidTest {
    @Test
    fun `newFscpV2UuidV7 encodes timestamp version and variant in the canonical lowercase form`() {
        val millis = 1_786_363_200_123L
        val random = byteArrayOf(
            0xAB.toByte(), 0x01, 0x12, 0x34, 0x56, 0x78, 0x9A.toByte(), 0xBC.toByte(),
            0xDE.toByte(), 0xF0.toByte(),
        )
        val id = newFscpV2UuidV7(nowMillis = millis, random = random)
        val timestampHex = String.format("%012x", millis)
        assertEquals(timestampHex.substring(0, 8) + "-" + timestampHex.substring(8, 12), id.substring(0, 13))
        assertEquals('7', id[14])
        assertEquals('b', id[15])
        assertEquals("7b01", id.substring(14, 18))
        assertEquals("9234", id.substring(19, 23))
        assertTrue(id == id.lowercase())
        val parsed = UUID.fromString(id)
        assertEquals(7, parsed.version())
        assertEquals(2, parsed.variant())
        assertEquals("56789abcdef0", id.substring(24, 36))
    }

    @Test
    fun `fresh message ids are distinct UUIDv7 values`() {
        val first = newFscpV2UuidV7()
        val second = newFscpV2UuidV7()
        assertNotEquals(first, second)
        assertEquals(7, UUID.fromString(first).version())
        assertEquals(7, UUID.fromString(second).version())
    }
}
