@file:OptIn(kotlin.io.encoding.ExperimentalEncodingApi::class)

package social.flora.mobile.feature.messages

import java.security.MessageDigest
import java.security.SecureRandom
import kotlin.io.encoding.Base64
import kotlin.math.abs
import kotlin.math.floor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.doubleOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import org.bouncycastle.crypto.generators.Argon2BytesGenerator
import org.bouncycastle.crypto.modes.ChaCha20Poly1305
import org.bouncycastle.crypto.params.AEADParameters
import org.bouncycastle.crypto.params.Argon2Parameters
import org.bouncycastle.crypto.params.KeyParameter

/** AAD domain of the history backup v2 outer record (`fscp_v2.md` §10.5). */
internal const val FSCP_V2_HISTORY_BACKUP_DOMAIN: String = "flora.messaging.history-backup.v2"
internal const val FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION: Int = 2
internal const val FSCP_V2_MAX_HISTORY_BACKUP_BYTES: Int = 8 * 1024 * 1024
internal const val FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES: Int = 4 * 1024 * 1024
internal const val FSCP_V2_MAX_HISTORY_ENTRIES: Int = 4096
internal const val FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB: Int = 65_536
internal const val FSCP_V2_HISTORY_KDF_MIN_ITERATIONS: Int = 3
internal const val FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB: Int = 262_144
internal const val FSCP_V2_HISTORY_KDF_MAX_ITERATIONS: Int = 16
internal const val FSCP_V2_HISTORY_KDF_PARALLELISM: Int = 1
internal const val FSCP_V2_HISTORY_SALT_BYTES: Int = 16
internal const val FSCP_V2_HISTORY_KEY_BYTES: Int = 32
internal const val FSCP_V2_HISTORY_NONCE_BYTES: Int = 24
internal const val FSCP_V2_HISTORY_KDF_NAME: String = "argon2id"
internal const val FSCP_V2_HISTORY_AEAD_NAME: String = "xchacha20-poly1305"
private const val FSCP_V2_MAX_SAFE_INTEGER: Long = 9_007_199_254_740_991L
private const val FSCP_MEDIA_STREAM_CHUNK_SIZE: Long = 65_536L

internal enum class FscpHistoryBackupErrorCode(val wire: String) {
    MALFORMED_RECORD("malformed_record"),
    UNSUPPORTED_VERSION("unsupported_version"),
    KDF_NOT_ALLOWED("kdf_not_allowed"),
    TOO_LARGE("too_large"),
    DECRYPT_FAILED("decrypt_failed"),
    MALFORMED_PLAINTEXT("malformed_plaintext"),
    LIMIT_EXCEEDED("limit_exceeded"),
    OWNER_MISMATCH("owner_mismatch"),
    EPOCH_MISMATCH("epoch_mismatch"),
}

/** Closed failure of history-backup sealing/opening/validation. */
internal class FscpHistoryBackupException(
    val code: FscpHistoryBackupErrorCode,
    message: String = code.wire,
) : Exception(message)

internal data class FscpHistoryBackupKdf(
    val name: String,
    val memoryKiB: Int,
    val iterations: Int,
    val parallelism: Int,
    val saltBase64Url: String,
) {
    fun toJson(): JsonObject = buildJsonObject {
        put("name", name)
        put("memoryKiB", memoryKiB)
        put("iterations", iterations)
        put("parallelism", parallelism)
        put("saltBase64Url", saltBase64Url)
    }
}

internal data class FscpHistoryBackupAead(
    val name: String,
    val nonceBase64Url: String,
) {
    fun toJson(): JsonObject = buildJsonObject {
        put("name", name)
        put("nonceBase64Url", nonceBase64Url)
    }
}

internal data class FscpHistoryBackupEntry(
    val wireHashBase64Url: String,
    val createdAt: String,
    val plaintext: JsonObject,
) {
    fun toJson(): JsonObject = buildJsonObject {
        put("wireHashBase64Url", wireHashBase64Url)
        put("createdAt", createdAt)
        put("plaintext", plaintext)
    }
}

internal data class FscpHistoryBackupPlaintext(
    val version: Int,
    val userUuid: String,
    val primaryKeyEpochId: String,
    val entries: List<FscpHistoryBackupEntry>,
) {
    fun toJson(): JsonObject = buildJsonObject {
        put("version", version)
        put("userUuid", userUuid)
        put("primaryKeyEpochId", primaryKeyEpochId)
        put("entries", buildJsonArray { entries.forEach { add(it.toJson()) } })
    }
}

internal data class FscpHistoryBackupRecord(
    val version: Int,
    val historyFormatVersion: Int,
    val historyRevision: Long,
    val historyBackupKeyId: String,
    val userUuid: String,
    val primaryKeyEpochId: String,
    val kdf: FscpHistoryBackupKdf,
    val aead: FscpHistoryBackupAead,
    val ciphertextBase64Url: String,
    val createdAt: String,
    val updatedAt: String,
) {
    fun toJson(): JsonObject = buildJsonObject {
        put("version", version)
        put("historyFormatVersion", historyFormatVersion)
        put("historyRevision", historyRevision)
        put("historyBackupKeyId", historyBackupKeyId)
        put("userUuid", userUuid)
        put("primaryKeyEpochId", primaryKeyEpochId)
        put("kdf", kdf.toJson())
        put("aead", aead.toJson())
        put("ciphertextBase64Url", ciphertextBase64Url)
        put("createdAt", createdAt)
        put("updatedAt", updatedAt)
    }
}

internal data class FscpHistoryBackupKeyMaterial(
    val keyBase64Url: String,
    val kdf: FscpHistoryBackupKdf,
) {
    fun toJson(): JsonObject = buildJsonObject {
        put("keyBase64Url", keyBase64Url)
        put("kdf", kdf.toJson())
    }

    /** Never expose the derived key through logs or object interpolation. */
    override fun toString(): String =
        "FscpHistoryBackupKeyMaterial(keyBase64Url=<redacted>, kdf=$kdf)"
}

