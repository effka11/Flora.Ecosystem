package social.flora.platform.media

import java.io.File
import java.io.FileInputStream

sealed interface VoiceTranscodeOutcome {
    data class Ready(
        val voice: TranscodedVoice,
        val transcoded: Boolean,
    ) : VoiceTranscodeOutcome

    data class Failed(val message: String) : VoiceTranscodeOutcome

    /** FFmpeg classes are absent from this build; caller keeps the original file. */
    data object Unavailable : VoiceTranscodeOutcome
}

/**
 * Android adapter over `voice_transcode.ts`: native AAC-LC recordings pass
 * through, oversized files run the FFmpeg AAC-LC command through
 * [FfmpegRunner] on a background dispatcher with timeout/cancellation. Input
 * paths must resolve inside [inputRoots] (default: [cacheDir]).
 */
class VoiceTranscoder(
    private val cacheDir: File,
    private val runner: FfmpegRunner = FfmpegKitRunner,
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val inputRoots: List<File> = listOf(cacheDir),
) {
    fun isFfmpegAvailable(): Boolean = runner.isAvailable()

    suspend fun transcode(
        inputUri: String,
        timeoutMs: Long = VoiceTranscodeLogic.TRANSCODE_TIMEOUT_MS,
    ): VoiceTranscodeOutcome {
        val inputFile = MediaLogic.resolveConfinedPath(inputUri, inputRoots)
            ?: return VoiceTranscodeOutcome.Failed(VoiceTranscodeLogic.DAMAGED_MESSAGE)
        if (!inputFile.isFile) {
            return VoiceTranscodeOutcome.Failed(VoiceTranscodeLogic.EMPTY_MESSAGE)
        }
        val sizeBytes = inputFile.length()
        val head = readHead(inputFile, HEAD_BYTES)
        val plan = VoiceTranscodeLogic.plan(
            sizeBytes = sizeBytes,
            head = head,
            inputUri = inputUri,
            ffmpegAvailable = runner.isAvailable(),
        )
        return when (plan) {
            is VoiceTranscodePlan.Passthrough -> VoiceTranscodeOutcome.Ready(
                voice = TranscodedVoice(inputUri, plan.contentType),
                transcoded = false,
            )
            is VoiceTranscodePlan.Reject -> VoiceTranscodeOutcome.Failed(plan.message)
            is VoiceTranscodePlan.Transcode -> transcodeWithFfmpeg(
                inputFile = inputFile,
                inputUri = inputUri,
                inputSizeBytes = sizeBytes,
                inputHead = head,
                encodeArgs = plan.encodeArgs,
                timeoutMs = timeoutMs,
            )
        }
    }

    private suspend fun transcodeWithFfmpeg(
        inputFile: File,
        inputUri: String,
        inputSizeBytes: Long,
        inputHead: ByteArray,
        encodeArgs: String,
        timeoutMs: Long,
    ): VoiceTranscodeOutcome {
        if (!runner.isAvailable()) return VoiceTranscodeOutcome.Unavailable
        val outputFile = try {
            prepareOutputFile()
        } catch (error: Exception) {
            return VoiceTranscodeOutcome.Failed(
                error.message ?: VoiceTranscodeLogic.DEFAULT_FAILURE_MESSAGE,
            )
        }
        val command = VoiceTranscodeLogic.buildCommand(
            inputPath = inputFile.absolutePath,
            outputPath = outputFile.absolutePath,
            encodeArgs = encodeArgs,
        )
        val result = try {
            runner.execute(command, timeoutMs)
        } catch (error: Exception) {
            outputFile.delete()
            return VoiceTranscodeOutcome.Failed(
                VoiceTranscodeLogic.normalizeError(error.message, runner.isAvailable()),
            )
        }
        if (result.unavailable()) {
            outputFile.delete()
            return VoiceTranscodeOutcome.Unavailable
        }
        if (result.success && outputFile.isFile) {
            val outSize = outputFile.length()
            val outHead = readHead(outputFile, HEAD_BYTES)
            if (VoiceTranscodeLogic.validateOutput(outSize, outHead)) {
                if (outSize <= VoiceTranscodeLogic.MAX_UPLOAD_BYTES) {
                    val voice = TranscodedVoice(
                        uri = MediaLogic.toFileUri(outputFile.path)
                            ?: "file://${outputFile.path}",
                        contentType = VoiceTranscodeLogic.HE_AAC_CONTENT_TYPE,
                    )
                    return VoiceTranscodeOutcome.Ready(voice = voice, transcoded = true)
                }
                outputFile.delete()
                return decisionToOutcome(
                    VoiceTranscodeLogic.afterOutputTooLarge(inputSizeBytes, inputHead, inputUri),
                    inputUri,
                )
            }
        }
        outputFile.delete()
        val rawError = when {
            result.timedOut -> VoiceTranscodeLogic.DEFAULT_FAILURE_MESSAGE
            result.cancelled -> VoiceTranscodeLogic.DEFAULT_FAILURE_MESSAGE
            result.logs.isNotBlank() -> result.logs
            result.returnCode != null -> "FFmpeg exit code ${result.returnCode}"
            else -> VoiceTranscodeLogic.DEFAULT_FAILURE_MESSAGE
        }
        val runtimeError = VoiceTranscodeLogic.isFfmpegRuntimeError(rawError) ||
            VoiceTranscodeLogic.isFfmpegRuntimeError(result.logs)
        val decision = VoiceTranscodeLogic.afterTranscodeFailure(
            inputSizeBytes = inputSizeBytes,
            inputHead = inputHead,
            inputUri = inputUri,
            ffmpegAvailable = runner.isAvailable(),
            rawError = rawError,
            runtimeError = runtimeError,
        )
        return decisionToOutcome(decision, inputUri)
    }

    private fun decisionToOutcome(
        decision: VoiceTranscodeDecision,
        fallbackUri: String,
    ): VoiceTranscodeOutcome = when (decision) {
        is VoiceTranscodeDecision.Passthrough -> VoiceTranscodeOutcome.Ready(
            voice = TranscodedVoice(
                uri = fallbackUri,
                contentType = decision.contentType,
            ),
            transcoded = false,
        )
        is VoiceTranscodeDecision.Failed -> VoiceTranscodeOutcome.Failed(decision.message)
    }

    private fun prepareOutputFile(): File {
        if (!cacheDir.isDirectory && !cacheDir.mkdirs()) {
            throw FloraMediaException("cache_unavailable", "The voice cache directory is unavailable.")
        }
        val output = File(cacheDir, VoiceTranscodeLogic.outputFileName(clock()))
        if (output.exists()) output.delete()
        return output
    }

    private fun readHead(file: File, maxBytes: Int): ByteArray {
        if (!file.isFile || maxBytes <= 0) return ByteArray(0)
        return try {
            FileInputStream(file).use { input ->
                val buffer = ByteArray(maxBytes)
                val read = input.read(buffer)
                if (read <= 0) ByteArray(0) else buffer.copyOf(read)
            }
        } catch (_: Exception) {
            ByteArray(0)
        }
    }

    private companion object {
        // Container validation needs ftyp at offset 4 and at least 256 bytes.
        const val HEAD_BYTES = 512
    }
}
