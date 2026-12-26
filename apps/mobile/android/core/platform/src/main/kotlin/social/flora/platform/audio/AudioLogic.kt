package social.flora.platform.audio

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import kotlin.math.log10
import kotlin.math.pow
import kotlin.math.roundToLong

/**
 * Pure port of the voice rules in `apps/mobile/modules/flora_audio` and
 * `apps/mobile/lib/voice_waveform.ts` (no Android framework types so it stays
 * JVM-testable).
 */
class FloraAudioException(
    val code: String,
    message: String,
    cause: Throwable? = null,
) : Exception(message, cause)

data class RecordedAudio(
    val uri: String,
    val fileName: String,
    val mimeType: String,
    val durationMs: Long,
    val sizeBytes: Long,
)

data class AudioPlayerStatus(
    val playing: Boolean,
    val positionMs: Long,
    val durationMs: Long,
)

object AudioLogic {
    const val MIME_TYPE = "audio/mp4"
    const val CACHE_DIRECTORY_NAME = "flora_audio"
    const val FILE_EXTENSION = "m4a"

    const val DEFAULT_MAX_DURATION_MS = 30L * 60L * 1000L
    const val MIN_MAX_DURATION_MS = 1_000L
    const val MAX_UPLOAD_BYTES = 14L * 1024L * 1024L
    const val SIZE_STOP_MARGIN_BYTES = 64L * 1024L
    const val SIZE_CHECK_INTERVAL_MS = 250L

    const val MIN_LEVEL_DBFS = -160.0
    const val MAX_AMPLITUDE = 32_767.0

    const val WAVE_BAR_COUNT = 48
    const val WAVE_MIN_LEVEL = 0.12f
    const val LIVE_METER_INTERVAL_MS = 60L
    const val LIVE_WAVE_UI_INTERVAL_MS = 120L
    const val LIVE_METER_GAIN = 2.4
    const val WAVE_DISPLAY_PEAK_TARGET = 0.78

    const val ERROR_ALREADY_RECORDING = "recording_already_in_progress"
    const val ERROR_NOT_RECORDING = "not_recording"
    const val ERROR_TOO_LARGE = "recording_too_large"
    const val ERROR_RECORDING_FAILED = "recording_failed"
    const val ERROR_PERMISSION_DENIED = "microphone_permission_denied"
    const val ERROR_PERMISSIONS_UNAVAILABLE = "microphone_permissions_unavailable"
    const val ERROR_INVALID_SOURCE = "invalid_source"
    const val ERROR_PLAYER_NOT_FOUND = "player_not_found"
    const val ERROR_PLAYER_FAILED = "player_failed"

    fun clampMaxDurationMs(requestedMs: Double): Long {
        if (requestedMs.isNaN()) return DEFAULT_MAX_DURATION_MS
        return requestedMs.roundToLong().coerceIn(MIN_MAX_DURATION_MS, DEFAULT_MAX_DURATION_MS)
    }

    fun outputFileName(nowMillis: Long = System.currentTimeMillis()): String {
        val formatter = SimpleDateFormat("yyyyMMdd'T'HHmmssSSS'Z'", Locale.US)
        formatter.timeZone = TimeZone.getTimeZone("UTC")
        val timestamp = formatter.format(Date(nowMillis))
        return "voice_${timestamp}.$FILE_EXTENSION"
    }

    /** dBFS floor of the recording meter; idle and failed reads are silence. */
    fun amplitudeToDbfs(amplitude: Int): Double {
        if (amplitude <= 0) return MIN_LEVEL_DBFS
        val dbfs = 20.0 * log10(amplitude / MAX_AMPLITUDE)
        if (!dbfs.isFinite()) return MIN_LEVEL_DBFS
        return dbfs.coerceIn(MIN_LEVEL_DBFS, 0.0)
    }

    fun waveLevelFromPeakAbs(peakAbs: Double): Float {
        if (!peakAbs.isFinite()) return WAVE_MIN_LEVEL
        return peakAbs.coerceIn(WAVE_MIN_LEVEL.toDouble(), 1.0).toFloat()
    }

    fun waveLevelFromMeter(dbfs: Double): Float {
        if (!dbfs.isFinite()) return WAVE_MIN_LEVEL
        val normalized = 10.0.pow(dbfs / 20.0) * LIVE_METER_GAIN
        return waveLevelFromPeakAbs(normalized)
    }