internal data class FscpHistoryBackupOpened(
    val record: FscpHistoryBackupRecord,
    val plaintext: FscpHistoryBackupPlaintext,
)

private val HISTORY_UUID_LOWER_RE =
    Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")
private val HISTORY_BASE64URL_RE = Regex("^[A-Za-z0-9_-]+$")
private val HISTORY_RECORD_KEYS = setOf(
    "version",
    "historyFormatVersion",
    "historyRevision",
    "historyBackupKeyId",
    "userUuid",
    "primaryKeyEpochId",
    "kdf",
    "aead",
    "ciphertextBase64Url",
    "createdAt",
    "updatedAt",
)
private val HISTORY_KDF_KEYS = setOf(
    "name",
    "memoryKiB",
    "iterations",
    "parallelism",
    "saltBase64Url",
)
private val HISTORY_AEAD_KEYS = setOf("name", "nonceBase64Url")
private val HISTORY_PLAINTEXT_KEYS = setOf("version", "userUuid", "primaryKeyEpochId", "entries")
private val HISTORY_ENTRY_KEYS = setOf("wireHashBase64Url", "createdAt", "plaintext")
private val HISTORY_KEY_MATERIAL_KEYS = setOf("keyBase64Url", "kdf")

private val HistoryBase64Url: Base64 =
    Base64.UrlSafe.withPadding(Base64.PaddingOption.ABSENT_OPTIONAL)

internal fun fscpHistoryBase64Url(bytes: ByteArray): String =
    HistoryBase64Url.encode(bytes)

internal fun fscpHistoryFromBase64Url(value: String): ByteArray =
    HistoryBase64Url.decode(value)

private fun JsonElement?.asJsonStringOrNull(): String? {
    val primitive = this as? JsonPrimitive ?: return null
    if (primitive is JsonNull || !primitive.isString) return null
    return primitive.content
}

private fun JsonObject.stringValue(name: String): String? = this[name].asJsonStringOrNull()

private fun JsonElement?.asJsonLongOrNull(): Long? {
    val primitive = this as? JsonPrimitive ?: return null
    if (primitive is JsonNull || primitive.isString) return null
    return primitive.longOrNull
}

private fun JsonElement?.asJsonIntOrNull(): Int? {
    val primitive = this as? JsonPrimitive ?: return null
    if (primitive is JsonNull || primitive.isString) return null
    return primitive.intOrNull
}

private fun JsonElement?.asJsonNumberOrNull(): JsonPrimitive? {
    val primitive = this as? JsonPrimitive ?: return null
    if (primitive is JsonNull || primitive.isString) return null
    if (primitive.doubleOrNull == null) return null
    return primitive
}

private fun requireExactKeys(
    obj: JsonObject,
    expected: Set<String>,
    code: FscpHistoryBackupErrorCode,
    what: String,
) {
    if (obj.size != expected.size || obj.keys.any { it !in expected }) {
        throw FscpHistoryBackupException(code, "$what has unexpected fields.")
    }
}

private fun isLowerHistoryUuid(value: String?): Boolean =
    value != null && HISTORY_UUID_LOWER_RE.matches(value)

private fun requireLowerUuid(
    value: JsonElement?,
    field: String,
    code: FscpHistoryBackupErrorCode = FscpHistoryBackupErrorCode.MALFORMED_RECORD,
): String {
    val text = value.asJsonStringOrNull()
    if (!isLowerHistoryUuid(text)) {
        throw FscpHistoryBackupException(code, "$field must be a lowercase UUID.")
    }
    return text!!
}

private fun requireTimestamp(
    value: JsonElement?,
    field: String,
    code: FscpHistoryBackupErrorCode = FscpHistoryBackupErrorCode.MALFORMED_RECORD,
): String {
    val text = value.asJsonStringOrNull()
    if (text == null || text.isEmpty() || text.length > 64 || text.trim() != text) {
        throw FscpHistoryBackupException(code, "$field must be a non-empty timestamp string.")
    }
    return text
}

private fun decodeStrictHistoryBase64Url(
    value: JsonElement?,
    field: String,
    code: FscpHistoryBackupErrorCode,
): ByteArray {
    val text = value.asJsonStringOrNull()
    if (text == null || !HISTORY_BASE64URL_RE.matches(text) || text.length % 4 == 1) {
        throw FscpHistoryBackupException(code, "$field must be unpadded base64url.")
    }
    return try {
        fscpHistoryFromBase64Url(text)
    } catch (_: IllegalArgumentException) {
        throw FscpHistoryBackupException(code, "$field must be unpadded base64url.")
    }
}

internal fun decodeStrictHistoryBase64UrlOrNull(
    value: JsonElement?,
    expectedBytes: Int,
    canonical: Boolean = false,
): ByteArray? {
    val text = value.asJsonStringOrNull() ?: return null
    if (text.isEmpty() || !HISTORY_BASE64URL_RE.matches(text) || text.length % 4 == 1) return null
    val bytes = try {
        fscpHistoryFromBase64Url(text)
    } catch (_: IllegalArgumentException) {
        return null
    }
    if (bytes.size != expectedBytes) return null
    if (canonical && fscpHistoryBase64Url(bytes) != text) return null
    return bytes
}

private fun canonicalJsonString(value: String): String {
    val out = StringBuilder(value.length + 2)
    out.append('"')
    var index = 0
    while (index < value.length) {
        val char = value[index]
        when {
            char == '"' -> out.append("\\\"")
            char == '\\' -> out.append("\\\\")
            char == '\b' -> out.append("\\b")
            char == '\u000C' -> out.append("\\f")
            char == '\n' -> out.append("\\n")
            char == '\r' -> out.append("\\r")
            char == '\t' -> out.append("\\t")
            char.code < 0x20 -> out.append("\\u").append(char.code.toString(16).padStart(4, '0'))
            Character.isHighSurrogate(char) -> {
                if (index + 1 < value.length && Character.isLowSurrogate(value[index + 1])) {
                    out.append(char).append(value[index + 1])
                    index += 1
                } else {
                    out.append("\\u").append(char.code.toString(16).padStart(4, '0'))
                }
            }
            Character.isLowSurrogate(char) ->
                out.append("\\u").append(char.code.toString(16).padStart(4, '0'))
            else -> out.append(char)
        }
        index += 1
    }
    out.append('"')
    return out.toString()
}

