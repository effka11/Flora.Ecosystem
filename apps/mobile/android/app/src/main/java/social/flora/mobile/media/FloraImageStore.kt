package social.flora.mobile.media

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import java.io.File
import java.io.FileInputStream
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import social.flora.platform.media.AuthMediaLoader
import social.flora.platform.media.FrcI
import social.flora.platform.media.FrcIOutcome
import social.flora.platform.media.ImageContainer
import social.flora.platform.media.MediaLoadResult
import social.flora.platform.media.MediaLogic
import social.flora.platform.media.MediaLruCache

private val FLORA_MEDIA_UUID_PATTERN =
    Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")

/** Canonical lowercase UUID or `null`; keeps server ids from altering request paths. */
internal fun canonicalFloraMediaUuid(raw: String?): String? {
    val value = raw?.trim()?.lowercase(Locale.ROOT) ?: return null
    return value.takeIf { FLORA_MEDIA_UUID_PATTERN.matches(it) }
}

internal fun postImagePathAndQuery(imageUuid: String): String =
    "/api/auth/posts/images/$imageUuid?fmt=fri"

internal fun avatarImagePathAndQuery(avatarUuid: String): String =
    "/api/auth/avatar/$avatarUuid?fmt=fri"

internal fun messageImageAssetPath(assetUuid: String): String =
    "/api/messaging/image-assets/$assetUuid"

internal fun messageVoiceAssetPath(assetUuid: String): String =
    "/api/messaging/voice-assets/$assetUuid"

/**
 * Downloads and decodes FRI/raster images for the native UI: public post images
 * over FFI `api.download`, encrypted message images decrypted in memory and
 * decoded from an ephemeral cache file. Decoded bitmaps live in a bounded
 * in-memory LRU; E2E plaintext is never published into the persistent media
 * cache and its temporary files are deleted right after decoding.
 */