    fun boostLiveWaveformForDisplay(levels: List<Float>): List<Float> {
        if (levels.isEmpty()) return levels
        val max = levels.max()
        if (max <= WAVE_MIN_LEVEL + 0.02f) return levels
        val headroom = WAVE_DISPLAY_PEAK_TARGET - WAVE_MIN_LEVEL
        val sourceHeadroom = max - WAVE_MIN_LEVEL
        val scale = headroom / sourceHeadroom
        return levels.map { level ->
            if (level <= WAVE_MIN_LEVEL + 0.01f) {
                WAVE_MIN_LEVEL
            } else {
                val lifted = WAVE_MIN_LEVEL + (level - WAVE_MIN_LEVEL) * scale
                waveLevelFromPeakAbs(lifted)
            }
        }
    }

    fun bucketVoiceWaveformByMax(values: List<Float>, size: Int): List<Float> {
        if (size <= 0) return emptyList()
        if (values.isEmpty()) return List(size) { WAVE_MIN_LEVEL }
        return List(size) { index ->
            val start = ((index.toLong() * values.size) / size).toInt().coerceIn(0, values.size - 1)
            val rawEnd = (((index + 1).toLong() * values.size) / size).toInt()
            val end = maxOf(start + 1, rawEnd).coerceIn(start + 1, values.size)
            var peak = WAVE_MIN_LEVEL
            for (i in start until end) {
                peak = maxOf(peak, values[i].coerceIn(WAVE_MIN_LEVEL, 1f))
            }
            peak
        }
    }

    fun buildScrollingInlineWaveform(
        source: List<Float>,
        total: Int = WAVE_BAR_COUNT,
        matchExtractSensitivity: Boolean = false,
    ): List<Float> {
        if (total <= 0) return emptyList()
        if (source.isEmpty()) return List(total) { WAVE_MIN_LEVEL }
        val visible = source.takeLast(total)
        val padding = List((total - visible.size).coerceAtLeast(0)) { WAVE_MIN_LEVEL }
        val padded = padding + visible
        return if (matchExtractSensitivity) boostLiveWaveformForDisplay(padded) else padded
    }

    fun formatDuration(ms: Long): String {
        val total = maxOf(0L, (ms + 500L) / 1000L)
        val minutes = total / 60L
        val seconds = total % 60L
        return "$minutes:${seconds.toString().padStart(2, '0')}"
    }

    fun isValidLocalFileUri(sourceUri: String): Boolean {
        if (sourceUri.isEmpty() || sourceUri.indexOf('\u0000') >= 0) return false
        if (!sourceUri.startsWith("file://")) return false
        val path = sourceUri.removePrefix("file://")
        return path.isNotEmpty() && path != "?"
    }

    fun shouldAutoFinalize(
        elapsedMs: Long,
        maxDurationMs: Long,
        sizeBytes: Long,
    ): Boolean {
        if (elapsedMs >= maxDurationMs) return true
        return sizeBytes >= MAX_UPLOAD_BYTES - SIZE_STOP_MARGIN_BYTES
    }

    /** Returns a stable error code when a finalized recording cannot be consumed. */
    fun validateRecordingSize(sizeBytes: Long): String? = when {
        sizeBytes <= 0L -> ERROR_RECORDING_FAILED
        sizeBytes > MAX_UPLOAD_BYTES -> ERROR_TOO_LARGE
        else -> null
    }

    fun clampSeekTarget(positionMs: Double, durationMs: Long): Long {
        val requested = if (positionMs.isNaN()) 0.0 else positionMs
        val duration = durationMs.coerceAtLeast(0L)
        return if (duration > 0L) {
            requested.roundToLong().coerceIn(0L, duration)
        } else {
            requested.roundToLong().coerceAtLeast(0L)
        }
    }

    fun playerStatus(
        playing: Boolean,
        positionMs: Long,
        durationMs: Long,
    ): AudioPlayerStatus {
        val duration = durationMs.coerceAtLeast(0L)
        val position = positionMs.coerceAtLeast(0L)
        return AudioPlayerStatus(
            playing = playing,
            positionMs = if (duration > 0L) position.coerceAtMost(duration) else position,
            durationMs = duration,
        )
    }

    fun statusLabel(recording: Boolean): String = if (recording) "recording" else "idle"

    fun shouldCancelOnBackground(recording: Boolean, appInForeground: Boolean): Boolean =
        recording && !appInForeground

    fun failureMessage(code: String): String = when (code) {
        ERROR_TOO_LARGE -> "The voice recording exceeds the maximum allowed size."
        else -> "The voice recording could not be finalized."
    }
}