private fun canonicalJsonNumber(primitive: JsonPrimitive): String {
    val value = primitive.doubleOrNull ?: return primitive.content
    if (value.isFinite() && abs(value) <= FSCP_V2_MAX_SAFE_INTEGER.toDouble() && floor(value) == value) {
        return if (value == 0.0) "0" else value.toLong().toString()
    }
    return primitive.content
}

/** Canonical JSON for signing/size checks: sorted object keys, compact encoding. */
internal fun fscpHistoryCanonicalJson(value: JsonElement): String = when (value) {
    is JsonNull -> "null"
    is JsonObject -> {
        val keys = value.keys.sorted()
        val out = StringBuilder("{")
        keys.forEachIndexed { index, key ->
            if (index > 0) out.append(',')
            out.append(canonicalJsonString(key))
            out.append(':')
            out.append(fscpHistoryCanonicalJson(value.getValue(key)))
        }
        out.append('}')
        out.toString()
    }
    is JsonArray -> {
        val out = StringBuilder("[")
        value.forEachIndexed { index, item ->
            if (index > 0) out.append(',')
            out.append(fscpHistoryCanonicalJson(item))
        }
        out.append(']')
        out.toString()
    }
    is JsonPrimitive -> when {
        value.isString -> canonicalJsonString(value.content)
        value.booleanOrNull != null -> value.content
        else -> canonicalJsonNumber(value)
    }
}

private fun canonicalBytes(value: JsonElement): ByteArray =
    fscpHistoryCanonicalJson(value).toByteArray(Charsets.UTF_8)

private fun requireCanonicalSize(
    value: JsonElement,
    maxBytes: Int,
    code: FscpHistoryBackupErrorCode,
    what: String,
): Int {
    val bytes = try {
        canonicalBytes(value)
    } catch (_: Exception) {
        throw FscpHistoryBackupException(code, "$what is not canonical-encodable.")
    }
    if (bytes.size > maxBytes) {
        throw FscpHistoryBackupException(code, "$what exceeds the size limit.")
    }
    return bytes.size
}

internal fun validateKdf(raw: JsonObject?): FscpHistoryBackupKdf {
    val obj = raw ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
        "kdf must be an object.",
    )
    if (obj.stringValue("name") != FSCP_V2_HISTORY_KDF_NAME) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "kdf.name must be argon2id.",
        )
    }
    val memoryKiB = obj["memoryKiB"].asJsonIntOrNull()
    if (memoryKiB == null ||
        memoryKiB < FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB ||
        memoryKiB > FSCP_V2_HISTORY_KDF_MAX_MEMORY_KIB
    ) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "kdf.memoryKiB is outside the allowed window.",
        )
    }
    val iterations = obj["iterations"].asJsonIntOrNull()
    if (iterations == null ||
        iterations < FSCP_V2_HISTORY_KDF_MIN_ITERATIONS ||
        iterations > FSCP_V2_HISTORY_KDF_MAX_ITERATIONS
    ) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "kdf.iterations is outside the allowed window.",
        )
    }
    val parallelism = obj["parallelism"].asJsonIntOrNull()
    if (parallelism != FSCP_V2_HISTORY_KDF_PARALLELISM) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "kdf.parallelism must be 1.",
        )
    }
    val saltText = obj["saltBase64Url"].asJsonStringOrNull()
    val salt = decodeStrictHistoryBase64Url(
        obj["saltBase64Url"],
        "kdf.saltBase64Url",
        FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
    )
    if (salt.size != FSCP_V2_HISTORY_SALT_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "kdf.saltBase64Url must be 16 bytes.",
        )
    }
    if (saltText == null || fscpHistoryBase64Url(salt) != saltText) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "kdf.saltBase64Url must be canonical unpadded base64url.",
        )
    }
    return FscpHistoryBackupKdf(
        name = FSCP_V2_HISTORY_KDF_NAME,
        memoryKiB = memoryKiB,
        iterations = iterations,
        parallelism = parallelism,
        saltBase64Url = saltText,
    )
}

private fun parseKdfOrNull(raw: JsonElement?): FscpHistoryBackupKdf? {
    val obj = raw as? JsonObject ?: return null
    if (obj.size != HISTORY_KDF_KEYS.size || obj.keys.any { it !in HISTORY_KDF_KEYS }) return null
    return try {
        validateKdf(obj)
    } catch (_: FscpHistoryBackupException) {
        null
    }
}

private fun validateAead(raw: JsonObject?): FscpHistoryBackupAead {
    val obj = raw ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
        "aead must be an object.",
    )
    if (obj.stringValue("name") != FSCP_V2_HISTORY_AEAD_NAME) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "aead.name must be xchacha20-poly1305.",
        )
    }
    val nonce = decodeStrictHistoryBase64Url(
        obj["nonceBase64Url"],
        "aead.nonceBase64Url",
        FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
    )
    if (nonce.size != FSCP_V2_HISTORY_NONCE_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "aead.nonceBase64Url must be 24 bytes.",
        )
    }
    return FscpHistoryBackupAead(
        name = FSCP_V2_HISTORY_AEAD_NAME,
        nonceBase64Url = obj.stringValue("nonceBase64Url")!!,
    )
}

/** AAD line of a history backup v2 record (§10.5). */
internal fun buildHistoryBackupAadV2(
    userUuid: String,
    historyRevision: Long,
    historyBackupKeyId: String,
    primaryKeyEpochId: String,
    kdf: FscpHistoryBackupKdf,
    aeadName: String,
): String = listOf(
    FSCP_V2_HISTORY_BACKUP_DOMAIN,
    userUuid,
    historyRevision.toString(),
    historyBackupKeyId,
    primaryKeyEpochId,
    kdf.name,
    kdf.memoryKiB.toString(),
    kdf.iterations.toString(),
    kdf.parallelism.toString(),
    kdf.saltBase64Url,
    aeadName,
).joinToString(" | ")

