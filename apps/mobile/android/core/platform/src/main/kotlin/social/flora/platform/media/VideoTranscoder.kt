package social.flora.platform.media

import android.media.MediaMetadataRetriever
import java.io.File
import java.io.FileInputStream

sealed interface VideoTranscodeOutcome {
    data class Ready(
        val video: TranscodedVideo,
        val transcoded: Boolean,
    ) : VideoTranscodeOutcome

    data class Failed(val message: String) : VideoTranscodeOutcome

    data object Unavailable : VideoTranscodeOutcome
}

private data class VideoSourceMetadata(
    val width: Int = 0,
    val height: Int = 0,
    val durationMs: Long? = null,
)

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
        val metadata = readMetadata(inputFile)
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
            val outHead = readHead(outputFile, HEAD_BYTES)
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

    private fun readMetadata(file: File): VideoSourceMetadata {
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
            val (normalizedWidth, normalizedHeight) = if (rotation == 90 || rotation == 270) {
                height to width
            } else {
                width to height
            }
            VideoSourceMetadata(
                width = normalizedWidth.coerceAtLeast(0),
                height = normalizedHeight.coerceAtLeast(0),
                durationMs = duration?.takeIf { it > 0L },
            )
        } catch (_: Exception) {
            VideoSourceMetadata()
        } finally {
            retriever.release()
        }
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
        const val HEAD_BYTES = 64
    }
}
