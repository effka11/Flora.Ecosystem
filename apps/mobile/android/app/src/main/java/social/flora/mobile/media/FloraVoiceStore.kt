package social.flora.mobile.media

import java.io.File
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import social.flora.platform.media.AuthMediaLoader
import social.flora.platform.media.MediaLoadResult
import social.flora.platform.media.MediaLogic

/**
 * Downloads and decrypts E2E voice assets for playback: the encrypted bytes stream through
 * [AuthMediaLoader.load] (`GET /api/messaging/voice-assets/{uuid}`), are opened in memory and
 * written only into an ephemeral cache directory that is wiped on startup, sign-out and [clear].
 */
class FloraVoiceStore(
    cacheDir: File,
    private val mediaLoader: AuthMediaLoader,
) {
    private val ephemeralDirectory = File(cacheDir, EPHEMERAL_DIRECTORY)
    private val cachedPaths = ConcurrentHashMap<String, String>()
    private val mutexes = ConcurrentHashMap<String, Mutex>()

    init {
        // A killed process may leave decrypted audio behind; it is always ephemeral.
        runCatching { ephemeralDirectory.deleteRecursively() }
    }

    /** Already decrypted local `file://` URI of one voice asset, or `null`. */
    fun cachedVoiceUri(assetUuid: String): String? {
        val id = canonicalFloraMediaUuid(assetUuid) ?: return null
        val path = cachedPaths[id] ?: return null
        if (!File(path).isFile) {
            cachedPaths.remove(id)
            return null
        }
        return fileUri(path)
    }

    suspend fun loadMessageVoice(
        assetUuid: String,
        contentType: String?,
        encryption: FscpMediaEncryption,
    ): String? {
        val id = canonicalFloraMediaUuid(assetUuid) ?: return null
        cachedVoiceUri(id)?.let { return it }
        val mutex = mutexes[id] ?: mutexes.putIfAbsent(id, Mutex()) ?: mutexes.getValue(id)
        return mutex.withLock {
            cachedVoiceUri(id)?.let { return@withLock it }
            try {
                withContext(Dispatchers.IO) {
                    val loaded = mediaLoader.load(
                        pathAndQuery = messageVoiceAssetPath(id),
                        contentType = contentType,
                        fileName = "$id.bin",
                    )
                    val cipherPath = (loaded as? MediaLoadResult.Success)?.path
                        ?: return@withContext null
                    val ciphertext = readFileBytes(cipherPath) ?: return@withContext null
                    val plaintext = fscpDecryptMedia(encryption, ciphertext)
                        ?: return@withContext null
                    if (plaintext.isEmpty()) return@withContext null
                    if (!ephemeralDirectory.isDirectory && !ephemeralDirectory.mkdirs()) {
                        return@withContext null
                    }
                    val target = File(ephemeralDirectory, "voice_$id.${voiceExtension(contentType)}")
                    try {
                        target.writeBytes(plaintext)
                    } catch (_: Exception) {
                        target.delete()
                        return@withContext null
                    }
                    cachedPaths[id] = target.path
                    fileUri(target.path)
                }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
        }
    }

    /** Drops decrypted audio files and their paths (sign-out / account switch). */
    fun clear() {
        cachedPaths.clear()
        mutexes.clear()
        runCatching { ephemeralDirectory.deleteRecursively() }
    }

    private fun readFileBytes(path: String): ByteArray? {
        val file = File(path)
        if (!file.isFile) return null
        val size = file.length()
        if (size <= 0L || size > MAX_VOICE_CIPHERTEXT_BYTES) return null
        return try {
            file.readBytes()
        } catch (_: Exception) {
            null
        }
    }

    private fun voiceExtension(contentType: String?): String {
        val value = contentType?.trim()?.lowercase(Locale.ROOT).orEmpty()
        return when {
            value.contains("webm") -> "webm"
            value.contains("ogg") -> "ogg"
            value.contains("3gp") -> "3gp"
            value.contains("caf") -> "caf"
            value.contains("mpeg") && !value.contains("mp4") -> "mp3"
            else -> "m4a"
        }
    }

    private fun fileUri(path: String): String =
        MediaLogic.toFileUri(path) ?: "file://$path"

    private companion object {
        const val EPHEMERAL_DIRECTORY = "voice_ephemeral"
        val MAX_VOICE_CIPHERTEXT_BYTES: Long = FSCP_MEDIA_VOICE_STREAM_CAP + 4096L
    }
}