class FloraImageStore(
    cacheDir: File,
    private val mediaLoader: AuthMediaLoader,
) {
    private val ephemeralDirectory = File(cacheDir, EPHEMERAL_DIRECTORY)
    private val bitmaps = MediaLruCache<String, Bitmap>(
        maxEntries = MAX_BITMAP_ENTRIES,
        maxWeightBytes = MAX_BITMAP_BYTES,
        weigh = { bitmap -> bitmap.byteCount.toLong() },
    )
    private val mutexes = ConcurrentHashMap<String, Mutex>()

    init {
        // A killed process may leave decrypted decode inputs behind; they are always ephemeral.
        runCatching { ephemeralDirectory.deleteRecursively() }
    }

    fun cachedPostImage(imageUuid: String): Bitmap? =
        canonicalFloraMediaUuid(imageUuid)?.let { bitmaps.get(postKey(it)) }

    fun cachedAvatarImage(avatarUuid: String): Bitmap? =
        canonicalFloraMediaUuid(avatarUuid)?.let { bitmaps.get(avatarKey(it)) }

    fun cachedMessageImage(assetUuid: String): Bitmap? =
        canonicalFloraMediaUuid(assetUuid)?.let { bitmaps.get(messageKey(it)) }

    fun cachedLocalImage(path: String): Bitmap? = bitmaps.get(localKey(path))

    /** Decodes a local composer preview (outgoing photo before/while the bubble is optimistic). */
    suspend fun loadLocalImage(path: String): Bitmap? = loadBitmap(localKey(path)) {
        if (path.isBlank()) null else decodeImageFile(path, MESSAGE_IMAGE_MAX_DIMENSION)
    }

    suspend fun loadPostImage(imageUuid: String): Bitmap? {
        val id = canonicalFloraMediaUuid(imageUuid) ?: return null
        return loadBitmap(postKey(id)) {
            val loaded = mediaLoader.load(
                pathAndQuery = postImagePathAndQuery(id),
                contentType = FRC_I_CONTENT_TYPE,
                fileName = "$id.fri",
            )
            val path = (loaded as? MediaLoadResult.Success)?.path ?: return@loadBitmap null
            decodeImageFile(path, POST_IMAGE_MAX_DIMENSION)
        }
    }

    suspend fun loadAvatarImage(avatarUuid: String): Bitmap? {
        val id = canonicalFloraMediaUuid(avatarUuid) ?: return null
        return loadBitmap(avatarKey(id)) {
            val loaded = mediaLoader.load(
                pathAndQuery = avatarImagePathAndQuery(id),
                contentType = FRC_I_CONTENT_TYPE,
                fileName = "$id.fri",
            )
            val path = (loaded as? MediaLoadResult.Success)?.path ?: return@loadBitmap null
            decodeImageFile(path, MediaLogic.AVATAR_MAX_DIMENSION)
        }
    }

    suspend fun loadMessageImage(
        assetUuid: String,
        contentType: String?,
        encryption: FscpMediaEncryption,
    ): Bitmap? {
        val id = canonicalFloraMediaUuid(assetUuid) ?: return null
        return loadBitmap(messageKey(id)) {
            val loaded = mediaLoader.load(
                pathAndQuery = messageImageAssetPath(id),
                contentType = contentType,
                fileName = "$id.bin",
            )
            val path = (loaded as? MediaLoadResult.Success)?.path ?: return@loadBitmap null
            val ciphertext = readFileBytes(path) ?: return@loadBitmap null
            val plaintext = fscpDecryptMedia(encryption, ciphertext) ?: return@loadBitmap null
            decodeImageBytes(plaintext, MESSAGE_IMAGE_MAX_DIMENSION)
        }
    }

    /** Drops decoded bitmaps and temporary files (sign-out / account switch). */
    fun clear() {
        bitmaps.clear()
        mutexes.clear()
        runCatching { ephemeralDirectory.deleteRecursively() }
    }

    private suspend fun loadBitmap(key: String, loader: suspend () -> Bitmap?): Bitmap? {
        bitmaps.get(key)?.let { return it }
        val mutex = mutexes[key] ?: mutexes.putIfAbsent(key, Mutex()) ?: mutexes.getValue(key)
        return mutex.withLock {
            bitmaps.get(key)?.let { return@withLock it }
            val bitmap = try {
                withContext(Dispatchers.IO) { loader() }
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
            if (bitmap != null) bitmaps.put(key, bitmap)
            bitmap
        }
    }

    private fun decodeImageBytes(bytes: ByteArray, maxDimension: Int): Bitmap? {
        if (!ephemeralDirectory.isDirectory && !ephemeralDirectory.mkdirs()) return null
        val temp = File(ephemeralDirectory, "src_${UUID.randomUUID()}.fri")
        return try {
            temp.writeBytes(bytes)
            decodeImageFile(temp.path, maxDimension)
        } catch (_: Exception) {
            null
        } finally {
            temp.delete()
        }
    }

    private fun decodeImageFile(path: String, maxDimension: Int): Bitmap? {
        val header = readHeader(path, MediaLogic.FRC_HEADER_LEN)
        val container = MediaLogic.sniffImageHeader(header).container
        return when (container) {
            ImageContainer.FRC_I -> decodeFrcFile(path, maxDimension)
            ImageContainer.UNKNOWN -> null
            ImageContainer.JPEG,
            ImageContainer.PNG,
            ImageContainer.WEBP,
            -> decodeRasterScaled(path, maxDimension)
        }
    }

    private fun decodeFrcFile(path: String, maxDimension: Int): Bitmap? {
        if (!ephemeralDirectory.isDirectory && !ephemeralDirectory.mkdirs()) return null
        val decoded = File(ephemeralDirectory, "frc_${UUID.randomUUID()}.img")
        return try {
            val outcome = FrcI.decodeFileScaled(
                inputPath = path,
                outputPath = decoded.path,
                maxDimension = maxDimension.coerceAtLeast(1),
                quality = MediaLogic.FRC_DEFAULT_QUALITY,
            )
            if (outcome is FrcIOutcome.Success) {
                decodeRasterScaled(decoded.path, maxDimension)
            } else {
                null
            }
        } finally {
            decoded.delete()
        }
    }

    private fun decodeRasterScaled(path: String, maxDimension: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val sample = MediaLogic.computeSampleSize(bounds.outWidth, bounds.outHeight, maxDimension)
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        val decoded = BitmapFactory.decodeFile(path, options) ?: return null
        val (targetWidth, targetHeight) = MediaLogic.fitWithin(
            decoded.width,
            decoded.height,
            maxDimension,
        )
        if (targetWidth == decoded.width && targetHeight == decoded.height) return decoded
        val scaled = Bitmap.createScaledBitmap(decoded, targetWidth, targetHeight, true)
        if (scaled !== decoded) decoded.recycle()
        return scaled
    }

    private fun readHeader(path: String, length: Int): ByteArray {
        val file = File(path)
        if (!file.isFile || length <= 0) return ByteArray(0)
        return try {
            FileInputStream(file).use { input ->
                val buffer = ByteArray(length)
                val read = input.read(buffer)
                if (read <= 0) ByteArray(0) else buffer.copyOf(read)
            }
        } catch (_: Exception) {
            ByteArray(0)
        }
    }

    private fun readFileBytes(path: String): ByteArray? {
        val file = File(path)
        if (!file.isFile) return null
        val size = file.length()
        if (size <= 0L || size > MAX_MEDIA_CIPHERTEXT_BYTES) return null
        return try {
            file.readBytes()
        } catch (_: Exception) {
            null
        }
    }

    private fun postKey(id: String): String = "post:$id"

    private fun avatarKey(id: String): String = "avatar:$id"

    private fun messageKey(id: String): String = "message:$id"

    private fun localKey(path: String): String = "local:$path"

    private companion object {
        const val FRC_I_CONTENT_TYPE = "image/x-flora-frc-i"
        const val POST_IMAGE_MAX_DIMENSION = 1440
        const val MESSAGE_IMAGE_MAX_DIMENSION = 1280
        const val MAX_BITMAP_ENTRIES = 48
        const val MAX_BITMAP_BYTES = 32L * 1024L * 1024L
        const val EPHEMERAL_DIRECTORY = "image_ephemeral"
        const val MAX_MEDIA_CIPHERTEXT_BYTES = MediaLogic.MAX_MESSAGE_IMAGE_BYTES + 4096L
    }
}
