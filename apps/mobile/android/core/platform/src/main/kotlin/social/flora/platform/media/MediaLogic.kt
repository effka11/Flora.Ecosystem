package social.flora.platform.media

import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.security.MessageDigest
import java.util.Locale
import kotlin.math.ceil

/**
 * Closed media failure descriptor shared by the Android adapters. Mirrors the
 * `CodedException` pattern of the legacy Expo modules without Expo types.
 */
class FloraMediaException(
    val code: String,
    message: String,
    cause: Throwable? = null,
) : Exception(message, cause)

/** Decoded raster container written by the FRC-I decoder or the bitmap fallback. */
enum class DecodedImageFormat(
    val extension: String,
    val mimeType: String,
) {
    JPEG("jpg", "image/jpeg"),
    PNG("png", "image/png"),
    ;

    companion object {
        /** `decodeFileScaled` returns 0 for JPEG and 1 for PNG; negatives are errors. */
        fun fromFrcDecodeCode(code: Int): DecodedImageFormat? = when (code) {
            0 -> JPEG
            1 -> PNG
            else -> null
        }

        fun fromMimeType(mimeType: String?): DecodedImageFormat? {
            val normalized = MediaLogic.normalizeMimeType(mimeType) ?: return null
            return when (normalized) {
                JPEG.mimeType -> JPEG
                PNG.mimeType -> PNG
                else -> null
            }
        }
    }
}

/** Result of classifying the leading bytes of an image file. */
enum class ImageContainer {
    FRC_I,
    JPEG,
    PNG,
    WEBP,
    UNKNOWN,
}

data class ImageHeaderInfo(
    val container: ImageContainer,
    val version: Int? = null,
    val width: Int? = null,
    val height: Int? = null,
)

data class MergeMessageImagesResult(
    val added: Int,
    val skippedInvalid: Int,
    val skippedLimit: Int,
)

data class PreparePolicy(
    val maxDimension: Int,
    val quality: Int,
    val maxBytes: Long,
    val processThresholdBytes: Long,
    val outputFormat: DecodedImageFormat = DecodedImageFormat.JPEG,
)

/**
 * Pure port of the media rules spread across `frc_image_cache*.ts`,
 * `message_images.ts`, `avatar_upload.ts`, `compose/use_compose_post_media.ts`,
 * `voice_limits.ts`, `voice_transcode.ts` and the `frc_i_mobile_ffi` contract.
 * No Android or coroutine types so every rule stays JVM-testable.
 */
object MediaLogic {
    // --- image caps shared with web / API ------------------------------------

    const val MAX_MESSAGE_IMAGES = 10
    const val MAX_MESSAGE_IMAGE_BYTES = 5L * 1024L * 1024L
    const val MESSAGE_IMAGE_MAX_LONG_SIDE = 2048
    const val MESSAGE_IMAGE_QUALITY = 88
    const val MESSAGE_IMAGE_PREPARE_TIMEOUT_MS = 15_000L
    const val MESSAGE_IMAGE_THRESHOLD_BYTES = MAX_MESSAGE_IMAGE_BYTES * 9L / 10

    const val MAX_AVATAR_BYTES = 2L * 1024L * 1024L
    const val AVATAR_MAX_DIMENSION = 512
    const val AVATAR_QUALITY = 85

    const val MAX_POST_IMAGES = 10
    const val MAX_POST_IMAGE_BYTES = 5L * 1024L * 1024L
    const val POST_IMAGE_MAX_DIMENSION = 2048
    const val POST_IMAGE_QUALITY = 88
    const val POST_IMAGE_THRESHOLD_BYTES = MAX_POST_IMAGE_BYTES * 9L / 10

    const val MAX_POST_VIDEO_BYTES = 200L * 1024L * 1024L

    const val MEDIA_CACHE_DIRECTORY = "flora_media"
    const val AVATAR_OUTPUT_PREFIX = "avatar"
    const val PHOTO_OUTPUT_PREFIX = "photo"

    // --- FRC-I format contract (mirrors frc_i_mobile_ffi + frc_image_cache.ts) ---

    const val FRC_HEADER_LEN = 20
    const val FRC_VERSION_MIN = 1
    const val FRC_VERSION_MAX = 14
    const val FRC_MAX_DIM = 32_768
    const val FRC_MAX_PIXELS = 1 shl 26
    const val FRC_INGEST_MAX_DIMENSION = 2048
    const val FRC_INGEST_MAX_PIXELS = 50_000_000
    const val FRC_DEFAULT_QUALITY = 85
    const val FRC_FULL_BUCKET_QUALITY = 95
    const val FRC_SCALED_BUCKET_QUALITY = 85

