package social.flora.mobile.media

import java.io.File
import java.io.FileOutputStream
import java.util.UUID
import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import social.flora.platform.media.AuthMediaLoader
import social.flora.platform.media.MediaUploadResult

/** One uploaded §11 media asset: server UUID plus the client-side stream descriptor. */
data class FscpUploadedMediaV2(
    val assetUuid: String,
    val encryption: FscpMediaEncryption.XChaCha20StreamV2,
)

/**
 * Uploads §11 v2 media from the native composer: seals the plaintext with
 * `xchacha20-poly1305-stream`, posts the opaque stream to `POST /api/messaging/media-assets`
 * as multipart through [AuthMediaLoader.upload] (`api.upload` + host sandbox) and returns the
 * server UUIDv4 to bind as `assetUuid` in the message plaintext.
 *
 * The multipart staging file lives directly in [cacheDir] (the loader's upload root) and is
 * deleted on every outcome; keys and plaintext never leave the process except inside the
 * sealed stream.
 */
class FloraMediaV2Uploader(
    private val cacheDir: File,
    private val mediaLoader: AuthMediaLoader,
) {
    private val json = Json { ignoreUnknownKeys = true }

    suspend fun uploadImage(
        toUserUuid: String,
        friBytes: ByteArray,
    ): FscpUploadedMediaV2? = upload(
        kind = "image",
        toUserUuid = toUserUuid,
        contentType = FSCP_MEDIA_IMAGE_CONTENT_TYPE,
        durationMs = null,
        plaintext = friBytes,
        streamCap = FSCP_MEDIA_IMAGE_STREAM_CAP,
    )

    suspend fun uploadVoice(
        toUserUuid: String,
        audioBytes: ByteArray,
        durationMs: Long,
    ): FscpUploadedMediaV2? {
        if (durationMs <= 0L || durationMs > MAX_VOICE_DURATION_MS) return null
        return upload(
            kind = "voice",
            toUserUuid = toUserUuid,
            contentType = VOICE_CONTENT_TYPE,
            durationMs = durationMs,
            plaintext = audioBytes,
            streamCap = FSCP_MEDIA_VOICE_STREAM_CAP,
        )
    }

    private suspend fun upload(
        kind: String,
        toUserUuid: String,
        contentType: String,
        durationMs: Long?,
        plaintext: ByteArray,
        streamCap: Long,
    ): FscpUploadedMediaV2? {
        val recipient = canonicalFloraMediaUuid(toUserUuid) ?: return null
        if (plaintext.isEmpty()) return null
        if (!fscpMediaFitsStreamCapV2(plaintext.size.toLong(), streamCap)) return null
        val sealed = fscpSealMediaStreamV2(plaintext) ?: return null
        val boundary = "----FloraMedia${UUID.randomUUID().toString().replace("-", "")}"
        val staging = File(cacheDir, "media_upload_${UUID.randomUUID()}.bin")
        return try {
            if (!cacheDir.isDirectory && !cacheDir.mkdirs()) return null
            writeMultipart(
                target = staging,
                boundary = boundary,
                kind = kind,
                toUserUuid = recipient,
                contentType = contentType,
                durationMs = durationMs,
                stream = sealed.stream,
                encryption = sealed.encryption,
            )
            val upload = mediaLoader.upload(
                localPath = staging.path,
                pathAndQuery = MEDIA_ASSETS_PATH,
                contentType = "multipart/form-data; boundary=$boundary",
                fileName = "upload.bin",
                timeoutMs = UPLOAD_TIMEOUT_MS,
            ) as? MediaUploadResult.Success ?: return null
            val assetUuid = parseMediaAssetUuid(upload.response.body) ?: return null
            FscpUploadedMediaV2(assetUuid = assetUuid, encryption = sealed.encryption)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        } finally {
            runCatching { staging.delete() }
        }
    }

    private fun parseMediaAssetUuid(body: String?): String? {
        val raw = body?.trim().orEmpty()
        if (raw.isEmpty()) return null
        val obj = try {
            json.parseToJsonElement(raw) as? JsonObject
        } catch (_: IllegalArgumentException) {
            null
        } ?: return null
        val value = (obj["mediaAssetUuid"] as? JsonPrimitive)
            ?.takeIf { it.isString }
            ?.content
        val canonical = canonicalFloraMediaUuid(value) ?: return null
        // The §6.2 plaintext validator only accepts a lowercase canonical UUIDv4 asset id.
        if (canonical[14] != '4') return null
        return canonical
    }

    private fun writeMultipart(
        target: File,
        boundary: String,
        kind: String,
        toUserUuid: String,
        contentType: String,
        durationMs: Long?,
        stream: ByteArray,
        encryption: FscpMediaEncryption.XChaCha20StreamV2,
    ) {
        val descriptor = fscpMediaEncryptionUploadJson(encryption).toString()
        FileOutputStream(target).use { output ->
            fun field(name: String, value: String) {
                output.write("--$boundary\r\n".toByteArray(Charsets.UTF_8))
                output.write(
                    "Content-Disposition: form-data; name=\"$name\"\r\n\r\n".toByteArray(Charsets.UTF_8),
                )
                output.write(value.toByteArray(Charsets.UTF_8))
                output.write("\r\n".toByteArray(Charsets.UTF_8))
            }
            field("kind", kind)
            field("toUserUuid", toUserUuid)
            field("encryption", descriptor)
            if (durationMs != null) field("durationMs", durationMs.toString())
            field("contentType", contentType)
            output.write("--$boundary\r\n".toByteArray(Charsets.UTF_8))
            output.write(
                "Content-Disposition: form-data; name=\"file\"; filename=\"asset.bin\"\r\n"
                    .toByteArray(Charsets.UTF_8),
            )
            output.write("Content-Type: $contentType\r\n\r\n".toByteArray(Charsets.UTF_8))
            output.write(stream)
            output.write("\r\n--$boundary--\r\n".toByteArray(Charsets.UTF_8))
        }
    }

    private companion object {
        const val MEDIA_ASSETS_PATH = "/api/messaging/media-assets"
        const val VOICE_CONTENT_TYPE = "audio/mp4"
        const val MAX_VOICE_DURATION_MS = 30L * 60L * 1000L
        const val UPLOAD_TIMEOUT_MS = 120_000L
    }
}
