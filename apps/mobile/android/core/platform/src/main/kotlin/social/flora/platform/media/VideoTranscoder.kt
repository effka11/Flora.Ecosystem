package social.flora.platform.media

import java.io.File

sealed interface VideoTranscodeOutcome {
    data class Ready(
        val video: TranscodedVideo,
        val transcoded: Boolean,
    ) : VideoTranscodeOutcome

    data class Failed(val message: String) : VideoTranscodeOutcome

    data object Unavailable : VideoTranscodeOutcome
}


/**
 * Android adapter for video attachment compression: validates MIME/size/duration
 * via [VideoTranscodeLogic], reads dimensions/duration with
 * [MediaMetadataRetriever] and runs the FFmpeg H.264/AAC command through the
 * shared [FfmpegRunner] on a background dispatcher with timeout/cancellation.
 * Input paths must resolve inside [inputRoots] (default: [cacheDir]).
 */
class VideoTranscoder(
    private val cacheDir: File,
    private val runner: FfmpegRunner = FfmpegKitRunner,
    private val clock: () -> Long = { System.currentTimeMillis() },
    private val inputRoots: List<File> = listOf(cacheDir),
) {
    fun isFfmpegAvailable(): Boolean = runner.isAvailable()

    suspend fun transcode(
        inputUri: String,
        mimeType: String? = null,
        fileName: String? = null,
        timeoutMs: Long = VideoTranscodeLogic.TRANSCODE_TIMEOUT_MS,
    ): VideoTranscodeOutcome {
        val inputFile = MediaLogic.resolveConfinedPath(inputUri, inputRoots)
            ?: return VideoTranscodeOutcome.Failed(VideoTranscodeLogic.EMPTY_MESSAGE)
        if (!inputFile.isFile) {
            return VideoTranscodeOutcome.Failed(VideoTranscodeLogic.EMPTY_MESSAGE)
        }
        val sizeBytes = inputFile.length()
        val metadata = readVideoMetadata(inputFile)
        val plan = VideoTranscodeLogic.plan(
            mimeType = mimeType,
            fileName = fileName ?: inputFile.name,
            sizeBytes = sizeBytes,
            width = metadata.width,
            height = metadata.height,
            durationMs = metadata.durationMs,
            ffmpegAvailable = runner.isAvailable(),
        )
        return when (plan) {
            is VideoTranscodePlan.Passthrough -> VideoTranscodeOutcome.Ready(
                video = TranscodedVideo(
                    uri = inputUri,
                    contentType = plan.mimeType,
                    fileName = plan.fileName,
                ),
                transcoded = false,
            )
            is VideoTranscodePlan.Reject -> VideoTranscodeOutcome.Failed(plan.message)
            is VideoTranscodePlan.Transcode -> transcodeWithFfmpeg(
                inputFile = inputFile,
                inputUri = inputUri,
                options = plan.options,
                timeoutMs = timeoutMs,
            )
        }
    }

    private suspend fun transcodeWithFfmpeg(
        inputFile: File,
        inputUri: String,
        options: VideoTranscodeOptions,
        timeoutMs: Long,
    ): VideoTranscodeOutcome {
        if (!runner.isAvailable()) return VideoTranscodeOutcome.Unavailable
        val outputFile = try {
            prepareOutputFile()
        } catch (error: Exception) {
            return VideoTranscodeOutcome.Failed(
                error.message ?: VideoTranscodeLogic.DEFAULT_FAILURE_MESSAGE,
            )
        }
        val command = VideoTranscodeLogic.buildCommand(
            inputPath = inputFile.absolutePath,
            outputPath = outputFile.absolutePath,
            options = options,
        )
        val result = try {
            runner.execute(command, timeoutMs)
        } catch (error: Exception) {
            outputFile.delete()
            return VideoTranscodeOutcome.Failed(
                VideoTranscodeLogic.normalizeError(error.message),
            )
        }
        if (result.unavailable()) {
            outputFile.delete()
            return VideoTranscodeOutcome.Unavailable
        }
        if (result.success && outputFile.isFile) {
            val outSize = outputFile.length()
            val outHead = readMediaHead(outputFile, HEAD_BYTES)
            if (VideoTranscodeLogic.validateOutput(outSize, outHead)) {
                return VideoTranscodeOutcome.Ready(
                    video = TranscodedVideo(
                        uri = MediaLogic.toFileUri(outputFile.path)
                            ?: "file://${outputFile.path}",
                        contentType = VideoTranscodeLogic.OUT_CONTENT_TYPE,
                        fileName = MediaLogic.fileNameForVideoType(VideoTranscodeLogic.OUT_CONTENT_TYPE),
                    ),
                    transcoded = true,
                )
            }
        }
        outputFile.delete()
        if (result.timedOut || result.cancelled) {
            return VideoTranscodeOutcome.Failed(VideoTranscodeLogic.DEFAULT_FAILURE_MESSAGE)
        }
        return VideoTranscodeOutcome.Failed(VideoTranscodeLogic.normalizeError(result.logs))
    }

    private fun prepareOutputFile(): File {
        if (!cacheDir.isDirectory && !cacheDir.mkdirs()) {
            throw FloraMediaException("cache_unavailable", "The video cache directory is unavailable.")
        }
        val output = File(cacheDir, VideoTranscodeLogic.outputFileName(clock()))
        if (output.exists()) output.delete()
        return output
    }


    private companion object {
        const val HEAD_BYTES = 64
    }
}
