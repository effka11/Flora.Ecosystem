package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.mobile.media.FSCP_MEDIA_STREAM_CHUNK_SIZE
import social.flora.mobile.media.FscpMediaEncryption

class FscpMediaPlaintextTest {
    private val streamEncryption = buildJsonObject {
        put("version", 2)
        put("algorithm", "xchacha20-poly1305-stream")
        put("keyBase64Url", "aMbdu1a1h548v7ZXc_bqMGHOXu1EBRmVLDX7RiFbPs4")
        put("headerBase64Url", "AHQYm23Jl1wn4Zy165Cp8OOqUCMBf0VM")
        put("chunkSize", 65536)
        put("size", 123456)
    }

    private val imageBlock = buildJsonObject {
        put("kind", "image")
        put("assetUuid", "01a2bc65-862d-7273-a383-c99e75d4a77a")
        put("contentType", "image/x-flora-frc-i")
        put("encryption", streamEncryption)
    }

    @Test
    fun `parses image blocks and text captions from plaintext blocks`() {
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(imageBlock)
                    add(
                        buildJsonObject {
                            put("kind", "text")
                            put("body", "  подпись  ")
                        },
                    )
                },
            )
        }
        val content = fscpPlaintextContent(plaintext.toString())!!
        assertEquals("подпись", content.text)
        val image = content.images.single()
        assertEquals("01a2bc65-862d-7273-a383-c99e75d4a77a", image.assetUuid)
        assertEquals("image/x-flora-frc-i", image.contentType)
        val encryption = image.encryption
        assertTrue(encryption is FscpMediaEncryption.XChaCha20StreamV2)
        encryption as FscpMediaEncryption.XChaCha20StreamV2
        assertEquals("aMbdu1a1h548v7ZXc_bqMGHOXu1EBRmVLDX7RiFbPs4", encryption.keyBase64Url)
        assertEquals("AHQYm23Jl1wn4Zy165Cp8OOqUCMBf0VM", encryption.headerBase64Url)
        assertEquals(FSCP_MEDIA_STREAM_CHUNK_SIZE, encryption.chunkSize)
        assertEquals(123456L, encryption.size)
    }

    @Test
    fun `parses aes-gcm image blocks and prefers the first text block`() {
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 1)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "image")
                            put("assetUuid", "asset-legacy")
                            put("contentType", "image/x-flora-frc-i")
                            put(
                                "encryption",
                                buildJsonObject {
                                    put("algorithm", "aes-gcm")
                                    put("keyBase64Url", "key")
                                    put("nonceBase64Url", "nonce")
                                },
                            )
                        },
                    )
                    add(buildJsonObject { put("kind", "text"); put("body", "first") })
                    add(buildJsonObject { put("kind", "text"); put("body", "second") })
                },
            )
        }
        val content = fscpPlaintextContent(plaintext.toString())!!
        assertEquals("first", content.text)
        assertEquals("asset-legacy", content.images.single().assetUuid)
        assertEquals(
            FscpMediaEncryption.AesGcm(keyBase64Url = "key", nonceBase64Url = "nonce"),
            content.images.single().encryption,
        )
    }

    @Test
    fun `image-only plaintext yields media preview state`() {
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put("blocks", buildJsonArray { add(imageBlock) })
        }
        val content = fscpPlaintextContent(plaintext.toString())!!
        assertNull(content.text)
        assertEquals(1, content.images.size)
        assertNull(fscpPreviewText(plaintext.toString()))
        assertEquals(FscpPreviewUiState.Media, fscpPreviewStateFromReceived(
            received(FscpV2ReceiveOutcome.Opened, plaintext.toString()),
        ))
        assertEquals("mobile.common.photo", FscpPreviewUiState.Media.placeholderKey)
    }

    @Test
    fun `wire image block without display fields defaults to FRI content type`() {
        val wireBlock = buildJsonObject {
            put("kind", "image")
            put("assetUuid", "01a2bc65-862d-7273-a383-c99e75d4a77a")
            put("encryption", streamEncryption)
        }
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put("blocks", buildJsonArray { add(wireBlock) })
            put("clientCreatedAt", "2025-12-20T12:00:00.000Z")
            put("frankingKeyBase64Url", kotlinx.serialization.json.JsonNull)
        }
        val content = fscpPlaintextContent(plaintext.toString())!!
        assertNull(content.text)
        val image = content.images.single()
        assertEquals("01a2bc65-862d-7273-a383-c99e75d4a77a", image.assetUuid)
        assertEquals("image/x-flora-frc-i", image.contentType)
        assertEquals(FscpPreviewUiState.Media, fscpPreviewStateFromReceived(
            received(FscpV2ReceiveOutcome.Opened, plaintext.toString()),
        ))
    }

    @Test
    fun `parses voice blocks with display fields and wire reader defaults`() {
        val local = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", "01a2bc65-862d-4273-a383-c99e75d4a77a")
                            put("durationMs", 2345)
                            put("waveform", buildJsonArray { add(JsonPrimitive(0.15)); add(JsonPrimitive(0.5)) })
                            put("contentType", "audio/mp4")
                            put("encryption", streamEncryption)
                        },
                    )
                },
            )
        }
        val content = fscpPlaintextContent(local.toString())!!
        assertNull(content.text)
        assertTrue(content.images.isEmpty())
        val voice = content.voices.single()
        assertEquals("01a2bc65-862d-4273-a383-c99e75d4a77a", voice.assetUuid)
        assertEquals("audio/mp4", voice.contentType)
        assertEquals(2345L, voice.durationMs)
        assertEquals(listOf(0.15f, 0.5f), voice.waveform)
        assertEquals(
            FscpPreviewUiState.Voice,
            fscpPreviewStateFromReceived(received(FscpV2ReceiveOutcome.Opened, local.toString())),
        )
        assertEquals("mobile.chat.composer.voice", FscpPreviewUiState.Voice.placeholderKey)
        assertEquals(FscpPreviewStatus.READY, FscpPreviewUiState.Voice.flowStatus)

        val wire = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", "01a2bc65-862d-4273-a383-c99e75d4a77a")
                            put("encryption", streamEncryption)
                        },
                    )
                },
            )
        }
        val wireVoice = fscpPlaintextContent(wire.toString())!!.voices.single()
        assertEquals("application/octet-stream", wireVoice.contentType)
        assertEquals(0L, wireVoice.durationMs)
        assertTrue(wireVoice.waveform.isEmpty())
        assertEquals("01a2bc65-862d-4273-a383-c99e75d4a77a", wireVoice.assetUuid)
    }

    @Test
    fun `builds strict wire blocks and richer local display blocks`() {
        val encryption = FscpMediaEncryption.XChaCha20StreamV2(
            keyBase64Url = "aMbdu1a1h548v7ZXc_bqMGHOXu1EBRmVLDX7RiFbPs4",
            headerBase64Url = "AHQYm23Jl1wn4Zy165Cp8OOqUCMBf0VM",
            chunkSize = FSCP_MEDIA_STREAM_CHUNK_SIZE,
            size = 10,
        )
        val image = FscpPlaintextImage(
            assetUuid = "01a2bc65-862d-4273-a383-c99e75d4a77a",
            contentType = "image/x-flora-frc-i",
            encryption = encryption,
        )
        val voice = FscpPlaintextVoice(
            assetUuid = "01a2bc65-862d-5273-a383-c99e75d4a77a",
            contentType = "audio/mp4",
            encryption = encryption,
            durationMs = 1500L,
            waveform = listOf(0.25f, 0.75f),
        )
        val outgoing = fscpBuildOutgoingBlockPlaintext(
            text = "  caption  ",
            images = listOf(image),
            voices = listOf(voice),
            clientCreatedAt = "2026-12-28T10:00:00.000Z",
        )

        assertEquals(setOf("type", "version", "blocks", "clientCreatedAt", "frankingKeyBase64Url"), outgoing.wire.keys)
        assertEquals(2, (outgoing.wire["version"] as JsonPrimitive).content.toInt())
        val wireBlocks = outgoing.wire["blocks"] as kotlinx.serialization.json.JsonArray
        assertEquals(3, wireBlocks.size)
        val wireImage = wireBlocks[1] as kotlinx.serialization.json.JsonObject
        assertEquals(setOf("kind", "assetUuid", "encryption"), wireImage.keys)
        val wireVoice = wireBlocks[2] as kotlinx.serialization.json.JsonObject
        assertEquals(setOf("kind", "assetUuid", "encryption"), wireVoice.keys)

        val localBlocks = outgoing.local["blocks"] as kotlinx.serialization.json.JsonArray
        val localImage = localBlocks[1] as kotlinx.serialization.json.JsonObject
        assertEquals("image/x-flora-frc-i", (localImage["contentType"] as JsonPrimitive).content)
        val localVoice = localBlocks[2] as kotlinx.serialization.json.JsonObject
        assertEquals("audio/mp4", (localVoice["contentType"] as JsonPrimitive).content)
        assertEquals("1500", (localVoice["durationMs"] as JsonPrimitive).content)
        assertEquals(2, (localVoice["waveform"] as kotlinx.serialization.json.JsonArray).size)

        val parsed = fscpPlaintextContent(outgoing.wire.toString())!!
        assertEquals("caption", parsed.text)
        assertEquals(1, parsed.images.size)
        assertEquals(1, parsed.voices.size)
        assertNull(fscpPlaintextContent(outgoing.wire.toString())!!.voices.single().durationMs.takeIf { it > 0 })
    }

    @Test
    fun `malformed blocks and encryptions are ignored`() {
        val badEncryption = buildJsonObject {
            put("version", 1)
            put("algorithm", "xchacha20-poly1305-stream")
            put("keyBase64Url", "key")
            put("headerBase64Url", "header")
            put("chunkSize", 32768)
            put("size", 10)
        }
        val plaintext = buildJsonObject {
            put("type", "blocks")
            put(
                "blocks",
                buildJsonArray {
                    add(
                        buildJsonObject {
                            put("kind", "image")
                            put("assetUuid", "asset-bad")
                            put("contentType", "image/x-flora-frc-i")
                            put("encryption", badEncryption)
                        },
                    )
                    add(
                        buildJsonObject {
                            put("kind", "voice")
                            put("assetUuid", "voice-1")
                            put("contentType", "audio/mp4")
                            put("durationMs", 1000)
                        },
                    )
                },
            )
        }
        val content = fscpPlaintextContent(plaintext.toString())!!
        assertNull(content.text)
        assertTrue(content.images.isEmpty())
        assertNull(fscpPlaintextContent("not json"))
        assertNull(fscpPlaintextContent(null))
        assertNull(fscpReadMediaEncryption(badEncryption))
    }

    private fun received(outcome: FscpV2ReceiveOutcome, plaintext: String?) = FscpV2ReceivedDto(
        requestId = 1L,
        outcome = outcome,
        plaintextJson = plaintext,
        rejection = null,
        identityVerdict = null,
        senderIdentity = null,
    )
}