private fun sha256(bytes: ByteArray): ByteArray =
    MessageDigest.getInstance("SHA-256").digest(bytes)

/** `b64u(SHA-256(UTF8(exact wire)))` — cross-device identity of one message. */
internal fun historyWireHashV2(wire: String): String {
    val trimmed = wire.trim()
    if (trimmed.isEmpty()) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "wire is empty.",
        )
    }
    return fscpHistoryBase64Url(sha256(trimmed.toByteArray(Charsets.UTF_8)))
}

private fun normalizeReplyRef(raw: JsonElement?): JsonObject? {
    val obj = raw as? JsonObject ?: return null
    val messageUuid = obj["messageUuid"].asJsonStringOrNull() ?: return null
    val authorDisplayName = obj["authorDisplayName"].asJsonStringOrNull() ?: return null
    val preview = obj["preview"].asJsonStringOrNull() ?: return null
    return buildJsonObject {
        put("messageUuid", messageUuid)
        put("authorDisplayName", authorDisplayName)
        put("preview", preview)
    }
}

private fun normalizeMediaEncryption(raw: JsonElement?): JsonObject? {
    val obj = raw as? JsonObject ?: return null
    when (obj.stringValue("algorithm")) {
        "aes-gcm" -> {
            val key = obj["keyBase64Url"].asJsonStringOrNull() ?: return null
            val nonce = obj["nonceBase64Url"].asJsonStringOrNull() ?: return null
            return buildJsonObject {
                put("algorithm", "aes-gcm")
                put("keyBase64Url", key)
                put("nonceBase64Url", nonce)
            }
        }
        "xchacha20-poly1305-stream" -> {
            if (obj["version"].asJsonLongOrNull() != 2L) return null
            val key = obj["keyBase64Url"].asJsonStringOrNull() ?: return null
            val header = obj["headerBase64Url"].asJsonStringOrNull() ?: return null
            if (obj["chunkSize"].asJsonLongOrNull() != FSCP_MEDIA_STREAM_CHUNK_SIZE) return null
            val size = obj["size"].asJsonLongOrNull() ?: return null
            if (size < 0L) return null
            return buildJsonObject {
                put("version", 2)
                put("algorithm", "xchacha20-poly1305-stream")
                put("keyBase64Url", key)
                put("headerBase64Url", header)
                put("chunkSize", FSCP_MEDIA_STREAM_CHUNK_SIZE)
                put("size", size)
            }
        }
        else -> return null
    }
}

/** Port of `normalizeFscpMessagePlaintext` (`products/fscp/ts/src/envelope.ts`). */
internal fun normalizeFscpMessagePlaintextV2(
    raw: JsonElement?,
    nowIso: () -> String = ::fscpV2NowIso,
): JsonObject {
    val obj = raw as? JsonObject ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
        "plaintext is malformed.",
    )
    if (obj.stringValue("type") == "text" && obj["body"].asJsonStringOrNull() != null) {
        val replyTo = normalizeReplyRef(obj["replyTo"])
        val clientCreatedAt = obj["clientCreatedAt"].asJsonStringOrNull() ?: nowIso()
        return buildJsonObject {
            put("type", "blocks")
            put("version", 1)
            put("blocks", buildJsonArray {
                add(buildJsonObject {
                    put("kind", "text")
                    put("body", obj["body"].asJsonStringOrNull()!!)
                })
            })
            put("clientCreatedAt", clientCreatedAt)
            if (replyTo != null) put("replyTo", replyTo)
        }
    }
    if (obj.stringValue("type") != "blocks") {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "plaintext is malformed.",
        )
    }
    val rawBlocks = obj["blocks"] as? JsonArray
        ?: throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "plaintext is malformed.",
        )
    val blocks = ArrayList<JsonObject>(rawBlocks.size)
    for (item in rawBlocks) {
        val block = item as? JsonObject ?: continue
        val kind = block.stringValue("kind")
        val body = block["body"].asJsonStringOrNull()
        if (kind == "text" && body != null) {
            blocks += buildJsonObject {
                put("kind", "text")
                put("body", body)
            }
            continue
        }
        val encryption = normalizeMediaEncryption(block["encryption"])
        if (kind == "voice" &&
            encryption != null &&
            block["assetUuid"].asJsonStringOrNull() != null &&
            block["durationMs"].asJsonNumberOrNull() != null &&
            block["contentType"].asJsonStringOrNull() != null
        ) {
            val waveform = (block["waveform"] as? JsonArray)
                ?.mapNotNull { it.asJsonNumberOrNull() }
                .orEmpty()
            blocks += buildJsonObject {
                put("kind", "voice")
                put("assetUuid", block["assetUuid"].asJsonStringOrNull()!!)
                put("durationMs", block["durationMs"].asJsonNumberOrNull()!!)
                put("waveform", buildJsonArray { waveform.forEach { add(it) } })
                put("contentType", block["contentType"].asJsonStringOrNull()!!)
                put("encryption", encryption)
            }
            continue
        }
        if (kind == "image" &&
            encryption != null &&
            block["assetUuid"].asJsonStringOrNull() != null &&
            block["contentType"].asJsonStringOrNull() != null
        ) {
            blocks += buildJsonObject {
                put("kind", "image")
                put("assetUuid", block["assetUuid"].asJsonStringOrNull()!!)
                put("contentType", block["contentType"].asJsonStringOrNull()!!)
                put("encryption", encryption)
            }
            continue
        }
        if (kind == "video" &&
            encryption != null &&
            block["assetUuid"].asJsonStringOrNull() != null &&
            block["contentType"].asJsonStringOrNull() != null
        ) {
            blocks += buildJsonObject {
                put("kind", "video")
                put("assetUuid", block["assetUuid"].asJsonStringOrNull()!!)
                put("contentType", block["contentType"].asJsonStringOrNull()!!)
                put("durationMs", block["durationMs"].asJsonNumberOrNull() ?: JsonPrimitive(0))
                put("width", block["width"].asJsonNumberOrNull() ?: JsonPrimitive(0))
                put("height", block["height"].asJsonNumberOrNull() ?: JsonPrimitive(0))
                put("encryption", encryption)
            }
            continue
        }
        if (kind != null && kind.isNotEmpty()) {
            blocks += buildJsonObject {
                put("kind", "unknown")
                put("originalKind", kind)
            }
        }
    }
    val replyTo = normalizeReplyRef(obj["replyTo"])
    val clientCreatedAt = obj["clientCreatedAt"].asJsonStringOrNull() ?: nowIso()
    return buildJsonObject {
        put("type", "blocks")
        put("version", 1)
        put("blocks", buildJsonArray { blocks.forEach { add(it) } })
        put("clientCreatedAt", clientCreatedAt)
        if (replyTo != null) put("replyTo", replyTo)
    }
}

