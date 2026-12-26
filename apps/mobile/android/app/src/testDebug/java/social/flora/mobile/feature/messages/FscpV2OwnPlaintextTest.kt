package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class FscpV2OwnPlaintextTest {
    private val owner = "11111111-1111-4111-8111-111111111111"

    @Test
    fun `records are read by message id and by wire prefix`() {
        FscpV2OwnPlaintext.clear()
        FscpV2OwnPlaintext.record(
            ownerUserUuid = " $owner ",
            messageUuid = " msg-1 ",
            wire = "fscp2:AAAA",
            text = "  hello  ",
            createdAt = "2026-12-18T10:00:00.000Z",
        )
        val byId = FscpV2OwnPlaintext.read(owner, messageUuid = "MSG-1")
        assertNotNull(byId)
        assertEquals("hello", byId!!.text)
        val byWire = FscpV2OwnPlaintext.read(owner.uppercase(), wire = "fscp2:AAAA")
        assertEquals(byId, byWire)
        assertNull(FscpV2OwnPlaintext.read(owner, wire = "fscp2:AAAB"))
        assertNull(FscpV2OwnPlaintext.read("22222222-2222-4222-8222-222222222222", wire = "fscp2:AAAA"))
    }

    @Test
    fun `blank fields are ignored and do not evict valid records`() {
        FscpV2OwnPlaintext.clear()
        FscpV2OwnPlaintext.record(owner, "m1", "fscp2:WIRE", "text", "2026-12-18T10:00:00.000Z")
        FscpV2OwnPlaintext.record(owner, "m2", "  ", "text", "2026-12-18T10:00:00.000Z")
        FscpV2OwnPlaintext.record(owner, "m3", "fscp2:WIRE", "", "2026-12-18T10:00:00.000Z")
        FscpV2OwnPlaintext.record("", "m4", "fscp2:WIRE", "text", "2026-12-18T10:00:00.000Z")
        assertNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m2"))
        assertNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m3"))
        assertNotNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m1"))
    }

    @Test
    fun `the wire index prefers the newest createdAt then messageUuid`() {
        FscpV2OwnPlaintext.clear()
        val wire = "fscp2:" + "A".repeat(120)
        FscpV2OwnPlaintext.record(owner, "m-old", wire, "old", "2026-12-18T09:00:00.000Z")
        FscpV2OwnPlaintext.record(owner, "m-new-b", wire, "new-b", "2026-12-18T10:00:00.000Z")
        FscpV2OwnPlaintext.record(owner, "m-new-a", wire, "new-a", "2026-12-18T10:00:00.000Z")
        val hit = FscpV2OwnPlaintext.read(owner, wire = wire)
        assertEquals("new-b", hit?.text)

        // A wire differing only past the 96-char index does not collide.
        val other = wire.take(FSCP_V2_OWN_PLAINTEXT_WIRE_PREFIX_CHARS) + "B"
        assertEquals("new-b", FscpV2OwnPlaintext.read(owner, wire = other)?.text)
        val distinct = "X" + wire.drop(1)
        assertNull(FscpV2OwnPlaintext.read(owner, wire = distinct))
    }

    @Test
    fun `each owner is capped and the oldest records are pruned`() {
        FscpV2OwnPlaintext.clear()
        for (index in 0 until FSCP_V2_OWN_PLAINTEXT_LIMIT + 5) {
            val stamp = "2026-12-18T10:00:00.${index.toString().padStart(3, '0')}Z"
            FscpV2OwnPlaintext.record(owner, "m-$index", "fscp2:W$index", "text-$index", stamp)
        }
        assertNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m-0"))
        assertNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m-4"))
        assertNotNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m-5"))
        assertEquals(
            "text-${FSCP_V2_OWN_PLAINTEXT_LIMIT + 4}",
            FscpV2OwnPlaintext.read(owner, messageUuid = "m-${FSCP_V2_OWN_PLAINTEXT_LIMIT + 4}")?.text,
        )
    }

    @Test
    fun `toMessage returns one text block and clear is owner scoped`() {
        FscpV2OwnPlaintext.clear()
        val record = FscpV2OwnPlaintextRecord(
            messageUuid = "m1",
            wirePrefix = "fscp2:WIRE",
            text = "body",
            createdAt = "2026-12-18T10:00:00.000Z",
        )
        val message = FscpV2OwnPlaintext.toMessage(record)
        assertEquals("blocks", (message["type"] as JsonPrimitive).content)
        assertEquals("1", (message["version"] as JsonPrimitive).content)
        val block = (message["blocks"] as JsonArray)[0] as JsonObject
        assertEquals("text", (block["kind"] as JsonPrimitive).content)
        assertEquals("body", (block["body"] as JsonPrimitive).content)

        FscpV2OwnPlaintext.record(owner, "m1", "fscp2:WIRE", "body", "2026-12-18T10:00:00.000Z")
        val otherOwner = "22222222-2222-4222-8222-222222222222"
        FscpV2OwnPlaintext.record(otherOwner, "m2", "fscp2:OTHER", "other", "2026-12-18T10:00:00.000Z")
        FscpV2OwnPlaintext.clear(owner)
        assertNull(FscpV2OwnPlaintext.read(owner, messageUuid = "m1"))
        assertNotNull(FscpV2OwnPlaintext.read(otherOwner, messageUuid = "m2"))
        FscpV2OwnPlaintext.clear()
        assertNull(FscpV2OwnPlaintext.read(otherOwner, messageUuid = "m2"))
    }
}
