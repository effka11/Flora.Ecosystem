package social.flora.mobile.feature.feed

/** RN `MAX_POST_IMAGES`. */
internal const val MAX_POST_IMAGES: Int = 10

/** RN `MAX_POST_IMAGE_BYTES` = 5 MiB. */
internal const val MAX_POST_IMAGE_BYTES: Long = 5L * 1024 * 1024

/** RN `MAX_POST_VIDEO_BYTES` = 200 MiB. */
internal const val MAX_POST_VIDEO_BYTES: Long = 200L * 1024 * 1024

/** Selected media of the compose draft: a photo tile or the single video slot. */
data class ComposeMediaItem(
    val id: String,
    val uri: String,
    val mimeType: String,
    val fileName: String,
    val isVideo: Boolean,
    val sizeBytes: Long? = null,
)

private val ALLOWED_IMAGE_TYPES = setOf("image/jpeg", "image/png", "image/webp")
private val ALLOWED_VIDEO_TYPES = setOf(
    "video/mp4",
    "video/quicktime",
    "video/webm",
    "video/x-matroska",
)

/** RN `normalizeImageMime`: MIME first, then the file extension fallback. */
internal fun classifyImageMime(mimeType: String?, fileName: String?): String? {
    val raw = (mimeType ?: "").lowercase().substringBefore(';').trim()
    if (raw in ALLOWED_IMAGE_TYPES) return raw
    val ext = (fileName ?: "").lowercase().split('.').last()
    return when (ext) {
        "jpg", "jpeg" -> "image/jpeg"
        "png" -> "image/png"
        "webp" -> "image/webp"
        else -> null
    }
}

/** RN `normalizeVideoMime`: MIME first, then the file extension fallback. */
internal fun classifyVideoMime(mimeType: String?, fileName: String?): String? {
    val raw = (mimeType ?: "").lowercase().substringBefore(';').trim()
    if (raw in ALLOWED_VIDEO_TYPES) return raw
    val name = (fileName ?: "").lowercase()
    return when {
        name.endsWith(".mp4") || name.endsWith(".m4v") -> "video/mp4"
        name.endsWith(".mov") -> "video/quicktime"
        name.endsWith(".webm") -> "video/webm"
        name.endsWith(".mkv") -> "video/x-matroska"
        else -> null
    }
}

/** RN `fileNameForImageType`: canonical name passed to the upload pipeline. */
internal fun fileNameForImageType(mimeType: String): String = when (mimeType) {
    "image/png" -> "photo.png"
    "image/webp" -> "photo.webp"
    else -> "photo.jpg"
}

/**
 * RN `preparePostImage` validation available before compression (P4/P5-2):
 * MIME must be JPEG/PNG/WebP and a known size must fit 5 MiB; an unknown size
 * is not blocking. Returns the normalized MIME or null for an invalid asset.
 */
internal fun classifyPickedImage(mimeType: String?, fileName: String?, sizeBytes: Long?): String? {
    val normalized = classifyImageMime(mimeType, fileName) ?: return null
    if (sizeBytes != null && sizeBytes > MAX_POST_IMAGE_BYTES) return null
    return normalized
}

/** Result of validating a picked video: normalized MIME or an i18n error key. */
internal data class ComposeVideoPick(val mimeType: String?, val errorKey: String?)

/** RN `pickVideo` validation: MP4/MOV (and WebM/MKV) MIME plus the 200 MiB cap. */
internal fun classifyPickedVideo(
    mimeType: String?,
    fileName: String?,
    sizeBytes: Long?,
): ComposeVideoPick {
    val normalized = classifyVideoMime(mimeType, fileName)
        ?: return ComposeVideoPick(null, "mobile.compose.bad_video")
    if (sizeBytes != null && sizeBytes > MAX_POST_VIDEO_BYTES) {
        return ComposeVideoPick(normalized, "mobile.compose.video_too_big")
    }
    return ComposeVideoPick(normalized, null)
}

/** Free photo slots of the draft (never negative). */
internal fun remainingImageSlots(currentCount: Int, max: Int = MAX_POST_IMAGES): Int =
    (max - currentCount).coerceAtLeast(0)

/** True when at least one picked photo can be added to the draft. */
internal fun canAddImages(currentCount: Int, pickedCount: Int): Boolean =
    pickedCount > 0 && remainingImageSlots(currentCount) > 0

/** Number of picked photos accepted within the remaining limit (RN loop break). */
internal fun composeImagesToAccept(
    currentCount: Int,
    pickedCount: Int,
    max: Int = MAX_POST_IMAGES,
): Int = pickedCount.coerceIn(0, remainingImageSlots(currentCount, max))

/**
 * RN `pickImages` error rules: a full slot set reports the limit before the
 * picker opens; invalid photos report the format error only when none were
 * accepted.
 */
internal fun imagePickErrorKey(
    remaining: Int,
    pickedCount: Int,
    acceptedCount: Int,
    skippedInvalid: Int,
): String? = when {
    remaining <= 0 -> "mobile.compose.too_many_photos"
    pickedCount > 0 && acceptedCount == 0 && skippedInvalid > 0 -> "mobile.compose.bad_images"
    else -> null
}

/** Emoji insertion result: clamped text and the cursor position after the emoji. */
internal data class ComposeInsertResult(val text: String, val cursor: Int)

/** RN `insertEmoji`: splice at the selection, clamp to 5000, cursor after emoji. */
internal fun insertComposeEmoji(
    text: String,
    emoji: String,
    selectionStart: Int,
    selectionEnd: Int,
): ComposeInsertResult {
    val start = selectionStart.coerceIn(0, text.length)
    val end = selectionEnd.coerceIn(start, text.length)
    val next = clampComposeContent(text.substring(0, start) + emoji + text.substring(end))
    val cursor = minOf(start + emoji.length, next.length)
    return ComposeInsertResult(next, cursor)
}