private fun parseHistoryEntry(raw: JsonElement?): FscpHistoryBackupEntry {
    val obj = raw as? JsonObject ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
        "entry must be an object.",
    )
    requireExactKeys(obj, HISTORY_ENTRY_KEYS, FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT, "entry")
    val wireHash = decodeStrictHistoryBase64Url(
        obj["wireHashBase64Url"],
        "entry.wireHashBase64Url",
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
    )
    if (wireHash.size != 32) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "entry.wireHashBase64Url must be 32 bytes.",
        )
    }
    val rawWireHash = obj.stringValue("wireHashBase64Url")!!
    if (rawWireHash != fscpHistoryBase64Url(wireHash)) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "entry.wireHashBase64Url is not canonical.",
        )
    }
    val createdAt = requireTimestamp(
        obj["createdAt"],
        "entry.createdAt",
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
    )
    val plaintext = normalizeFscpMessagePlaintextV2(obj["plaintext"])
    return FscpHistoryBackupEntry(
        wireHashBase64Url = rawWireHash,
        createdAt = createdAt,
        plaintext = plaintext,
    )
}

internal fun validateHistoryBackupPlaintextV2(
    raw: JsonElement?,
    expectedUserUuid: String? = null,
    expectedPrimaryKeyEpochId: String? = null,
): FscpHistoryBackupPlaintext {
    val obj = raw as? JsonObject ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
        "history plaintext must be an object.",
    )
    requireExactKeys(
        obj,
        HISTORY_PLAINTEXT_KEYS,
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
        "history plaintext",
    )
    if (obj["version"].asJsonLongOrNull() != FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION.toLong()) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.UNSUPPORTED_VERSION,
            "history plaintext version must be 2.",
        )
    }
    val userUuid = requireLowerUuid(obj["userUuid"], "userUuid")
    val primaryKeyEpochId = requireLowerUuid(obj["primaryKeyEpochId"], "primaryKeyEpochId")
    if (expectedUserUuid != null && userUuid != expectedUserUuid.lowercase()) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.OWNER_MISMATCH,
            "history backup belongs to another account.",
        )
    }
    if (expectedPrimaryKeyEpochId != null &&
        primaryKeyEpochId != expectedPrimaryKeyEpochId.lowercase()
    ) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.EPOCH_MISMATCH,
            "history backup belongs to another primary epoch.",
        )
    }
    val rawEntries = obj["entries"] as? JsonArray
        ?: throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "entries must be an array.",
        )
    if (rawEntries.size > FSCP_V2_MAX_HISTORY_ENTRIES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.LIMIT_EXCEEDED,
            "history entry count exceeds the limit.",
        )
    }
    val entries = ArrayList<FscpHistoryBackupEntry>(rawEntries.size)
    val seen = HashSet<String>()
    for (item in rawEntries) {
        val entry = parseHistoryEntry(item)
        if (!seen.add(entry.wireHashBase64Url)) {
            throw FscpHistoryBackupException(
                FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
                "duplicate history entry.",
            )
        }
        entries += entry
    }
    return FscpHistoryBackupPlaintext(
        version = FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
        userUuid = userUuid,
        primaryKeyEpochId = primaryKeyEpochId,
        entries = entries,
    )
}

internal fun parseHistoryBackupRecordV2(raw: JsonElement?): FscpHistoryBackupRecord {
    val obj = raw as? JsonObject ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.MALFORMED_RECORD,
        "history record must be an object.",
    )
    requireExactKeys(
        obj,
        HISTORY_RECORD_KEYS,
        FscpHistoryBackupErrorCode.MALFORMED_RECORD,
        "history record",
    )
    if (obj["version"].asJsonLongOrNull() != FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION.toLong()) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.UNSUPPORTED_VERSION,
            "history record version must be 2.",
        )
    }
    if (obj["historyFormatVersion"].asJsonLongOrNull() !=
        FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION.toLong()
    ) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.UNSUPPORTED_VERSION,
            "historyFormatVersion must be 2.",
        )
    }
    val historyRevision = obj["historyRevision"].asJsonLongOrNull()
    if (historyRevision == null || historyRevision < 1L || historyRevision > FSCP_V2_MAX_SAFE_INTEGER) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "historyRevision must be a positive integer.",
        )
    }
    val historyBackupKeyId = requireLowerUuid(obj["historyBackupKeyId"], "historyBackupKeyId")
    val userUuid = requireLowerUuid(obj["userUuid"], "userUuid")
    val primaryKeyEpochId = requireLowerUuid(obj["primaryKeyEpochId"], "primaryKeyEpochId")
    val rawKdf = obj["kdf"] as? JsonObject ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.MALFORMED_RECORD,
        "kdf must be an object.",
    )
    requireExactKeys(rawKdf, HISTORY_KDF_KEYS, FscpHistoryBackupErrorCode.MALFORMED_RECORD, "kdf")
    val kdf = validateKdf(rawKdf)
    val rawAead = obj["aead"] as? JsonObject ?: throw FscpHistoryBackupException(
        FscpHistoryBackupErrorCode.MALFORMED_RECORD,
        "aead must be an object.",
    )
    requireExactKeys(rawAead, HISTORY_AEAD_KEYS, FscpHistoryBackupErrorCode.MALFORMED_RECORD, "aead")
    val aead = validateAead(rawAead)
    decodeStrictHistoryBase64Url(
        obj["ciphertextBase64Url"],
        "ciphertextBase64Url",
        FscpHistoryBackupErrorCode.MALFORMED_RECORD,
    )
    val createdAt = requireTimestamp(obj["createdAt"], "createdAt")
    val updatedAt = requireTimestamp(obj["updatedAt"], "updatedAt")
    requireCanonicalSize(
        obj,
        FSCP_V2_MAX_HISTORY_BACKUP_BYTES,
        FscpHistoryBackupErrorCode.TOO_LARGE,
        "history record",
    )
    return FscpHistoryBackupRecord(
        version = FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
        historyFormatVersion = FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
        historyRevision = historyRevision,
        historyBackupKeyId = historyBackupKeyId,
        userUuid = userUuid,
        primaryKeyEpochId = primaryKeyEpochId,
        kdf = kdf,
        aead = aead,
        ciphertextBase64Url = obj.stringValue("ciphertextBase64Url")!!,
        createdAt = createdAt,
        updatedAt = updatedAt,
    )
}

