package social.flora.platform.audio

import android.app.Activity
import android.app.Application
import android.content.Context
import android.media.MediaRecorder
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import java.io.File
import social.flora.platform.media.MediaLogic
import social.flora.platform.permissions.PlatformPermission
import social.flora.platform.permissions.PlatformPermissions

/**
 * Android adapter over [MediaRecorder] implementing the voice recording
 * contract of the legacy Expo module without Expo types.
 *
 * The caller drives [levelDbfs]/[pollAutoFinalize] from its UI loop (the same
 * cadence as the RN recorder hook); auto-finalized assets stay pending until
 * [stop] collects them. [cancel] and [release] discard the capture.
 */
class AudioRecorder(context: Context) {
    private val appContext: Context = context.applicationContext ?: context
    private val application: Application? = appContext as? Application

    private var recorder: MediaRecorder? = null
    private var outputFile: File? = null
    private var startedAtElapsedMs: Long = 0L
    private var maxDurationMs: Long = AudioLogic.DEFAULT_MAX_DURATION_MS
    private var nextSizeCheckElapsedMs: Long = 0L

    private var pendingAudio: RecordedAudio? = null
    private var pendingFile: File? = null
    private var pendingFailureCode: String? = null

    /** Invoked on the main thread when a running capture is cancelled by app backgrounding. */
    var onBackgroundCancel: (() -> Unit)? = null

    private val lifecycleCallbacks = object : Application.ActivityLifecycleCallbacks {
        override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
        override fun onActivityStarted(activity: Activity) = Unit
        override fun onActivityResumed(activity: Activity) = Unit
        override fun onActivityPaused(activity: Activity) = Unit
        override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
        override fun onActivityDestroyed(activity: Activity) = Unit

        override fun onActivityStopped(activity: Activity) {
            if (AudioLogic.shouldCancelOnBackground(isRecording(), appInForeground = false)) {
                cancel()
                onBackgroundCancel?.invoke()
            }
        }
    }

    init {
        application?.registerActivityLifecycleCallbacks(lifecycleCallbacks)
    }

    fun isRecording(): Boolean = recorder != null

    fun status(): String = AudioLogic.statusLabel(isRecording())

    fun elapsedMs(): Long =
        if (recorder != null) {
            (SystemClock.elapsedRealtime() - startedAtElapsedMs).coerceAtLeast(0L)
        } else {
            0L
        }

    fun start(requestedMaxDurationMs: Double = AudioLogic.DEFAULT_MAX_DURATION_MS.toDouble()): String {
        if (recorder != null) {
            throw FloraAudioException(
                AudioLogic.ERROR_ALREADY_RECORDING,
                "A voice recording is already in progress.",
            )
        }
        if (!PlatformPermissions.isGranted(appContext, PlatformPermission.RECORD_AUDIO)) {
            throw FloraAudioException(
                AudioLogic.ERROR_PERMISSION_DENIED,
                "Microphone permission is required to record voice messages.",
            )
        }
        clearPending()

        val file = createOutputFile()
        val newRecorder = createMediaRecorder()
        try {
            newRecorder.setAudioSource(MediaRecorder.AudioSource.MIC)
            newRecorder.setOutputFormat(MediaRecorder.OutputFormat.MPEG_4)
            newRecorder.setAudioEncoder(MediaRecorder.AudioEncoder.AAC)
            newRecorder.setAudioChannels(1)
            newRecorder.setAudioSamplingRate(44_100)
            newRecorder.setAudioEncodingBitRate(64_000)
            newRecorder.setOutputFile(file.absolutePath)
            newRecorder.prepare()
            newRecorder.start()
        } catch (error: Exception) {
            releaseRecorder(newRecorder)
            file.delete()
            throw FloraAudioException(
                AudioLogic.ERROR_RECORDING_FAILED,
                "The voice recorder could not be started.",
                error,
            )
        }

        recorder = newRecorder
        outputFile = file
        startedAtElapsedMs = SystemClock.elapsedRealtime()
        maxDurationMs = AudioLogic.clampMaxDurationMs(requestedMaxDurationMs)
        nextSizeCheckElapsedMs = AudioLogic.SIZE_CHECK_INTERVAL_MS
        return file.nameWithoutExtension
    }

    fun levelDbfs(): Double {
        val active = recorder ?: return AudioLogic.MIN_LEVEL_DBFS
        val amplitude = try {
            active.maxAmplitude
        } catch (_: Exception) {
            return AudioLogic.MIN_LEVEL_DBFS
        }
        return AudioLogic.amplitudeToDbfs(amplitude)
    }

    /** Returns true when the active capture was auto-finalized (duration or size cap). */
    fun pollAutoFinalize(): Boolean {
        val active = recorder ?: return false
        val file = outputFile ?: return false
        val elapsed = elapsedMs()
        var sizeBytes = -1L
        if (elapsed >= nextSizeCheckElapsedMs) {
            sizeBytes = file.length()
            nextSizeCheckElapsedMs = elapsed + AudioLogic.SIZE_CHECK_INTERVAL_MS
        }
        val reachedSize = sizeBytes >= AudioLogic.MAX_UPLOAD_BYTES - AudioLogic.SIZE_STOP_MARGIN_BYTES
        if (elapsed >= maxDurationMs || reachedSize) {
            autoFinalize(active, file, elapsed)
            return true
        }
        return false
    }

