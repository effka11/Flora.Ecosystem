package social.flora.platform.audio

import android.content.Context
import android.media.MediaPlayer
import android.net.Uri
import java.util.UUID
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.suspendCancellableCoroutine

data class AudioPlayerHandle(
    val playerId: String,
    val durationMs: Long,
)

/**
 * Android adapter over [MediaPlayer] mirroring the `flora_audio` player session
 * contract (local `file://` sources only, explicit release).
 */
class AudioPlayer(context: Context) {
    private val appContext: Context = context.applicationContext ?: context
    private val players = mutableMapOf<String, MediaPlayer>()

    suspend fun createPlayer(sourceUri: String): AudioPlayerHandle {
        val uri = parseLocalFileUri(sourceUri)
        val prepared = preparePlayer(uri)
        val playerId = UUID.randomUUID().toString()
        players[playerId] = prepared
        val duration = runCatching { prepared.duration }.getOrDefault(0).coerceAtLeast(0)
        return AudioPlayerHandle(playerId = playerId, durationMs = duration.toLong())
    }

    fun play(playerId: String) {
        val player = player(playerId)
        try {
            player.start()
        } catch (error: Exception) {
            throw FloraAudioException(
                AudioLogic.ERROR_PLAYER_FAILED,
                "The audio player could not start.",
                error,
            )
        }
    }

    fun pause(playerId: String) {
        val player = player(playerId)
        try {
            if (player.isPlaying) player.pause()
        } catch (error: Exception) {
            throw FloraAudioException(
                AudioLogic.ERROR_PLAYER_FAILED,
                "The audio player could not pause.",
                error,
            )
        }
    }

    fun seekTo(playerId: String, positionMs: Double) {
        val player = player(playerId)
        val duration = runCatching { player.duration }.getOrDefault(0).coerceAtLeast(0)
        val target = AudioLogic.clampSeekTarget(positionMs, duration.toLong())
        try {
            player.seekTo(target.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
        } catch (error: Exception) {
            throw FloraAudioException(
                AudioLogic.ERROR_PLAYER_FAILED,
                "The audio player could not seek.",
                error,
            )
        }
    }

    fun status(playerId: String): AudioPlayerStatus {
        val player = player(playerId)
        val playing = try {
            player.isPlaying
        } catch (error: Exception) {
            throw FloraAudioException(
                AudioLogic.ERROR_PLAYER_FAILED,
                "The audio player state is unavailable.",
                error,
            )
        }
        val position = runCatching { player.currentPosition }.getOrDefault(0).coerceAtLeast(0)
        val duration = runCatching { player.duration }.getOrDefault(0).coerceAtLeast(0)
        return AudioLogic.playerStatus(
            playing = playing,
            positionMs = position.toLong(),
            durationMs = duration.toLong(),
        )
    }

    fun releasePlayer(playerId: String) {
        players.remove(playerId)?.let(::release)
    }

    fun releaseAll() {
        val current = players.values.toList()
        players.clear()
        current.forEach(::release)
    }

    private fun parseLocalFileUri(sourceUri: String): Uri {
        if (!AudioLogic.isValidLocalFileUri(sourceUri)) {
            throw FloraAudioException(
                AudioLogic.ERROR_INVALID_SOURCE,
                "The audio source is malformed.",
            )
        }
        val uri = try {
            Uri.parse(sourceUri)
        } catch (error: Exception) {
            throw FloraAudioException(
                AudioLogic.ERROR_INVALID_SOURCE,
                "The audio source is malformed.",
                error,
            )
        }
        if (uri.scheme != "file" || uri.path.isNullOrEmpty()) {
            throw FloraAudioException(
                AudioLogic.ERROR_INVALID_SOURCE,
                "The audio source must be a local file:// URI.",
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
                fail(
                    FloraAudioException(
                        AudioLogic.ERROR_PLAYER_FAILED,
                        "The audio player could not be prepared.",
                    ),
                )
                true
            }
            try {
                player.setDataSource(appContext, uri)
                player.prepareAsync()
            } catch (error: Exception) {
                fail(
                    FloraAudioException(
                        AudioLogic.ERROR_PLAYER_FAILED,
                        "The audio player could not be prepared.",
                        error,
                    ),
                )
            }
            continuation.invokeOnCancellation {
                runCatching { player.release() }
            }
        }

    private fun player(playerId: String): MediaPlayer =
        players[playerId] ?: throw FloraAudioException(
            AudioLogic.ERROR_PLAYER_NOT_FOUND,
            "The audio player is not available.",
        )

    private fun release(player: MediaPlayer) {
        runCatching { player.stop() }
        runCatching { player.release() }
    }
}