internal fun parseHistoryBackupKeyMaterialV2(raw: JsonElement?): FscpHistoryBackupKeyMaterial? {
    val obj = raw as? JsonObject ?: return null
    if (obj.size != HISTORY_KEY_MATERIAL_KEYS.size ||
        obj.keys.any { it !in HISTORY_KEY_MATERIAL_KEYS }
    ) {
        return null
    }
    val keyBase64Url = obj.stringValue("keyBase64Url") ?: return null
    val keyBytes = decodeStrictHistoryBase64UrlOrNull(obj["keyBase64Url"], FSCP_V2_HISTORY_KEY_BYTES, canonical = true)
        ?: return null
    if (fscpHistoryBase64Url(keyBytes) != keyBase64Url) return null
    val kdf = parseKdfOrNull(obj["kdf"]) ?: return null
    return FscpHistoryBackupKeyMaterial(keyBase64Url = keyBase64Url, kdf = kdf)
}

/** Deterministic default KDF of a brand-new history record (§10.5). */
internal fun defaultHistoryBackupKdfV2(
    ownerUserUuid: String,
    nowIso: () -> String = ::fscpV2NowIso,
): FscpHistoryBackupKdf {
    val owner = ownerUserUuid.trim().lowercase()
    if (!isLowerHistoryUuid(owner)) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "userUuid must be a lowercase UUID.",
        )
    }
    val digest = sha256(
        "flora.fscp.v2.history-backup.default-kdf.v1 | $owner".toByteArray(Charsets.UTF_8),
    )
    return FscpHistoryBackupKdf(
        name = FSCP_V2_HISTORY_KDF_NAME,
        memoryKiB = FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB,
        iterations = FSCP_V2_HISTORY_KDF_MIN_ITERATIONS,
        parallelism = FSCP_V2_HISTORY_KDF_PARALLELISM,
        saltBase64Url = fscpHistoryBase64Url(digest.copyOf(FSCP_V2_HISTORY_SALT_BYTES)),
    )
}

internal fun defaultRandomHistoryBackupKdfV2(): FscpHistoryBackupKdf {
    val salt = ByteArray(FSCP_V2_HISTORY_SALT_BYTES).also { SecureRandom().nextBytes(it) }
    return FscpHistoryBackupKdf(
        name = FSCP_V2_HISTORY_KDF_NAME,
        memoryKiB = FSCP_V2_HISTORY_KDF_MIN_MEMORY_KIB,
        iterations = FSCP_V2_HISTORY_KDF_MIN_ITERATIONS,
        parallelism = FSCP_V2_HISTORY_KDF_PARALLELISM,
        saltBase64Url = fscpHistoryBase64Url(salt),
    )
}

/** Derive the 32-byte history key from the account password and record KDF. */
internal suspend fun deriveHistoryBackupKeyV2(
    password: String,
    kdf: FscpHistoryBackupKdf,
): ByteArray {
    if (password.isEmpty()) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "account password is required.",
        )
    }
    val validated = try {
        validateKdf(kdf.toJson())
    } catch (error: FscpHistoryBackupException) {
        throw error
    }
    val salt = decodeStrictHistoryBase64Url(
        JsonPrimitive(validated.saltBase64Url),
        "kdf.saltBase64Url",
        FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
    )
    return withContext(Dispatchers.Default) {
        val passwordBytes = password.toByteArray(Charsets.UTF_8)
        try {
            val params = Argon2Parameters.Builder(Argon2Parameters.ARGON2_id)
                .withVersion(Argon2Parameters.ARGON2_VERSION_13)
                .withIterations(validated.iterations)
                .withMemoryAsKB(validated.memoryKiB)
                .withParallelism(validated.parallelism)
                .withSalt(salt)
                .build()
            val generator = Argon2BytesGenerator()
            generator.init(params)
            val output = ByteArray(FSCP_V2_HISTORY_KEY_BYTES)
            generator.generateBytes(passwordBytes, output)
            output
        } finally {
            passwordBytes.fill(0)
        }
    }
}