    val FRC_BUCKET_WIDTHS: IntArray = intArrayOf(128, 256, 384, 512, 768, 1024, 2048)
    const val FRC_FULL_BUCKET = 2048
    const val FRC_BUCKET_UPSCALE_TOLERANCE = 1.08

    const val FRC_MOBILE_FFI_OK = 0
    const val FRC_MOBILE_FFI_INVALID_ARGUMENT = -1
    const val FRC_MOBILE_FFI_IO = -2
    const val FRC_MOBILE_FFI_CODEC = -3

    private val FRC_MAGIC = intArrayOf(0x8f, 0x46, 0x52, 0x49)
    private val PNG_SIGNATURE = intArrayOf(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a)
    private val JPEG_SIGNATURE = intArrayOf(0xff, 0xd8, 0xff)
    private val WEBP_RIFF = intArrayOf(0x52, 0x49, 0x46, 0x46)

    private val ALLOWED_IMAGE_TYPES: Set<String> = setOf(
        "image/jpeg",
        "image/png",
        "image/webp",
    )
    private val ALLOWED_VIDEO_TYPES: Set<String> = setOf(
        "video/mp4",
        "video/quicktime",
        "video/webm",
        "video/x-matroska",
    )

    private val AVATAR_POLICY = PreparePolicy(
        maxDimension = AVATAR_MAX_DIMENSION,
        quality = AVATAR_QUALITY,
        maxBytes = MAX_AVATAR_BYTES,
        processThresholdBytes = MAX_AVATAR_BYTES,
    )

    private val MESSAGE_IMAGE_POLICY = PreparePolicy(
        maxDimension = MESSAGE_IMAGE_MAX_LONG_SIDE,
        quality = MESSAGE_IMAGE_QUALITY,
        maxBytes = MAX_MESSAGE_IMAGE_BYTES,
        processThresholdBytes = MESSAGE_IMAGE_THRESHOLD_BYTES,
    )

    private val POST_IMAGE_POLICY = PreparePolicy(
        maxDimension = POST_IMAGE_MAX_DIMENSION,
        quality = POST_IMAGE_QUALITY,
        maxBytes = MAX_POST_IMAGE_BYTES,
        processThresholdBytes = POST_IMAGE_THRESHOLD_BYTES,
    )

    val avatarPolicy: PreparePolicy get() = AVATAR_POLICY
    val messageImagePolicy: PreparePolicy get() = MESSAGE_IMAGE_POLICY
    val postImagePolicy: PreparePolicy get() = POST_IMAGE_POLICY

    // --- paths ----------------------------------------------------------------

    /**
     * Normalizes a `file://` URI or a plain path to an absolute filesystem path.
     * Percent-encoded segments are decoded like `android.net.Uri.parse(...).path`;
     * NUL bytes, control characters, empty input and bare `file://` are refused.
     */
    fun normalizeFilePath(value: String): String? {
        if (value.isEmpty()) return null
        if (value.any { it.isISOControl() }) return null
        val raw = when {
            value.startsWith("file://", ignoreCase = true) -> {
                var rest = value.substring(7)
                if (rest.startsWith("localhost:")) {
                    rest = rest.substringAfter(':', "")
                } else if (rest.startsWith("localhost/")) {
                    rest = rest.removePrefix("localhost")
                }
                when {
                    rest.isEmpty() -> return null
                    rest.startsWith("/") -> rest
                    rest.contains('/') -> "/" + rest.substringAfter('/')
                    else -> return null
                }
            }
            value.startsWith("file:", ignoreCase = true) -> {
                val rest = value.substring(5)
                when {
                    rest.startsWith("//") -> {
                        val withoutAuthority = rest.substring(2)
                        if (withoutAuthority.startsWith("/")) withoutAuthority else return null
                    }
                    rest.startsWith("/") -> rest
                    else -> return null
                }
            }
            else -> value
        }
        val decoded = percentDecode(raw)
        if (decoded.isEmpty() || decoded.any { it.isISOControl() }) return null
        return decoded
    }

    /** Builds a canonical `file://` URI from a normalized local path. */
    fun toFileUri(value: String): String? {
        val path = normalizeFilePath(value) ?: return null
        return if (path.startsWith("/")) "file://$path" else "file:///$path"
    }

    /**
     * Canonical-path containment check: [candidateCanonicalPath] must be a strict descendant of
     * at least one canonical root. A root itself and siblings sharing a name prefix are rejected.
     */
    fun isWithinRoots(roots: Collection<String>, candidateCanonicalPath: String): Boolean {
        for (root in roots) {
            val prefix = root.trimEnd(File.separatorChar) + File.separator
            if (candidateCanonicalPath != root && candidateCanonicalPath.startsWith(prefix)) {
                return true
            }
        }
        return false
    }

