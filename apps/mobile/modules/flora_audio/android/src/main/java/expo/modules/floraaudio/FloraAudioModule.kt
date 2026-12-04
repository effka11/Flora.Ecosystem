package expo.modules.floraaudio

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.MediaPlayer
import android.media.MediaRecorder
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import androidx.core.content.ContextCompat
import expo.modules.interfaces.permissions.PermissionsResponseListener
import expo.modules.interfaces.permissions.PermissionsStatus
import expo.modules.kotlin.Promise
import expo.modules.kotlin.exception.CodedException
import expo.modules.kotlin.functions.Coroutine
import expo.modules.kotlin.functions.Queues
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.math.log10
import kotlin.math.roundToLong
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

private const val MIME_TYPE = "audio/mp4"
private const val CACHE_DIRECTORY_NAME = "flora_audio"
private const val FILE_EXTENSION = "m4a"

// Mirrors `VOICE_MAX_DURATION_MS` and `VOICE_MAX_UPLOAD_BYTES` in `apps/mobile/lib/voice_limits.ts`.
private const val DEFAULT_MAX_DURATION_MS = 30L * 60L * 1000L
private const val MIN_MAX_DURATION_MS = 1_000L
private const val MAX_UPLOAD_BYTES = 14L * 1024L * 1024L

// The file grows by about 8 KiB/s at 64 kbps. 64 KiB of headroom covers the encoder and muxer
// buffers flushed by `stop()` while keeping the finalized file under the hard cap.
private const val SIZE_STOP_MARGIN_BYTES = 64L * 1024L
private const val SIZE_CHECK_INTERVAL_MS = 250L

// dBFS floor of the recording meter; also the answer while idle and after a metering failure.
private const val MIN_LEVEL_DBFS = -160.0
private const val MAX_AMPLITUDE = 32_767.0

private const val ERROR_ALREADY_RECORDING = "recording_already_in_progress"
private const val ERROR_NOT_RECORDING = "not_recording"
private const val ERROR_TOO_LARGE = "recording_too_large"
private const val ERROR_RECORDING_FAILED = "recording_failed"
private const val ERROR_PERMISSION_DENIED = "microphone_permission_denied"
private const val ERROR_PERMISSIONS_UNAVAILABLE = "microphone_permissions_unavailable"
private const val ERROR_INVALID_SOURCE = "invalid_source"
private const val ERROR_PLAYER_NOT_FOUND = "player_not_found"
private const val ERROR_PLAYER_FAILED = "player_failed"

class FloraAudioModule : Module() {
  private val handler = Handler(Looper.getMainLooper())
  private var recorder: MediaRecorder? = null
  private var outputFile: File? = null
  private var startedAtElapsedMs: Long = 0L
  private var maxDurationMs: Long = DEFAULT_MAX_DURATION_MS
  private var pendingAsset: RecordedAsset? = null
  private var pendingFailureCode: String? = null
  private var cancelRequested: Boolean = false
  private val players = mutableMapOf<String, MediaPlayer>()

  private val sizeWatchdog = object : Runnable {
    override fun run() {
      val file = outputFile ?: return
      if (recorder == null) return
      val elapsedMs = SystemClock.elapsedRealtime() - startedAtElapsedMs
      val reachedDuration = elapsedMs >= maxDurationMs
      val reachedSize = file.length() >= MAX_UPLOAD_BYTES - SIZE_STOP_MARGIN_BYTES
      if (reachedDuration || reachedSize) {
        autoFinalize()
        return
      }
      handler.postDelayed(this, SIZE_CHECK_INTERVAL_MS)
    }
  }