internal fun mergeHistoryBackupPlaintextV2(
    userUuid: String,
    primaryKeyEpochId: String,
    existing: List<FscpHistoryBackupEntry>,
    incoming: List<FscpHistoryBackupEntry>,
    maxEntries: Int = FSCP_V2_MAX_HISTORY_ENTRIES,
    maxPlaintextBytes: Int = FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES,
): FscpHistoryBackupPlaintext {
    val owner = userUuid.trim().lowercase()
    val epoch = primaryKeyEpochId.trim().lowercase()
    if (!isLowerHistoryUuid(owner)) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "userUuid must be a lowercase UUID.",
        )
    }
    if (!isLowerHistoryUuid(epoch)) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "primaryKeyEpochId must be a lowercase UUID.",
        )
    }
    val byHash = LinkedHashMap<String, FscpHistoryBackupEntry>()
    for (entry in existing) byHash[entry.wireHashBase64Url] = entry
    for (entry in incoming) {
        if (!byHash.containsKey(entry.wireHashBase64Url)) {
            byHash[entry.wireHashBase64Url] = entry
        }
    }
    val ordered = byHash.values.sortedWith(
        compareBy<FscpHistoryBackupEntry> { it.createdAt }
            .thenBy { it.wireHashBase64Url },
    )
    var kept = ordered.drop(maxOf(0, ordered.size - maxEntries))
    fun build(entries: List<FscpHistoryBackupEntry>) = FscpHistoryBackupPlaintext(
        version = FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
        userUuid = owner,
        primaryKeyEpochId = epoch,
        entries = entries,
    )
    while (kept.isNotEmpty() &&
        canonicalBytes(build(kept).toJson()).size > maxPlaintextBytes
    ) {
        kept = kept.drop(1)
    }
    return build(kept)
}

/** Build one validated history entry from an exact wire and its plaintext. */
internal fun buildHistoryBackupEntryV2(
    wire: String,
    plaintext: JsonElement?,
    createdAt: String? = null,
    nowIso: () -> String = ::fscpV2NowIso,
): FscpHistoryBackupEntry {
    val normalized = normalizeFscpMessagePlaintextV2(plaintext, nowIso)
    val explicit = createdAt?.trim().orEmpty()
    val plaintextCreatedAt = normalized.stringValue("clientCreatedAt")?.trim().orEmpty()
    val stamp = when {
        explicit.isNotEmpty() -> explicit
        plaintextCreatedAt.isNotEmpty() -> plaintextCreatedAt
        else -> nowIso()
    }
    requireTimestamp(
        JsonPrimitive(stamp),
        "createdAt",
        FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
    )
    return FscpHistoryBackupEntry(
        wireHashBase64Url = historyWireHashV2(wire),
        createdAt = stamp,
        plaintext = normalized,
    )
}

private fun hChaCha20(key: ByteArray, nonce16: ByteArray): ByteArray {
    require(key.size == 32)
    require(nonce16.size == 16)
    fun leInt(bytes: ByteArray, offset: Int): Int =
        (bytes[offset].toInt() and 0xFF) or
            ((bytes[offset + 1].toInt() and 0xFF) shl 8) or
            ((bytes[offset + 2].toInt() and 0xFF) shl 16) or
            ((bytes[offset + 3].toInt() and 0xFF) shl 24)

    fun writeLe(bytes: ByteArray, offset: Int, value: Int) {
        bytes[offset] = (value and 0xFF).toByte()
        bytes[offset + 1] = ((value ushr 8) and 0xFF).toByte()
        bytes[offset + 2] = ((value ushr 16) and 0xFF).toByte()
        bytes[offset + 3] = ((value ushr 24) and 0xFF).toByte()
    }

    val state = IntArray(16)
    state[0] = 0x61707865
    state[1] = 0x3320646e
    state[2] = 0x79622d32
    state[3] = 0x6b206574
    for (index in 0 until 8) state[4 + index] = leInt(key, index * 4)
    for (index in 0 until 4) state[12 + index] = leInt(nonce16, index * 4)

    fun quarterRound(a: Int, b: Int, c: Int, d: Int) {
        state[a] += state[b]
        state[d] = Integer.rotateLeft(state[d] xor state[a], 16)
        state[c] += state[d]
        state[b] = Integer.rotateLeft(state[b] xor state[c], 12)
        state[a] += state[b]
        state[d] = Integer.rotateLeft(state[d] xor state[a], 8)
        state[c] += state[d]
        state[b] = Integer.rotateLeft(state[b] xor state[c], 7)
    }

    repeat(10) {
        quarterRound(0, 4, 8, 12)
        quarterRound(1, 5, 9, 13)
        quarterRound(2, 6, 10, 14)
        quarterRound(3, 7, 11, 15)
        quarterRound(0, 5, 10, 15)
        quarterRound(1, 6, 11, 12)
        quarterRound(2, 7, 8, 13)
        quarterRound(3, 4, 9, 14)
    }
    val output = ByteArray(32)
    for (index in 0 until 4) {
        writeLe(output, index * 4, state[index])
        writeLe(output, 16 + index * 4, state[12 + index])
    }
    return output
}

internal fun xChaCha20Poly1305(
    encrypt: Boolean,
    key: ByteArray,
    nonce: ByteArray,
    aad: ByteArray,
    input: ByteArray,
): ByteArray {
    require(key.size == FSCP_V2_HISTORY_KEY_BYTES)
    require(nonce.size == FSCP_V2_HISTORY_NONCE_BYTES)
    val subkey = hChaCha20(key, nonce.copyOfRange(0, 16))
    val ietfNonce = ByteArray(12)
    System.arraycopy(nonce, 16, ietfNonce, 4, 8)
    val cipher = ChaCha20Poly1305()
    cipher.init(
        encrypt,
        AEADParameters(KeyParameter(subkey), 128, ietfNonce, aad),
    )
    val output = ByteArray(cipher.getOutputSize(input.size))
    val processed = cipher.processBytes(input, 0, input.size, output, 0)
    val finished = cipher.doFinal(output, processed)
    return if (processed + finished == output.size) {
        output
    } else {
        output.copyOf(processed + finished)
    }
}

