package social.flora.platform.media

import android.media.MediaMetadataRetriever
import java.io.File

/** Rotation-normalized dimensions and optional duration of a local video file. */
internal data class VideoMetadata(
    val width: Int = 0,
    val height: Int = 0,
    val durationMs: Long? = null,
)

/**
 * Reads video dimensions, rotation and duration through [MediaMetadataRetriever]
 * and normalizes landscape rotation; returns zeroed metadata when unreadable.
 */
internal fun readVideoMetadata(file: File): VideoMetadata {
    val retriever = MediaMetadataRetriever()
    return try {
        retriever.setDataSource(file.absolutePath)
        val width = retriever
            .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)
            ?.toIntOrNull() ?: 0
        val height = retriever
            .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
            ?.toIntOrNull() ?: 0
        val rotation = retriever
            .extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_ROTATION)
            ?.toIntOrNull() ?: 0
        val duration = retriever
            .extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
            ?.toLongOrNull()
        val rotated = rotation == 90 || rotation == 270
        VideoMetadata(
            width = (if (rotated) height else width).coerceAtLeast(0),
            height = (if (rotated) width else height).coerceAtLeast(0),
            durationMs = duration?.takeIf { it > 0L },
        )
    } catch (_: RuntimeException) {
        VideoMetadata()
    } finally {
        retriever.release()
    }
}
