package social.flora.mobile.media

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** Full `encryption` block of one v2 media plaintext (wire and local copies). */
internal fun fscpMediaEncryptionJson(encryption: FscpMediaEncryption): JsonObject =
    when (encryption) {
        is FscpMediaEncryption.AesGcm -> buildJsonObject {
            put("algorithm", "aes-gcm")
            put("keyBase64Url", encryption.keyBase64Url)
            put("nonceBase64Url", encryption.nonceBase64Url)
        }
        is FscpMediaEncryption.XChaCha20StreamV2 -> buildJsonObject {
            put("version", 2)
            put("algorithm", "xchacha20-poly1305-stream")
            put("keyBase64Url", encryption.keyBase64Url)
            put("headerBase64Url", encryption.headerBase64Url)
            put("chunkSize", encryption.chunkSize)
            put("size", encryption.size)
        }
    }

/** Server-visible `encryption` descriptor of the v2 media upload (no key/header). */
internal fun fscpMediaEncryptionUploadJson(
    encryption: FscpMediaEncryption.XChaCha20StreamV2,
): JsonObject = buildJsonObject {
    put("version", 2)
    put("algorithm", "xchacha20-poly1305-stream")
    put("chunkSize", encryption.chunkSize)
    put("size", encryption.size)
}