internal fun sealHistoryBackupRecordV2(
    plaintext: FscpHistoryBackupPlaintext,
    key: ByteArray,
    historyRevision: Long,
    historyBackupKeyId: String,
    createdAt: String,
    updatedAt: String,
    kdf: FscpHistoryBackupKdf,
    nonce: ByteArray? = null,
    randomBytes: (Int) -> ByteArray = { length ->
        ByteArray(length).also { SecureRandom().nextBytes(it) }
    },
): FscpHistoryBackupRecord {
    if (key.size != FSCP_V2_HISTORY_KEY_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "history key must be 32 bytes.",
        )
    }
    if (historyRevision < 1L || historyRevision > FSCP_V2_MAX_SAFE_INTEGER) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "historyRevision must be a positive integer.",
        )
    }
    if (!isLowerHistoryUuid(historyBackupKeyId)) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "historyBackupKeyId must be a lowercase UUID.",
        )
    }
    val created = requireTimestamp(JsonPrimitive(createdAt), "createdAt")
    val updated = requireTimestamp(JsonPrimitive(updatedAt), "updatedAt")
    val validatedKdf = validateKdf(kdf.toJson())
    val validatedPlaintext = validateHistoryBackupPlaintextV2(
        plaintext.toJson(),
        expectedUserUuid = plaintext.userUuid,
        expectedPrimaryKeyEpochId = plaintext.primaryKeyEpochId,
    )
    val plaintextBytes = canonicalBytes(validatedPlaintext.toJson())
    if (plaintextBytes.size > FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.LIMIT_EXCEEDED,
            "history plaintext exceeds the size limit.",
        )
    }
    val effectiveNonce = nonce ?: randomBytes(FSCP_V2_HISTORY_NONCE_BYTES)
    if (effectiveNonce.size != FSCP_V2_HISTORY_NONCE_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "aead nonce must be 24 bytes.",
        )
    }
    val aad = buildHistoryBackupAadV2(
        userUuid = validatedPlaintext.userUuid,
        historyRevision = historyRevision,
        historyBackupKeyId = historyBackupKeyId,
        primaryKeyEpochId = validatedPlaintext.primaryKeyEpochId,
        kdf = validatedKdf,
        aeadName = FSCP_V2_HISTORY_AEAD_NAME,
    )
    val ciphertext = try {
        xChaCha20Poly1305(
            encrypt = true,
            key = key,
            nonce = effectiveNonce,
            aad = aad.toByteArray(Charsets.UTF_8),
            input = plaintextBytes,
        )
    } catch (_: Exception) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_RECORD,
            "history ciphertext sealing failed.",
        )
    }
    val record = FscpHistoryBackupRecord(
        version = FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
        historyFormatVersion = FSCP_V2_HISTORY_BACKUP_FORMAT_VERSION,
        historyRevision = historyRevision,
        historyBackupKeyId = historyBackupKeyId,
        userUuid = validatedPlaintext.userUuid,
        primaryKeyEpochId = validatedPlaintext.primaryKeyEpochId,
        kdf = validatedKdf,
        aead = FscpHistoryBackupAead(
            name = FSCP_V2_HISTORY_AEAD_NAME,
            nonceBase64Url = fscpHistoryBase64Url(effectiveNonce),
        ),
        ciphertextBase64Url = fscpHistoryBase64Url(ciphertext),
        createdAt = created,
        updatedAt = updated,
    )
    requireCanonicalSize(
        record.toJson(),
        FSCP_V2_MAX_HISTORY_BACKUP_BYTES,
        FscpHistoryBackupErrorCode.TOO_LARGE,
        "history record",
    )
    return record
}

internal fun openHistoryBackupRecordV2(
    record: JsonElement?,
    key: ByteArray,
    expectedUserUuid: String? = null,
    expectedPrimaryKeyEpochId: String? = null,
): FscpHistoryBackupOpened {
    if (key.size != FSCP_V2_HISTORY_KEY_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.KDF_NOT_ALLOWED,
            "history key must be 32 bytes.",
        )
    }
    val parsed = parseHistoryBackupRecordV2(record)
    if (expectedUserUuid != null && parsed.userUuid != expectedUserUuid.lowercase()) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.OWNER_MISMATCH,
            "history backup belongs to another account.",
        )
    }
    if (expectedPrimaryKeyEpochId != null &&
        parsed.primaryKeyEpochId != expectedPrimaryKeyEpochId.lowercase()
    ) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.EPOCH_MISMATCH,
            "history backup belongs to another primary epoch.",
        )
    }
    val aad = buildHistoryBackupAadV2(
        userUuid = parsed.userUuid,
        historyRevision = parsed.historyRevision,
        historyBackupKeyId = parsed.historyBackupKeyId,
        primaryKeyEpochId = parsed.primaryKeyEpochId,
        kdf = parsed.kdf,
        aeadName = parsed.aead.name,
    )
    val nonce = fscpHistoryFromBase64Url(parsed.aead.nonceBase64Url)
    val ciphertext = fscpHistoryFromBase64Url(parsed.ciphertextBase64Url)
    val plaintextBytes = try {
        xChaCha20Poly1305(
            encrypt = false,
            key = key,
            nonce = nonce,
            aad = aad.toByteArray(Charsets.UTF_8),
            input = ciphertext,
        )
    } catch (_: Exception) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.DECRYPT_FAILED,
            "history backup authentication failed.",
        )
    }
    if (plaintextBytes.size > FSCP_V2_MAX_HISTORY_PLAINTEXT_BYTES) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.LIMIT_EXCEEDED,
            "history plaintext exceeds the size limit.",
        )
    }
    val parsedJson = try {
        Json.parseToJsonElement(String(plaintextBytes, Charsets.UTF_8))
    } catch (_: IllegalArgumentException) {
        throw FscpHistoryBackupException(
            FscpHistoryBackupErrorCode.MALFORMED_PLAINTEXT,
            "history plaintext is not JSON.",
        )
    }
    val plaintext = validateHistoryBackupPlaintextV2(
        parsedJson,
        expectedUserUuid = parsed.userUuid,
        expectedPrimaryKeyEpochId = parsed.primaryKeyEpochId,
    )
    return FscpHistoryBackupOpened(record = parsed, plaintext = plaintext)
}
