package social.flora.mobile.feature.messages

import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.mobile.media.fscpMediaEncryptionJson

/**
 * Builds the two plaintext views of one outgoing v2 blocks message:
 *
 * - `wire` is the strict §6.2 shape the recipient devices validate: media blocks carry only
 *   `kind`, `assetUuid` and `encryption` (no display fields);
 * - `local` keeps `contentType`/`durationMs`/`waveform` for this device's own row and the
 *   encrypted history backup (the reader normalizes those display fields).
 */
internal fun fscpBuildOutgoingBlockPlaintext(
    text: String?,
    images: List<FscpPlaintextImage> = emptyList(),
    voices: List<FscpPlaintextVoice> = emptyList(),
    clientCreatedAt: String,
): FscpOutgoingPlaintext {
    val body = text?.trim()?.takeIf { it.isNotEmpty() }
    val wireBlocks = buildList<JsonObject> {
        if (body != null) add(textBlock(body))
        for (image in images) {
            add(buildJsonObject {
                put("kind", "image")
                put("assetUuid", image.assetUuid)
                put("encryption", fscpMediaEncryptionJson(image.encryption))
            })
        }
        for (voice in voices) {
            add(buildJsonObject {
                put("kind", "voice")
                put("assetUuid", voice.assetUuid)
                put("encryption", fscpMediaEncryptionJson(voice.encryption))
            })
        }
    }
    val localBlocks = buildList<JsonObject> {
        if (body != null) add(textBlock(body))
        for (image in images) {
            add(buildJsonObject {
                put("kind", "image")
                put("assetUuid", image.assetUuid)
                put("contentType", image.contentType)
                put("encryption", fscpMediaEncryptionJson(image.encryption))
            })
        }
        for (voice in voices) {
            add(buildJsonObject {
                put("kind", "voice")
                put("assetUuid", voice.assetUuid)
                put("durationMs", voice.durationMs)
                put("waveform", buildJsonArray { voice.waveform.forEach { add(JsonPrimitive(it)) } })
                put("contentType", voice.contentType)
                put("encryption", fscpMediaEncryptionJson(voice.encryption))
            })
        }
    }
    return FscpOutgoingPlaintext(
        wire = blocksPlaintextRoot(wireBlocks, clientCreatedAt),
        local = blocksPlaintextRoot(localBlocks, clientCreatedAt),
    )
}

private fun textBlock(body: String): JsonObject = buildJsonObject {
    put("kind", "text")
    put("body", body)
}

private fun blocksPlaintextRoot(blocks: List<JsonObject>, clientCreatedAt: String): JsonObject =
    buildJsonObject {
        put("type", "blocks")
        put("version", 2)
        put("blocks", buildJsonArray { blocks.forEach { add(it) } })
        put("clientCreatedAt", clientCreatedAt)
        put("frankingKeyBase64Url", JsonNull)
    }