    /**
     * Resolves a `file://` URI or plain path to a canonical file that lies strictly inside one of
     * [roots]. Returns `null` when the input is invalid, names a root itself, or escapes the
     * roots through `..`, a shared name prefix or a symlink.
     */
    fun resolveConfinedPath(value: String, roots: Collection<File>): File? {
        if (roots.isEmpty()) return null
        val normalized = normalizeFilePath(value) ?: return null
        val candidate = try {
            File(normalized).canonicalFile
        } catch (_: IOException) {
            return null
        }
        val canonicalRoots = roots.mapNotNull { root ->
            try {
                root.canonicalPath
            } catch (_: IOException) {
                null
            }
        }
        if (!isWithinRoots(canonicalRoots, candidate.path)) return null
        return candidate
    }

    /**
     * Deletes the file named by [value] only when it resolves inside one of [roots].
     * Returns `true` when a confined file was deleted.
     */
    fun deleteConfinedFile(value: String, roots: Collection<File>): Boolean {
        val file = resolveConfinedPath(value, roots) ?: return false
        return file.isFile && file.delete()
    }

    private fun percentDecode(input: String): String {
        if ('%' !in input) return input
        val output = ByteArrayOutputStream(input.length)
        var index = 0
        while (index < input.length) {
            val char = input[index]
            if (char == '%' && index + 2 < input.length) {
                val high = Character.digit(input[index + 1], 16)
                val low = Character.digit(input[index + 2], 16)
                if (high >= 0 && low >= 0) {
                    output.write((high shl 4) or low)
                    index += 3
                    continue
                }
            }
            val bytes = char.toString().toByteArray(Charsets.UTF_8)
            output.write(bytes, 0, bytes.size)
            index += 1
        }
        return output.toString(Charsets.UTF_8.name())
    }

    fun sha256Hex(value: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(value.toByteArray(Charsets.UTF_8))
        val builder = StringBuilder(digest.size * 2)
        for (byte in digest) {
            builder.append(String.format(Locale.ROOT, "%02x", byte))
        }
        return builder.toString()
    }

    fun mediaCacheFileName(pathAndQuery: String, extension: String): String {
        val safeExtension = extension.lowercase(Locale.ROOT).filter { it.isLetterOrDigit() }
        val suffix = safeExtension.ifEmpty { "bin" }
        return "${sha256Hex(pathAndQuery)}.$suffix"
    }

    fun sandboxFileName(prefix: String, requestId: Long, pathAndQuery: String): String {
        val safePrefix = prefix.filter { it.isLetterOrDigit() || it == '_' }.ifEmpty { "media" }
        val hash = sha256Hex(pathAndQuery).take(16)
        return "${safePrefix}_${requestId}_$hash.bin"
    }

    // --- MIME / names ---------------------------------------------------------

    fun normalizeMimeType(raw: String?): String? {
        if (raw == null) return null
        val normalized = raw.lowercase(Locale.ROOT).substringBefore(';').trim()
        return normalized.ifEmpty { null }
    }

    fun isAllowedImageMime(raw: String?): Boolean =
        normalizeMimeType(raw)?.let { it in ALLOWED_IMAGE_TYPES } == true

    fun isAllowedVideoMime(raw: String?): Boolean =
        normalizeMimeType(raw)?.let { it in ALLOWED_VIDEO_TYPES } == true

    /** RN `message_images.normalizeMimeType` / compose `normalizeImageMime`. */
    fun normalizeImageMime(mimeType: String?, fileName: String?): String? {
        val raw = normalizeMimeType(mimeType)
        if (raw != null && raw in ALLOWED_IMAGE_TYPES) return raw
        val ext = fileName?.substringAfterLast('.', "")?.lowercase(Locale.ROOT).orEmpty()
        return when (ext) {
            "jpg", "jpeg" -> "image/jpeg"
            "png" -> "image/png"
            "webp" -> "image/webp"
            else -> null
        }
    }

    /** RN `avatar_upload.normalizeMimeType`: always falls back to JPEG. */
    fun normalizeAvatarMime(mimeType: String?, fileName: String?): String {
        val raw = normalizeMimeType(mimeType)
        if (raw != null && raw in ALLOWED_IMAGE_TYPES) return raw
        val ext = fileName?.substringAfterLast('.', "")?.lowercase(Locale.ROOT).orEmpty()
        return when (ext) {
            "png" -> "image/png"
            "webp" -> "image/webp"
            else -> "image/jpeg"
        }
    }