  override fun definition() = ModuleDefinition {
    Name("FloraAudio")

    AsyncFunction("requestMicrophonePermissions") { promise: Promise ->
      requestMicrophonePermissions(promise)
    }

    AsyncFunction("startRecording") { requestedMaxDurationMs: Double ->
      startRecordingSession(requestedMaxDurationMs)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("stopRecording") {
      stopRecordingSession()
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("cancelRecording") {
      cancelRecordingSession()
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("getRecordingStatus") {
      if (recorder == null) "idle" else "recording"
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("getRecordingLevel") {
      currentRecordingLevel()
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("createPlayer") Coroutine { sourceUri: String ->
      createPlayerSession(sourceUri)
    }

    AsyncFunction("play") { playerId: String ->
      playPlayer(playerId)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("pause") { playerId: String ->
      pausePlayer(playerId)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("seekTo") { playerId: String, positionMs: Double ->
      seekPlayer(playerId, positionMs)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("getPlayerStatus") { playerId: String ->
      playerStatus(playerId)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("releasePlayer") { playerId: String ->
      releasePlayer(playerId)
    }.runOnQueue(Queues.MAIN)

    AsyncFunction("releaseAllPlayers") {
      releaseAllPlayers()
    }.runOnQueue(Queues.MAIN)

    OnDestroy {
      teardown()
    }
  }

  private fun requestMicrophonePermissions(promise: Promise) {
    val permissionsManager = appContext.permissions
    if (permissionsManager == null) {
      promise.reject(
        CodedException(ERROR_PERMISSIONS_UNAVAILABLE, "The permissions manager is unavailable.", null)
      )
      return
    }
    permissionsManager.askForPermissions(
      PermissionsResponseListener { responses ->
        val response = responses[Manifest.permission.RECORD_AUDIO]
        promise.resolve(
          mapOf(
            "granted" to (response?.status == PermissionsStatus.GRANTED),
            "canAskAgain" to (response?.canAskAgain ?: false)
          )
        )
      },
      Manifest.permission.RECORD_AUDIO
    )
  }

  private fun startRecordingSession(requestedMaxDurationMs: Double): Map<String, Any> {
    if (recorder != null) {
      throw CodedException(ERROR_ALREADY_RECORDING, "A voice recording is already in progress.", null)
    }
    ensureMicrophonePermission()
    clearPending()

    val file = createOutputFile()
    val id = file.nameWithoutExtension
    val clampedMaxDurationMs = clampMaxDurationMs(requestedMaxDurationMs)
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
      throw CodedException(ERROR_RECORDING_FAILED, "The voice recorder could not be started.", error)
    }

    recorder = newRecorder
    outputFile = file
    startedAtElapsedMs = SystemClock.elapsedRealtime()
    maxDurationMs = clampedMaxDurationMs
    handler.postDelayed(sizeWatchdog, SIZE_CHECK_INTERVAL_MS)
    return mapOf("recordingId" to id)
  }

  private fun stopRecordingSession(): Map<String, Any>? {
    if (recorder != null) {
      return finalizeRecording()
    }
    if (cancelRequested) {
      cancelRequested = false
      return null
    }
    pendingAsset?.let { asset ->
      pendingAsset = null
      return asset.toMap()
    }
    pendingFailureCode?.let { code ->
      pendingFailureCode = null
      throw CodedException(code, failureMessage(code), null)
    }
    throw CodedException(ERROR_NOT_RECORDING, "No voice recording is in progress.", null)
  }

  private fun cancelRecordingSession() {
    handler.removeCallbacks(sizeWatchdog)
    val active = recorder
    val file = outputFile
    if (active != null) {
      try {
        active.stop()
      } catch (_: Exception) {
        // The recorder may not have produced a valid container yet; the file is discarded below.
      }
      releaseRecorder(active)
    }
    file?.delete()
    resetSession()
    pendingAsset?.file?.delete()
    pendingAsset = null
    pendingFailureCode = null
    cancelRequested = true
  }

  private fun currentRecordingLevel(): Double {
    val active = recorder ?: return MIN_LEVEL_DBFS
    // getMaxAmplitude resets on read, so each poll covers the interval since the previous one.
    val amplitude = try {
      active.maxAmplitude
    } catch (_: Exception) {
      // Metering is advisory: a recorder that cannot report reads as silence.
      return MIN_LEVEL_DBFS
    }
    if (amplitude <= 0) {
      return MIN_LEVEL_DBFS
    }
    val dbfs = 20.0 * log10(amplitude / MAX_AMPLITUDE)
    if (!dbfs.isFinite()) {
      return MIN_LEVEL_DBFS
    }
    return dbfs.coerceIn(MIN_LEVEL_DBFS, 0.0)
  }

  private fun finalizeRecording(): Map<String, Any> {
    val active = recorder
      ?: throw CodedException(ERROR_NOT_RECORDING, "No voice recording is in progress.", null)
    val file = outputFile
      ?: throw CodedException(ERROR_NOT_RECORDING, "No voice recording is in progress.", null)
    val durationMs = (SystemClock.elapsedRealtime() - startedAtElapsedMs).coerceAtLeast(0L)
    handler.removeCallbacks(sizeWatchdog)
    try {
      active.stop()
    } catch (error: Exception) {
      releaseRecorder(active)
      resetSession()
      file.delete()
      throw CodedException(ERROR_RECORDING_FAILED, "The voice recording could not be finalized.", error)
    }
    releaseRecorder(active)
    resetSession()
    return consumeRecording(file, durationMs)
  }

  private fun autoFinalize() {
    handler.removeCallbacks(sizeWatchdog)
    val active = recorder ?: return
    val file = outputFile ?: return
    val durationMs = (SystemClock.elapsedRealtime() - startedAtElapsedMs).coerceAtLeast(0L)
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
      pendingFailureCode = ERROR_RECORDING_FAILED
      return
    }
    val sizeBytes = file.length()
    if (sizeBytes <= 0L) {
      file.delete()
      pendingFailureCode = ERROR_RECORDING_FAILED
      return
    }
    if (sizeBytes > MAX_UPLOAD_BYTES) {
      file.delete()
      pendingFailureCode = ERROR_TOO_LARGE
      return
    }
    pendingAsset = RecordedAsset(file, durationMs)
    pendingFailureCode = null
  }

  private fun consumeRecording(file: File, durationMs: Long): Map<String, Any> {
    val sizeBytes = file.length()
    if (sizeBytes <= 0L) {
      file.delete()
      throw CodedException(ERROR_RECORDING_FAILED, "The voice recording is empty.", null)
    }
    if (sizeBytes > MAX_UPLOAD_BYTES) {
      file.delete()
      throw CodedException(ERROR_TOO_LARGE, "The voice recording exceeds the maximum allowed size.", null)
    }
    return RecordedAsset(file, durationMs).toMap()
  }

  private suspend fun createPlayerSession(sourceUri: String): Map<String, Any> {
    val uri = parseLocalFileUri(sourceUri)
    val prepared = withContext(Dispatchers.Main) { preparePlayer(uri) }
    return withContext(Dispatchers.Main) {
      val playerId = UUID.randomUUID().toString()
      players[playerId] = prepared
      val duration = runCatching { prepared.duration }.getOrDefault(0).coerceAtLeast(0)
      mapOf("playerId" to playerId, "durationMs" to duration)
    }
  }

  private fun parseLocalFileUri(sourceUri: String): Uri {
    if (sourceUri.indexOf('\u0000') >= 0) {
      throw CodedException(ERROR_INVALID_SOURCE, "The audio source is malformed.", null)
    }
    val uri = try {
      Uri.parse(sourceUri)
    } catch (error: Exception) {
      throw CodedException(ERROR_INVALID_SOURCE, "The audio source is malformed.", error)
    }
    if (uri.scheme != "file" || uri.path.isNullOrEmpty()) {
      throw CodedException(
        ERROR_INVALID_SOURCE,
        "The audio source must be a local file:// URI.",
        null
      )
    }
    return uri
  }

  private suspend fun preparePlayer(uri: Uri): MediaPlayer =
    suspendCancellableCoroutine { continuation ->
      val player = MediaPlayer()
      var completed = false
      fun fail(error: Exception) {
        if (completed) return
        completed = true
        runCatching { player.release() }
        continuation.resumeWithException(error)
      }
      player.setOnPreparedListener { prepared ->
        if (completed) {
          runCatching { prepared.release() }
          return@setOnPreparedListener
        }
        completed = true
        continuation.resume(prepared)
      }
      player.setOnErrorListener { _, _, _ ->
        fail(CodedException(ERROR_PLAYER_FAILED, "The audio player could not be prepared.", null))
        true
      }
      try {
        player.setDataSource(context(), uri)
        player.prepareAsync()
      } catch (error: Exception) {
        fail(CodedException(ERROR_PLAYER_FAILED, "The audio player could not be prepared.", error))
      }
      continuation.invokeOnCancellation {
        runCatching { player.release() }
      }
    }

  private fun player(playerId: String): MediaPlayer =
    players[playerId]
      ?: throw CodedException(ERROR_PLAYER_NOT_FOUND, "The audio player is not available.", null)

  private fun playPlayer(playerId: String) {
    val player = player(playerId)
    try {
      player.start()
    } catch (error: Exception) {
      throw CodedException(ERROR_PLAYER_FAILED, "The audio player could not start.", error)
    }
  }

  private fun pausePlayer(playerId: String) {
    val player = player(playerId)
    try {
      if (player.isPlaying) {
        player.pause()
      }
    } catch (error: Exception) {
      throw CodedException(ERROR_PLAYER_FAILED, "The audio player could not pause.", error)
    }
  }

  private fun seekPlayer(playerId: String, positionMs: Double) {
    val player = player(playerId)
    val requested = if (positionMs.isNaN()) 0.0 else positionMs
    val duration = runCatching { player.duration }.getOrDefault(0).coerceAtLeast(0)
    val target = if (duration > 0) {
      requested.roundToLong().coerceIn(0L, duration.toLong())
    } else {
      requested.roundToLong().coerceAtLeast(0L)
    }
    try {
      player.seekTo(target.toInt())
    } catch (error: Exception) {
      throw CodedException(ERROR_PLAYER_FAILED, "The audio player could not seek.", error)
    }
  }

  private fun playerStatus(playerId: String): Map<String, Any> {
    val player = player(playerId)
    val playing = try {
      player.isPlaying
    } catch (error: Exception) {
      throw CodedException(ERROR_PLAYER_FAILED, "The audio player state is unavailable.", error)
    }
    val position = runCatching { player.currentPosition }.getOrDefault(0).coerceAtLeast(0)
    val duration = runCatching { player.duration }.getOrDefault(0).coerceAtLeast(0)
    return mapOf(
      "playing" to playing,
      "positionMs" to if (duration > 0) position.coerceAtMost(duration) else position,
      "durationMs" to duration,
    )
  }

  private fun releasePlayer(playerId: String) {
    players.remove(playerId)?.let { released ->
      runCatching { released.stop() }
      runCatching { released.release() }
    }
  }

  private fun releaseAllPlayers() {
    val current = players.values.toList()
    players.clear()
    current.forEach { released ->
      runCatching { released.stop() }
      runCatching { released.release() }
    }
  }

  private fun teardown() {
    releaseAllPlayers()
    handler.removeCallbacks(sizeWatchdog)
    val active = recorder
    val file = outputFile
    if (active != null) {
      try {
        active.stop()
      } catch (_: Exception) {
        // Best-effort cleanup: the recording is discarded on module teardown anyway.
      }
      releaseRecorder(active)
    }
    file?.delete()
    resetSession()
    pendingAsset?.file?.delete()
    pendingAsset = null
    pendingFailureCode = null
    cancelRequested = false
  }

  private fun resetSession() {
    handler.removeCallbacks(sizeWatchdog)
    recorder = null
    outputFile = null
    startedAtElapsedMs = 0L
    maxDurationMs = DEFAULT_MAX_DURATION_MS
  }

  private fun clearPending() {
    pendingAsset?.file?.delete()
    pendingAsset = null
    pendingFailureCode = null
    cancelRequested = false
  }

  private fun ensureMicrophonePermission() {
    val grant = ContextCompat.checkSelfPermission(context(), Manifest.permission.RECORD_AUDIO)
    if (grant != PackageManager.PERMISSION_GRANTED) {
      throw CodedException(
        ERROR_PERMISSION_DENIED,
        "Microphone permission is required to record voice messages.",
        null
      )
    }
  }

  private fun createOutputFile(): File {
    val directory = File(appContext.cacheDirectory, CACHE_DIRECTORY_NAME)
    if (!directory.isDirectory && !directory.mkdirs()) {
      throw CodedException(
        ERROR_RECORDING_FAILED,
        "The recording directory could not be prepared.",
        null
      )
    }
    return File(directory, "voice_${timestamp()}.$FILE_EXTENSION")
  }

  private fun timestamp(): String {
    val formatter = SimpleDateFormat("yyyyMMdd'T'HHmmssSSS'Z'", Locale.US)
    formatter.timeZone = TimeZone.getTimeZone("UTC")
    return formatter.format(Date())
  }

  private fun clampMaxDurationMs(requested: Double): Long {
    if (requested.isNaN()) {
      return DEFAULT_MAX_DURATION_MS
    }
    return requested.roundToLong().coerceIn(MIN_MAX_DURATION_MS, DEFAULT_MAX_DURATION_MS)
  }

  private fun failureMessage(code: String): String = when (code) {
    ERROR_TOO_LARGE -> "The voice recording exceeds the maximum allowed size."
    else -> "The voice recording could not be finalized."
  }

  @Suppress("DEPRECATION")
  private fun createMediaRecorder(): MediaRecorder =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      MediaRecorder(context())
    } else {
      MediaRecorder()
    }

  private fun releaseRecorder(target: MediaRecorder) {
    // Every step is best-effort: a recorder that failed mid-flight must never mask the real error.
    runCatching { target.reset() }
    runCatching { target.release() }
  }

  private fun context(): Context =
    appContext.reactContext?.applicationContext
      ?: throw CodedException(
        ERROR_RECORDING_FAILED,
        "The application context is unavailable.",
        null
      )

  private data class RecordedAsset(
    val file: File,
    val durationMs: Long
  ) {
    fun toMap(): Map<String, Any> = mapOf(
      "uri" to Uri.fromFile(file).toString(),
      "fileName" to file.name,
      "mimeType" to MIME_TYPE,
      "durationMs" to durationMs,
      "sizeBytes" to file.length()
    )
  }
}
