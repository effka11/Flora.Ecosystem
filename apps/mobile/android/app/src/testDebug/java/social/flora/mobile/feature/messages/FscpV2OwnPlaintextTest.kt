package social.flora.mobile.feature.messages

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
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

    @Test
    fun `records own voice plaintext and rebuilds voice blocks for history`() {
        FscpV2OwnPlaintext.clear()
        val plaintext = Json.parseToJsonElement(
            """
            {
              "type": "blocks",
              "version": 2,
              "clientCreatedAt": "2026-12-28T11:30:00.000Z",
              "frankingKeyBase64Url": null,
              "blocks": [
                {
                  "kind": "voice",
                  "assetUuid": "01a2bc65-862d-5273-a383-c99e75d4a77a",
                  "durationMs": 2345,
                  "waveform": [0.15, 0.5],
                  "contentType": "audio/mp4",
                  "encryption": {
                    "version": 2,
                    "algorithm": "xchacha20-poly1305-stream",
                    "keyBase64Url": "k",
                    "headerBase64Url": "h",
                    "chunkSize": 65536,
                    "size": 66
                  }
                }
              ]
            }
            """.trimIndent(),
        ) as JsonObject
        val record = FscpV2OwnPlaintext.record(
            ownerUserUuid = owner,
            messageUuid = "m-voice",
            wire = "fscp2:VOICE",
            plaintext = plaintext,
            createdAt = "2026-12-28T11:30:00.000Z",
        )
        assertNotNull(record)
        assertNull(record!!.text)
        assertTrue(record.images.isEmpty())
        val voice = record.voices.single()
        assertEquals("01a2bc65-862d-5273-a383-c99e75d4a77a", voice.assetUuid)
        assertEquals("audio/mp4", voice.contentType)
        assertEquals(2345L, voice.durationMs)
        assertEquals(listOf(0.15f, 0.5f), voice.waveform)
        assertEquals(record, FscpV2OwnPlaintext.read(owner, wire = "fscp2:VOICE"))

        val message = FscpV2OwnPlaintext.toMessage(record)
        val block = (message["blocks"] as JsonArray).single() as JsonObject
        assertEquals("voice", (block["kind"] as JsonPrimitive).content)
        assertEquals("2345", (block["durationMs"] as JsonPrimitive).content)
        assertEquals("audio/mp4", (block["contentType"] as JsonPrimitive).content)
        assertEquals(2, (block["waveform"] as JsonArray).size)

        val normalized = normalizeFscpMessagePlaintextV2(message)
        val normalizedBlock = (normalized["blocks"] as JsonArray).single() as JsonObject
        assertEquals("voice", (normalizedBlock["kind"] as JsonPrimitive).content)
        assertEquals("2345", (normalizedBlock["durationMs"] as JsonPrimitive).content)
        assertEquals("audio/mp4", (normalizedBlock["contentType"] as JsonPrimitive).content)
        assertEquals(2, (normalizedBlock["waveform"] as JsonArray).size)
        assertNotNull(normalizedBlock["encryption"] as? JsonObject)
    }

    @Test
    fun `records own image plaintext and rebuilds image blocks for history`() {
        FscpV2OwnPlaintext.clear()
        val plaintext = Json.parseToJsonElement(
            """
            {
              "type": "blocks",
              "version": 2,
              "clientCreatedAt": "2026-12-28T11:24:51.232Z",
              "frankingKeyBase64Url": null,
              "blocks": [
                {
                  "kind": "image",
                  "assetUuid": "01a2bc65-862d-7273-a383-c99e75d4a77a",
                  "encryption": {
                    "version": 2,
                    "algorithm": "xchacha20-poly1305-stream",
                    "keyBase64Url": "k",
                    "headerBase64Url": "h",
                    "chunkSize": 65536,
                    "size": 66
                  }
                }
              ]
            }
            """.trimIndent(),
        ) as JsonObject
        val record = FscpV2OwnPlaintext.record(
            ownerUserUuid = owner,
            messageUuid = "m-img",
            wire = "fscp2:IMG",
            plaintext = plaintext,
            createdAt = "2026-12-28T11:24:51.232Z",
        )
        assertNotNull(record)
        assertNull(record!!.text)
        val image = record.images.single()
        assertEquals("01a2bc65-862d-7273-a383-c99e75d4a77a", image.assetUuid)
        assertEquals("image/x-flora-frc-i", image.contentType)
        assertEquals(record, FscpV2OwnPlaintext.read(owner, wire = "fscp2:IMG"))

        val message = FscpV2OwnPlaintext.toMessage(record)
        val block = (message["blocks"] as JsonArray).single() as JsonObject
        assertEquals("image", (block["kind"] as JsonPrimitive).content)
        assertEquals("image/x-flora-frc-i", (block["contentType"] as JsonPrimitive).content)
        val normalized = normalizeFscpMessagePlaintextV2(message)
        val normalizedBlock = (normalized["blocks"] as JsonArray).single() as JsonObject
        assertEquals("image", (normalizedBlock["kind"] as JsonPrimitive).content)
        assertNotNull(normalizedBlock["encryption"] as? JsonObject)

        assertNull(
            FscpV2OwnPlaintext.record(
                ownerUserUuid = owner,
                messageUuid = "m-empty",
                wire = "fscp2:EMPTY",
                plaintext = buildJsonObject {},
                createdAt = "2026-12-28T11:24:51.232Z",
            ),
        )
    }
}
