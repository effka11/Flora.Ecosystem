package social.flora.platform.media

data class TranscodedVoice(
    val uri: String,
    val contentType: String,
)

sealed interface VoiceTranscodePlan {
    /** Original file is already valid (native AAC-LC .m4a or accepted passthrough). */
    data class Passthrough(val contentType: String) : VoiceTranscodePlan

    /** File exceeds the upload cap and FFmpeg is available: run the AAC command. */
    data class Transcode(val encodeArgs: String) : VoiceTranscodePlan

    /** Nothing can be sent without a working FFmpeg or valid source. */
    data class Reject(val message: String) : VoiceTranscodePlan
}

sealed interface VoiceTranscodeDecision {
    data class Passthrough(val contentType: String) : VoiceTranscodeDecision

    data class Failed(val message: String) : VoiceTranscodeDecision
}

/**
 * Pure port of `apps/mobile/lib/voice_transcode.ts` and `voice_limits.ts`:
 * command construction, AAC/M4A validation, passthrough rules, timeouts and
 * error copy. FFmpeg execution lives in [VoiceTranscoder].
 */
object VoiceTranscodeLogic {
    const val MAX_UPLOAD_BYTES = 14L * 1024L * 1024L
    const val MAX_DURATION_MS = 30L * 60L * 1000L
    const val HE_AAC_CONTENT_TYPE = "audio/mp4"
    const val MIN_VALID_M4A_BYTES = 256
    const val OUTPUT_PREFIX = "voice-out-"
    const val OUTPUT_EXTENSION = "m4a"
    const val TRANSCODE_TIMEOUT_MS = 120_000L

    const val ENCODE_ARGS = "-c:a aac -profile:a aac_low -b:a 48k -ac 1 -ar 44100"

    const val UNAVAILABLE_MESSAGE =
        "Сжатие голосового недоступно в этой сборке. Пересоберите dev client: npm run mobile:android"
    const val EMPTY_MESSAGE = "Запись пуста."
    const val TOO_LARGE_WITHOUT_FFMPEG_MESSAGE =
        "Голосовое слишком большое без сжатия. Пересоберите приложение с FFmpeg (npm run mobile:android)."
    const val DAMAGED_MESSAGE = "Запись повреждена или пуста."
    const val DEFAULT_FAILURE_MESSAGE = "Не удалось обработать запись."

    fun stripFileUri(uri: String): String = uri.removePrefix("file://")

