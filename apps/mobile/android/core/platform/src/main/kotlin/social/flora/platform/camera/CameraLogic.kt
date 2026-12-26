package social.flora.platform.camera

class FloraCameraException(
    val code: String,
    message: String,
    cause: Throwable? = null,
) : Exception(message, cause)

data class CameraPickOptions(
    val source: String = CameraLogic.SOURCE_GALLERY,
    val allowsMultiple: Boolean = false,
    val mediaType: String = CameraLogic.MEDIA_IMAGES,
)

data class CameraAsset(
    val uri: String,
    val fileName: String,
    val mimeType: String,
    val width: Int,
    val height: Int,
    val sizeBytes: Long,
)

/** Pure port of the `flora_camera` option/asset contracts. */
object CameraLogic {
    const val SOURCE_CAMERA = "camera"
    const val SOURCE_GALLERY = "gallery"
    const val MEDIA_IMAGES = "images"
    const val MEDIA_VIDEOS = "videos"
    const val MEDIA_ALL = "all"

    const val CACHE_DIRECTORY = "flora_camera"
    const val MAX_ASSET_BYTES = 512L * 1024L * 1024L
    const val MAX_FILE_NAME_LENGTH = 120

    const val ERROR_INVALID_OPTIONS = "invalid_options"
    const val ERROR_PERMISSION_DENIED = "permission_denied"
    const val ERROR_CAMERA_UNAVAILABLE = "camera_unavailable"
    const val ERROR_ASSET_TOO_LARGE = "asset_too_large"
    const val ERROR_ASSET_UNSUPPORTED_TYPE = "asset_unsupported_type"
    const val ERROR_ASSET_COPY_FAILED = "asset_copy_failed"
    const val ERROR_NATIVE_FAILURE = "native_failure"

    val ALLOWED_MIME_TYPES: Set<String> = setOf(
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "video/mp4",
        "video/quicktime",
    )

    fun validateOptions(
        source: String,
        allowsMultiple: Boolean = false,
        mediaType: String = MEDIA_IMAGES,
    ): CameraPickOptions {
        if (source != SOURCE_CAMERA && source != SOURCE_GALLERY) {
            throw FloraCameraException(ERROR_INVALID_OPTIONS, "Unknown camera source.")
        }
        if (mediaType != MEDIA_IMAGES && mediaType != MEDIA_VIDEOS && mediaType != MEDIA_ALL) {
            throw FloraCameraException(ERROR_INVALID_OPTIONS, "Unknown media type.")
        }
        if (source == SOURCE_CAMERA && mediaType == MEDIA_VIDEOS) {
            throw FloraCameraException(ERROR_INVALID_OPTIONS, "The camera path captures photos only.")
        }
        return CameraPickOptions(
            source = source,
            allowsMultiple = if (source == SOURCE_CAMERA) false else allowsMultiple,
            mediaType = mediaType,
        )
    }

    fun sanitizeFileName(raw: String?, mimeType: String): String {
        val lastSegment = raw.orEmpty()
            .substringAfterLast('/')
            .substringAfterLast('\\')
        val cleaned = lastSegment
            .filterNot { it.isISOControl() }
            .replace("/", "")
            .replace("\\", "")
            .trim()
        val candidate = cleaned.take(MAX_FILE_NAME_LENGTH)
        if (candidate.isEmpty() || candidate == "." || candidate == "..") {
            return "asset.${fileExtensionForMimeType(mimeType)}"
        }
        return if (candidate.contains('.')) {
            candidate
        } else {
            "$candidate.${fileExtensionForMimeType(mimeType)}"
        }
    }

    fun normalizeMimeType(raw: String?): String? {
        if (raw == null) return null
        val normalized = raw.substringBefore(';').trim().lowercase()
        return normalized.ifEmpty { null }
    }

    fun mimeTypeFromFileName(name: String?): String? {
        val extension = name
            ?.substringAfterLast('.', missingDelimiterValue = "")
            ?.lowercase()
            ?: return null
        return when (extension) {
            "jpg", "jpeg" -> "image/jpeg"
            "png" -> "image/png"
            "webp" -> "image/webp"
            "heic" -> "image/heic"
            "mp4" -> "video/mp4"
            "mov" -> "video/quicktime"
            else -> null
        }
    }

    fun resolveMimeType(declared: String?, displayName: String?): String {
        val normalized = normalizeMimeType(declared)
        val inferred = mimeTypeFromFileName(displayName)
        val mimeType = normalized?.takeIf { it in ALLOWED_MIME_TYPES } ?: inferred
        if (mimeType == null || mimeType !in ALLOWED_MIME_TYPES) {
            throw FloraCameraException(
                ERROR_ASSET_UNSUPPORTED_TYPE,
                "The selected asset type is not supported.",
            )
        }
        return mimeType
    }

    fun fileExtensionForMimeType(mimeType: String): String = when (mimeType) {
        "image/jpeg" -> "jpg"
        "image/png" -> "png"
        "image/webp" -> "webp"
        "image/heic" -> "heic"
        "video/mp4" -> "mp4"
        "video/quicktime" -> "mov"
        else -> "bin"
    }

    fun assertWithinLimit(sizeBytes: Long) {
        if (sizeBytes > MAX_ASSET_BYTES) {
            throw FloraCameraException(
                ERROR_ASSET_TOO_LARGE,
                "The selected asset exceeds the 512 MiB limit.",
            )
        }
    }

    fun copyWouldExceed(bytesRead: Long): Boolean = bytesRead > MAX_ASSET_BYTES

    fun normalizeDimensions(width: Int, height: Int, rotationDegrees: Int): Pair<Int, Int> {
        val safeWidth = width.coerceAtLeast(0)
        val safeHeight = height.coerceAtLeast(0)
        return if (rotationDegrees == 90 || rotationDegrees == 270) {
            safeHeight to safeWidth
        } else {
            safeWidth to safeHeight
        }
    }
}
