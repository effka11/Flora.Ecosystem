package social.flora.platform.media

data class TranscodedVideo(
    val uri: String,
    val contentType: String,
    val fileName: String,
)

data class VideoTranscodeOptions(
    val maxLongSide: Int = VideoTranscodeLogic.TARGET_MAX_LONG_SIDE,
    val videoBitrateKbps: Int = VideoTranscodeLogic.TARGET_VIDEO_BITRATE_KBPS,
    val audioBitrateKbps: Int = VideoTranscodeLogic.TARGET_AUDIO_BITRATE_KBPS,
    val preset: String = VideoTranscodeLogic.PRESET,
    val audioSampleRateHz: Int = VideoTranscodeLogic.AUDIO_SAMPLE_RATE_HZ,
)

sealed interface VideoTranscodePlan {
    data class Passthrough(
        val mimeType: String,
        val fileName: String,
    ) : VideoTranscodePlan

    data class Transcode(val options: VideoTranscodeOptions) : VideoTranscodePlan

    data class Reject(val message: String) : VideoTranscodePlan
}

/**
 * Pure port of the video attachment rules from `compose/use_compose_post_media.ts`
 * (`normalizeVideoMime`, 200 MiB cap) plus the compression policy for the
 * Kotlin pipeline. The RN app shipped no video compressor (`react-native-compressor`
 * was used for images only), so the H.264/AAC target below is the platform's
 * bounded transcoding policy for non-fixture uploads.
 */
object VideoTranscodeLogic {
    const val MAX_BYTES = MediaLogic.MAX_POST_VIDEO_BYTES
    const val MAX_DURATION_MS = 30L * 60L * 1000L
    const val TRANSCODE_THRESHOLD_BYTES = 20L * 1024L * 1024L

    const val TARGET_MAX_LONG_SIDE = 1280
    const val TARGET_VIDEO_BITRATE_KBPS = 2500
    const val TARGET_AUDIO_BITRATE_KBPS = 128
    const val PRESET = "veryfast"
    const val AUDIO_SAMPLE_RATE_HZ = 44_100
    const val TRANSCODE_TIMEOUT_MS = 600_000L
    const val OUT_PREFIX = "video-out-"
    const val OUT_EXTENSION = "mp4"
    const val OUT_CONTENT_TYPE = "video/mp4"

    const val UNSUPPORTED_MESSAGE = "Поддерживаются MP4 и MOV."
    const val TOO_LARGE_MESSAGE = "Видео до 200 МБ."
    const val TOO_LONG_MESSAGE = "Видео слишком длинное."
    const val EMPTY_MESSAGE = "Видеофайл пуст."
    const val DEFAULT_FAILURE_MESSAGE = "Не удалось обработать видео."
    const val UNAVAILABLE_MESSAGE = "Сжатие видео недоступно в этой сборке."

    fun outputFileName(nowMillis: Long): String = "$OUT_PREFIX$nowMillis.$OUT_EXTENSION"

    fun scaleFilter(maxLongSide: Int = TARGET_MAX_LONG_SIDE): String {
        val side = maxLongSide.coerceAtLeast(2)
        return "scale=w='min($side,iw)':h='min($side,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2"
    }

    fun buildCommand(
        inputPath: String,
        outputPath: String,
        options: VideoTranscodeOptions = VideoTranscodeOptions(),
    ): String {
        val input = VoiceTranscodeLogic.quotePath(VoiceTranscodeLogic.stripFileUri(inputPath))
        val output = VoiceTranscodeLogic.quotePath(VoiceTranscodeLogic.stripFileUri(outputPath))
        val videoBitrate = "${options.videoBitrateKbps.coerceAtLeast(1)}k"
        val audioBitrate = "${options.audioBitrateKbps.coerceAtLeast(1)}k"
        val filter = VoiceTranscodeLogic.quotePath(scaleFilter(options.maxLongSide))
        return buildString {
            append("-y -i ").append(input)
            append(" -map_metadata -1 -vf ").append(filter)
            append(" -c:v libx264 -preset ").append(options.preset)
            append(" -b:v ").append(videoBitrate)
            append(" -maxrate ").append(videoBitrate)
            append(" -bufsize ").append("${options.videoBitrateKbps.coerceAtLeast(1) * 2}k")
            append(" -pix_fmt yuv420p")
            append(" -c:a aac -b:a ").append(audioBitrate)
            append(" -ar ").append(options.audioSampleRateHz.coerceAtLeast(8000))
            append(" -movflags +faststart ")
            append(output)
        }
    }

    fun readAscii(bytes: ByteArray, offset: Int, length: Int): String {
        if (offset < 0 || length <= 0 || offset >= bytes.size) return ""
        val end = minOf(bytes.size, offset + length)
        val builder = StringBuilder(end - offset)
        for (index in offset until end) {
            builder.append((bytes[index].toInt() and 0xff).toChar())
        }
        return builder.toString()
    }

    /** MP4/MOV ISO-BMFF container check: an `ftyp` box at offset 4. */
    fun isValidMp4Container(bytes: ByteArray): Boolean =
        bytes.size >= 12 && readAscii(bytes, 4, 4) == "ftyp"

    fun validateOutput(sizeBytes: Long, head: ByteArray): Boolean =
        sizeBytes in 1..MAX_BYTES && isValidMp4Container(head)

    fun needsTranscode(sizeBytes: Long?, width: Int, height: Int): Boolean {
        if (sizeBytes == null || sizeBytes > TRANSCODE_THRESHOLD_BYTES) return true
        val longSide = maxOf(width, height)
        return longSide > TARGET_MAX_LONG_SIDE
    }

    fun plan(
        mimeType: String?,
        fileName: String?,
        sizeBytes: Long?,
        width: Int,
        height: Int,
        durationMs: Long?,
        ffmpegAvailable: Boolean,
    ): VideoTranscodePlan {
        val normalized = MediaLogic.normalizeVideoMime(mimeType, fileName)
            ?: return VideoTranscodePlan.Reject(UNSUPPORTED_MESSAGE)
        if (sizeBytes != null && sizeBytes <= 0L) {
            return VideoTranscodePlan.Reject(EMPTY_MESSAGE)
        }
        if (sizeBytes != null && sizeBytes > MAX_BYTES) {
            return VideoTranscodePlan.Reject(TOO_LARGE_MESSAGE)
        }
        if (durationMs != null && durationMs > MAX_DURATION_MS) {
            return VideoTranscodePlan.Reject(TOO_LONG_MESSAGE)
        }
        val name = fileName?.trim().orEmpty().ifEmpty { MediaLogic.fileNameForVideoType(normalized) }
        if (!ffmpegAvailable || !needsTranscode(sizeBytes, width, height)) {
            return VideoTranscodePlan.Passthrough(normalized, name)
        }
        return VideoTranscodePlan.Transcode(VideoTranscodeOptions())
    }

    fun normalizeError(raw: String?): String {
        val trimmed = raw.orEmpty().trim()
        return if (trimmed.isNotEmpty()) trimmed else DEFAULT_FAILURE_MESSAGE
    }
}