    fun quotePath(path: String): String = "\"${path.replace("\"", "\\\"")}\""

    /** Mirrors the RN command string joined with spaces and quoted paths. */
    fun buildCommand(
        inputPath: String,
        outputPath: String,
        encodeArgs: String = ENCODE_ARGS,
    ): String {
        val input = quotePath(stripFileUri(inputPath))
        val output = quotePath(stripFileUri(outputPath))
        return "-y -i $input -vn -map_metadata -1 $encodeArgs -movflags +faststart $output"
    }

    fun outputFileName(nowMillis: Long): String =
        "$OUTPUT_PREFIX$nowMillis.$OUTPUT_EXTENSION"

    fun readAscii(bytes: ByteArray, offset: Int, length: Int): String {
        if (offset < 0 || length <= 0 || offset >= bytes.size) return ""
        val end = minOf(bytes.size, offset + length)
        val builder = StringBuilder(end - offset)
        for (index in offset until end) {
            builder.append((bytes[index].toInt() and 0xff).toChar())
        }
        return builder.toString()
    }

    /** `ftyp` box at offset 4 and at least 256 bytes, like the RN validator. */
    fun isValidM4aContainer(bytes: ByteArray): Boolean =
        bytes.size >= MIN_VALID_M4A_BYTES && readAscii(bytes, 4, 4) == "ftyp"

    fun contentTypeFromUri(uri: String): String {
        val lower = uri.lowercase()
        return when {
            lower.contains(".caf") -> "audio/x-caf"
            lower.contains(".3gp") -> "audio/3gpp"
            lower.contains(".webm") -> "audio/webm"
            lower.contains(".ogg") -> "audio/ogg"
            else -> HE_AAC_CONTENT_TYPE
        }
    }

    fun isSuccessReturnCode(value: Int?): Boolean = value == 0

    fun isCancelReturnCode(value: Int?): Boolean = value == 255

    fun isFfmpegRuntimeError(message: String): Boolean {
        val lower = message.lowercase()
        return lower.contains("ffmpegSession".lowercase()) ||
            lower.contains("FFmpegKitReactNativeModule".lowercase())
    }

    fun normalizeError(raw: String?, ffmpegAvailable: Boolean): String {
        val message = raw.orEmpty()
        if (isFfmpegRuntimeError(message) || (!ffmpegAvailable && message.contains("null"))) {
            return UNAVAILABLE_MESSAGE
        }
        val trimmed = message.trim()
        return if (trimmed.isNotEmpty()) trimmed else DEFAULT_FAILURE_MESSAGE
    }

    fun validateOutput(sizeBytes: Long, head: ByteArray): Boolean =
        sizeBytes >= MIN_VALID_M4A_BYTES && isValidM4aContainer(head)

    fun passthroughDecision(
        sizeBytes: Long,
        head: ByteArray,
        inputUri: String,
    ): VoiceTranscodeDecision {
        if (sizeBytes <= 0L) {
            return VoiceTranscodeDecision.Failed(EMPTY_MESSAGE)
        }
        if (sizeBytes > MAX_UPLOAD_BYTES) {
            return VoiceTranscodeDecision.Failed(TOO_LARGE_WITHOUT_FFMPEG_MESSAGE)
        }
        val validM4a = isValidM4aContainer(head)
        if (!validM4a && !inputUri.lowercase().contains(".webm")) {
            return VoiceTranscodeDecision.Failed(DAMAGED_MESSAGE)
        }
        return VoiceTranscodeDecision.Passthrough(contentTypeFromUri(inputUri))
    }

    fun plan(
        sizeBytes: Long,
        head: ByteArray,
        inputUri: String,
        ffmpegAvailable: Boolean,
    ): VoiceTranscodePlan {
        if (sizeBytes <= 0L) return VoiceTranscodePlan.Reject(EMPTY_MESSAGE)
        val validM4a = isValidM4aContainer(head)
        if (validM4a && sizeBytes <= MAX_UPLOAD_BYTES) {
            return VoiceTranscodePlan.Passthrough(contentTypeFromUri(inputUri))
        }
        if (!ffmpegAvailable || sizeBytes <= MAX_UPLOAD_BYTES) {
            return when (val decision = passthroughDecision(sizeBytes, head, inputUri)) {
                is VoiceTranscodeDecision.Passthrough -> VoiceTranscodePlan.Passthrough(decision.contentType)
                is VoiceTranscodeDecision.Failed -> VoiceTranscodePlan.Reject(decision.message)
            }
        }
        return VoiceTranscodePlan.Transcode(ENCODE_ARGS)
    }

    fun afterOutputTooLarge(
        inputSizeBytes: Long,
        inputHead: ByteArray,
        inputUri: String,
    ): VoiceTranscodeDecision = passthroughDecision(inputSizeBytes, inputHead, inputUri)

    fun afterTranscodeFailure(
        inputSizeBytes: Long,
        inputHead: ByteArray,
        inputUri: String,
        ffmpegAvailable: Boolean,
        rawError: String?,
        runtimeError: Boolean,
    ): VoiceTranscodeDecision {
        if (runtimeError) return passthroughDecision(inputSizeBytes, inputHead, inputUri)
        if (inputSizeBytes <= MAX_UPLOAD_BYTES) {
            return passthroughDecision(inputSizeBytes, inputHead, inputUri)
        }
        return VoiceTranscodeDecision.Failed(normalizeError(rawError, ffmpegAvailable))
    }
}