    /** RN `use_compose_post_media.normalizeVideoMime`. */
    fun normalizeVideoMime(mimeType: String?, fileName: String?): String? {
        val raw = normalizeMimeType(mimeType)
        if (raw != null && raw in ALLOWED_VIDEO_TYPES) return raw
        val name = fileName?.lowercase(Locale.ROOT).orEmpty()
        return when {
            name.endsWith(".mp4") || name.endsWith(".m4v") -> "video/mp4"
            name.endsWith(".mov") -> "video/quicktime"
            name.endsWith(".webm") -> "video/webm"
            name.endsWith(".mkv") -> "video/x-matroska"
            else -> null
        }
    }

    fun fileNameForImageType(type: String): String = when (type) {
        "image/png" -> "photo.png"
        "image/webp" -> "photo.webp"
        else -> "photo.jpg"
    }

    fun avatarFileNameForType(type: String): String = when (type) {
        "image/png" -> "avatar.png"
        "image/webp" -> "avatar.webp"
        else -> "avatar.jpg"
    }

    fun fileNameForVideoType(type: String): String = when (type) {
        "video/quicktime" -> "video.mov"
        "video/webm" -> "video.webm"
        "video/x-matroska" -> "video.mkv"
        else -> "video.mp4"
    }

    /** RN `isSupportedMessageImageAsset`: empty/unknown MIME is kept for JPEG re-encoding. */
    fun isSupportedMessageImageAsset(mimeType: String?): Boolean {
        val raw = normalizeMimeType(mimeType) ?: return true
        return raw.startsWith("image/")
    }

    // --- processing decisions -------------------------------------------------

    fun avatarNeedsProcessing(mimeType: String?, sizeBytes: Long?): Boolean {
        val raw = normalizeMimeType(mimeType)
        val allowed = raw != null && raw in ALLOWED_IMAGE_TYPES
        return !allowed || sizeBytes == null || sizeBytes > MAX_AVATAR_BYTES
    }

    fun messageImageNeedsProcessing(
        initialType: String?,
        sizeBytes: Long?,
        width: Int?,
        height: Int?,
    ): Boolean {
        val longSide = maxOf(width ?: 0, height ?: 0)
        return initialType == null ||
            sizeBytes == null ||
            sizeBytes > MESSAGE_IMAGE_THRESHOLD_BYTES ||
            longSide == 0 ||
            longSide > MESSAGE_IMAGE_MAX_LONG_SIDE
    }

    fun postImageNeedsProcessing(sizeBytes: Long?): Boolean =
        sizeBytes == null || sizeBytes > POST_IMAGE_THRESHOLD_BYTES

    fun messageImageAttachError(result: MergeMessageImagesResult): String? {
        if (result.added > 0) return null
        if (result.skippedLimit > 0) return "Можно прикрепить не более $MAX_MESSAGE_IMAGES фото."
        if (result.skippedInvalid > 0) return "Можно прикреплять только изображения до 5 МБ."
        return null
    }

    /** RN `pickImages` loop: accept valid picks only up to the remaining slots. */
    fun mergeMessageImages(
        currentCount: Int,
        pickedCount: Int,
        validCount: Int,
        max: Int = MAX_MESSAGE_IMAGES,
    ): MergeMessageImagesResult {
        val remaining = (max - currentCount).coerceAtLeast(0)
        val valid = validCount.coerceIn(0, pickedCount)
        val accepted = valid.coerceAtMost(remaining)
        return MergeMessageImagesResult(
            added = accepted,
            skippedInvalid = pickedCount - valid,
            skippedLimit = valid - accepted,
        )
    }

    // --- raster scaling / FRC buckets ----------------------------------------

    fun fitWithin(width: Int, height: Int, maxDimension: Int): Pair<Int, Int> {
        if (width <= 0 || height <= 0) return 0 to 0
        if (maxDimension <= 0) return width to height
        val longSide = maxOf(width, height)
        if (longSide <= maxDimension) return width to height
        return if (width >= height) {
            maxDimension to ((height.toLong() * maxDimension) / width).toInt().coerceAtLeast(1)
        } else {
            ((width.toLong() * maxDimension) / height).toInt().coerceAtLeast(1) to maxDimension
        }
    }

    /** Power-of-two `BitmapFactory.Options.inSampleSize` for a bounded decode. */
    fun computeSampleSize(width: Int, height: Int, maxDimension: Int): Int {
        if (width <= 0 || height <= 0 || maxDimension <= 0) return 1
        val longSide = maxOf(width, height)
        var sample = 1
        while (longSide / sample > maxDimension) sample *= 2
        return sample
    }

