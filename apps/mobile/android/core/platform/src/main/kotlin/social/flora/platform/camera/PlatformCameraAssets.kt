package social.flora.platform.camera

import android.content.ContentResolver
import android.content.Context
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.OpenableColumns
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.util.UUID
import social.flora.platform.media.MediaLogic

/** Android adapter for the `flora_camera` cache import and asset metadata. */
class PlatformCameraAssets(context: Context) {
    private val appContext: Context = context.applicationContext ?: context

    private fun cacheRoot(): File = File(appContext.cacheDir, CameraLogic.CACHE_DIRECTORY)

    fun cacheDirectory(): File {
        val directory = cacheRoot()
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw FloraCameraException(
                CameraLogic.ERROR_ASSET_COPY_FAILED,
                "The camera cache directory could not be created.",
            )
        }
        return directory
    }

    fun copyContentUri(uri: Uri): CameraAsset {
        val resolver = appContext.contentResolver
        val displayName = queryDisplayName(resolver, uri)
        val mimeType = CameraLogic.resolveMimeType(resolver.getType(uri), displayName)
        val declaredSize = querySize(resolver, uri)
        if (declaredSize >= 0L) CameraLogic.assertWithinLimit(declaredSize)
        val fileName = CameraLogic.sanitizeFileName(displayName, mimeType)
        val target = File(cacheDirectory(), "${UUID.randomUUID()}_$fileName")
        try {
            val input = resolver.openInputStream(uri)
                ?: throw FloraCameraException(
                    CameraLogic.ERROR_ASSET_COPY_FAILED,
                    "The selected asset could not be read.",
                )
            input.use { copyWithLimit(it, target) }
        } catch (error: FloraCameraException) {
            target.delete()
            throw error
        } catch (error: Exception) {
            target.delete()
            throw FloraCameraException(
                CameraLogic.ERROR_ASSET_COPY_FAILED,
                "The selected asset could not be copied.",
                error,
            )
        }
        return buildAsset(target, mimeType, fileName)
    }

    fun copyCapturedFile(capture: File): CameraAsset {
        val confined = MediaLogic.resolveConfinedPath(capture.path, listOf(cacheRoot()))
            ?: throw FloraCameraException(
                CameraLogic.ERROR_ASSET_COPY_FAILED,
                "The captured photo path is outside the camera cache.",
            )
        val fileName = CameraLogic.sanitizeFileName(confined.name, "image/jpeg")
        val target = File(cacheDirectory(), "${UUID.randomUUID()}_$fileName")
        try {
            confined.inputStream().use { copyWithLimit(it, target) }
        } catch (error: FloraCameraException) {
            target.delete()
            confined.delete()
            throw error
        } catch (error: Exception) {
            target.delete()
            confined.delete()
            throw FloraCameraException(
                CameraLogic.ERROR_ASSET_COPY_FAILED,
                "The captured photo could not be copied.",
                error,
            )
        }
        confined.delete()
        return buildAsset(target, "image/jpeg", fileName)
    }

    fun deleteAssetFile(asset: CameraAsset) {
        MediaLogic.deleteConfinedFile(asset.uri, listOf(cacheRoot()))
    }

    private fun copyWithLimit(input: InputStream, target: File) {
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        var total = 0L
        FileOutputStream(target).use { output ->
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                total += read
                if (CameraLogic.copyWouldExceed(total)) {
                    throw FloraCameraException(
                        CameraLogic.ERROR_ASSET_TOO_LARGE,
                        "The selected asset exceeds the 512 MiB limit.",
                    )
                }
                output.write(buffer, 0, read)
            }
        }
    }

    private fun buildAsset(file: File, mimeType: String, fileName: String): CameraAsset {
        val (width, height) = readDimensions(file, mimeType)
        return CameraAsset(
            uri = Uri.fromFile(file).toString(),
            fileName = fileName,
            mimeType = mimeType,
            width = width,
            height = height,
            sizeBytes = file.length(),
        )
    }

    private fun readDimensions(file: File, mimeType: String): Pair<Int, Int> =
        if (mimeType.startsWith("video/")) {
            readVideoDimensions(file)
        } else {
            readImageDimensions(file)
        }

    private fun readImageDimensions(file: File): Pair<Int, Int> {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.absolutePath, options)
        return options.outWidth.coerceAtLeast(0) to options.outHeight.coerceAtLeast(0)
    }

    private fun readVideoDimensions(file: File): Pair<Int, Int> {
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
            CameraLogic.normalizeDimensions(width, height, rotation)
        } catch (_: RuntimeException) {
            0 to 0
        } finally {
            retriever.release()
        }
    }

    private fun queryDisplayName(resolver: ContentResolver, uri: Uri): String? =
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (index >= 0 && cursor.moveToFirst() && !cursor.isNull(index)) {
                cursor.getString(index)
            } else {
                null
            }
        }

    private fun querySize(resolver: ContentResolver, uri: Uri): Long =
        resolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            val index = cursor.getColumnIndex(OpenableColumns.SIZE)
            if (index >= 0 && cursor.moveToFirst() && !cursor.isNull(index)) {
                cursor.getLong(index)
            } else {
                -1L
            }
        } ?: -1L
}