    /**
     * Stops and returns the finalized asset. A capture auto-finalized by
     * [pollAutoFinalize] is collected here, matching the legacy module contract.
     */
    fun stop(): RecordedAudio {
        val active = recorder
        if (active != null) {
            val file = outputFile ?: throw FloraAudioException(
                AudioLogic.ERROR_NOT_RECORDING,
                "No voice recording is in progress.",
            )
            val durationMs = elapsedMs()
            try {
                active.stop()
            } catch (error: Exception) {
                releaseRecorder(active)
                resetSession()
                file.delete()
                throw FloraAudioException(
                    AudioLogic.ERROR_RECORDING_FAILED,
                    "The voice recording could not be finalized.",
                    error,
                )
            }
            releaseRecorder(active)
            resetSession()
            return consumeRecording(file, durationMs)
        }
        pendingAudio?.let { audio ->
            pendingAudio = null
            pendingFile = null
            pendingFailureCode = null
            return audio
        }
        pendingFailureCode?.let { code ->
            pendingFailureCode = null
            throw FloraAudioException(code, AudioLogic.failureMessage(code))
        }
        throw FloraAudioException(
            AudioLogic.ERROR_NOT_RECORDING,
            "No voice recording is in progress.",
        )
    }

    fun cancel() {
        val active = recorder
        val file = outputFile
        if (active != null) {
            try {
                active.stop()
            } catch (_: Exception) {
                // The recorder may not have produced a valid container yet.
            }
            releaseRecorder(active)
        }
        file?.delete()
        resetSession()
        pendingFile?.delete()
        pendingFile = null
        pendingAudio = null
        pendingFailureCode = null
    }

    fun deleteRecorded(audio: RecordedAudio) {
        val root = File(appContext.cacheDir, AudioLogic.CACHE_DIRECTORY_NAME)
        MediaLogic.deleteConfinedFile(audio.uri, listOf(root))
    }

    fun release() {
        cancel()
        application?.unregisterActivityLifecycleCallbacks(lifecycleCallbacks)
        onBackgroundCancel = null
    }

    private fun autoFinalize(active: MediaRecorder, file: File, durationMs: Long) {
        val stoppedCleanly = try {
            active.stop()
            true
        } catch (_: Exception) {
            false
        }
        releaseRecorder(active)
        resetSession()
        if (!stoppedCleanly) {
            file.delete()
            pendingFailureCode = AudioLogic.ERROR_RECORDING_FAILED
            return
        }
        val sizeBytes = file.length()
        val sizeError = AudioLogic.validateRecordingSize(sizeBytes)
        if (sizeError != null) {
            file.delete()
            pendingFailureCode = sizeError
            return
        }
        pendingFile = file
        pendingAudio = RecordedAudio(
            uri = Uri.fromFile(file).toString(),
            fileName = file.name,
            mimeType = AudioLogic.MIME_TYPE,
            durationMs = durationMs,
            sizeBytes = sizeBytes,
        )
        pendingFailureCode = null
    }

    private fun consumeRecording(file: File, durationMs: Long): RecordedAudio {
        val sizeBytes = file.length()
        val sizeError = AudioLogic.validateRecordingSize(sizeBytes)
        if (sizeError != null) {
            file.delete()
            throw FloraAudioException(sizeError, AudioLogic.failureMessage(sizeError))
        }
        return RecordedAudio(
            uri = Uri.fromFile(file).toString(),
            fileName = file.name,
            mimeType = AudioLogic.MIME_TYPE,
            durationMs = durationMs,
            sizeBytes = sizeBytes,
        )
    }

    private fun createOutputFile(): File {
        val directory = File(appContext.cacheDir, AudioLogic.CACHE_DIRECTORY_NAME)
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw FloraAudioException(
                AudioLogic.ERROR_RECORDING_FAILED,
                "The recording directory could not be prepared.",
            )
        }
        return File(directory, AudioLogic.outputFileName())
    }

    private fun clearPending() {
        runCatching { pendingFile?.delete() }
        pendingFile = null
        pendingAudio = null
        pendingFailureCode = null
    }

    private fun resetSession() {
        recorder = null
        outputFile = null
        startedAtElapsedMs = 0L
        maxDurationMs = AudioLogic.DEFAULT_MAX_DURATION_MS
        nextSizeCheckElapsedMs = 0L
    }

    @Suppress("DEPRECATION")
    private fun createMediaRecorder(): MediaRecorder =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            MediaRecorder(appContext)
        } else {
            MediaRecorder()
        }

    private fun releaseRecorder(target: MediaRecorder) {
        runCatching { target.reset() }
        runCatching { target.release() }
    }
}