    fun bucketForWidth(logicalWidthPx: Double, pixelRatio: Double = 1.0): Int {
        if (logicalWidthPx.isNaN() || logicalWidthPx <= 0.0) return FRC_FULL_BUCKET
        val ratio = if (pixelRatio.isNaN() || pixelRatio <= 0.0) 1.0 else pixelRatio
        val needed = logicalWidthPx * ratio
        for (rung in FRC_BUCKET_WIDTHS) {
            if (rung * FRC_BUCKET_UPSCALE_TOLERANCE >= needed) return rung
        }
        return FRC_FULL_BUCKET
    }

    fun qualityForBucket(bucket: Int): Int =
        if (bucket >= FRC_FULL_BUCKET) FRC_FULL_BUCKET_QUALITY else FRC_SCALED_BUCKET_QUALITY

    fun maxDimensionForBucket(bucket: Int, sourceWidth: Int, sourceHeight: Int): Int {
        val longSide = maxOf(sourceWidth, sourceHeight)
        if (sourceWidth <= 0 || sourceHeight <= 0) return longSide.coerceAtLeast(0)
        val scaled = ceil(
            bucket * maxOf(1.0, sourceHeight.toDouble() / sourceWidth.toDouble()),
        ).toInt()
        return maxOf(1, minOf(scaled, longSide))
    }

    // --- FRC-I code / header helpers -----------------------------------------

    fun isValidFrcQuality(quality: Int): Boolean = quality in 1..100

    fun isValidFrcMaxDimension(maxDimension: Int): Boolean = maxDimension > 0

    fun frcStatusMessage(code: Int): String = when (code) {
        FRC_MOBILE_FFI_OK -> "ok"
        FRC_MOBILE_FFI_INVALID_ARGUMENT -> "invalid argument"
        FRC_MOBILE_FFI_IO -> "io error"
        FRC_MOBILE_FFI_CODEC -> "codec error"
        else -> "unknown error $code"
    }

    /** Classifies the leading bytes; FRC-I passes only magic, version and limits. */
    fun sniffImageHeader(header: ByteArray): ImageHeaderInfo {
        if (startsWith(header, FRC_MAGIC)) {
            if (header.size < FRC_HEADER_LEN) return ImageHeaderInfo(ImageContainer.UNKNOWN)
            val version = header[4].toInt() and 0xff
            if (version < FRC_VERSION_MIN || version > FRC_VERSION_MAX) {
                return ImageHeaderInfo(ImageContainer.UNKNOWN)
            }
            val width = readLittleEndianInt(header, 6)
            val height = readLittleEndianInt(header, 10)
            if (width <= 0 || height <= 0 || width > FRC_MAX_DIM || height > FRC_MAX_DIM) {
                return ImageHeaderInfo(ImageContainer.UNKNOWN)
            }
            if (width.toLong() * height.toLong() > FRC_MAX_PIXELS.toLong()) {
                return ImageHeaderInfo(ImageContainer.UNKNOWN)
            }
            return ImageHeaderInfo(
                container = ImageContainer.FRC_I,
                version = version,
                width = width,
                height = height,
            )
        }
        if (startsWith(header, JPEG_SIGNATURE)) return ImageHeaderInfo(ImageContainer.JPEG)
        if (startsWith(header, PNG_SIGNATURE)) return ImageHeaderInfo(ImageContainer.PNG)
        if (
            startsWith(header, WEBP_RIFF) &&
            header.size >= 12 &&
            header[8].toInt() == 'W'.code &&
            header[9].toInt() == 'E'.code &&
            header[10].toInt() == 'B'.code &&
            header[11].toInt() == 'P'.code
        ) {
            return ImageHeaderInfo(ImageContainer.WEBP)
        }
        return ImageHeaderInfo(ImageContainer.UNKNOWN)
    }

    private fun startsWith(bytes: ByteArray, prefix: IntArray): Boolean {
        if (bytes.size < prefix.size) return false
        for (index in prefix.indices) {
            if ((bytes[index].toInt() and 0xff) != prefix[index]) return false
        }
        return true
    }

    private fun readLittleEndianInt(bytes: ByteArray, offset: Int): Int {
        if (offset + 4 > bytes.size) return 0
        return (bytes[offset].toInt() and 0xff) or
            ((bytes[offset + 1].toInt() and 0xff) shl 8) or
            ((bytes[offset + 2].toInt() and 0xff) shl 16) or
            ((bytes[offset + 3].toInt() and 0xff) shl 24)
    }
}
