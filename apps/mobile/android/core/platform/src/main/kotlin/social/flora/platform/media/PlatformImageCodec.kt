package social.flora.platform.media

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.util.UUID

data class ImageAssetInput(
    val path: String,
    val mimeType: String? = null,
    val fileName: String? = null,
    val sizeBytes: Long? = null,
    val width: Int? = null,
    val height: Int? = null,
)

data class PreparedImageFile(
    val uri: String,
    val path: String,
    val fileName: String,
    val mimeType: String,
    val width: Int,
    val height: Int,
    val sizeBytes: Long,
    val processed: Boolean,
)

/**
 * Android image adapter: FRC-I decode/scale when `libfrc_i_mobile_ffi.so` is
 * present, `BitmapFactory`/`Bitmap.compress` as the JPEG/PNG fallback. Local
 * input and output paths must resolve inside [allowedRoots] (default: the app
 * cache directory). The decision rules (limits, MIME, dimensions, quality) live
 * in [MediaLogic]; this class only touches files, bitmaps and the native decoder.
 */
class PlatformImageCodec(
    context: Context,
    private val allowedRoots: List<File> = listOf((context.applicationContext ?: context).cacheDir),
) {
    private val appContext: Context = context.applicationContext ?: context

    fun prepareAvatar(input: ImageAssetInput): PreparedImageFile {
        val sourcePath = requirePath(input.path)
        val initialType = MediaLogic.normalizeAvatarMime(input.mimeType, input.fileName)
        val initialSize = input.sizeBytes ?: fileSize(sourcePath)
        var outputPath = sourcePath
        var type = initialType
        var processed = false

        if (MediaLogic.avatarNeedsProcessing(input.mimeType, initialSize)) {
            val target = newOutputFile(MediaLogic.AVATAR_OUTPUT_PREFIX, "jpg")
            val transcoded = transcode(
                inputPath = sourcePath,
                outputPath = target.path,
                maxDimension = MediaLogic.AVATAR_MAX_DIMENSION,
                quality = MediaLogic.AVATAR_QUALITY,
                format = DecodedImageFormat.JPEG,
            )
            if (transcoded != null) {
                outputPath = target.path
                type = transcoded.mimeType
                processed = true
            } else {
                target.delete()
            }
        }

        val finalSize = fileSize(outputPath)
        if (finalSize > MediaLogic.MAX_AVATAR_BYTES) {
            throw FloraMediaException("too_large", "Файл не должен превышать 2 МБ.")
        }
        val (width, height) = readBounds(outputPath) ?: (0 to 0)
        return PreparedImageFile(
            uri = Uri.fromFile(File(outputPath)).toString(),
            path = outputPath,
            fileName = MediaLogic.avatarFileNameForType(type),
            mimeType = type,
            width = width,
            height = height,
            sizeBytes = finalSize,
            processed = processed,
        )
    }

    fun prepareMessageImage(input: ImageAssetInput): PreparedImageFile {
        val sourcePath = requirePath(input.path)
        val initialType = MediaLogic.normalizeImageMime(input.mimeType, input.fileName)
        val initialSize = input.sizeBytes ?: fileSizeOrNull(sourcePath)
        var outputPath = sourcePath
        var type = initialType
        var processed = false

        if (
            MediaLogic.messageImageNeedsProcessing(
                initialType = initialType,
                sizeBytes = initialSize,
                width = input.width,
                height = input.height,
            )
        ) {
            val target = newOutputFile(MediaLogic.PHOTO_OUTPUT_PREFIX, "jpg")
            val transcoded = transcode(
                inputPath = sourcePath,
                outputPath = target.path,
                maxDimension = MediaLogic.MESSAGE_IMAGE_MAX_LONG_SIDE,
                quality = MediaLogic.MESSAGE_IMAGE_QUALITY,
                format = DecodedImageFormat.JPEG,
            )
            if (transcoded != null) {
                outputPath = target.path
                type = transcoded.mimeType
                processed = true
            } else {
                target.delete()
                if (initialType == null) {
                    throw FloraMediaException(
                        "unsupported_type",
                        "Поддерживаются JPEG, PNG и WebP до 5 МБ.",
                    )
                }
            }
        }

        val finalSize = fileSize(outputPath)
        if (finalSize > MediaLogic.MAX_MESSAGE_IMAGE_BYTES) {
            throw FloraMediaException("too_large", "Фото слишком большое даже после сжатия.")
        }
        val resolvedType = type ?: "image/jpeg"
        val (width, height) = readBounds(outputPath) ?: (0 to 0)
        return PreparedImageFile(
            uri = Uri.fromFile(File(outputPath)).toString(),
            path = outputPath,
            fileName = MediaLogic.fileNameForImageType(resolvedType),
            mimeType = resolvedType,
            width = width,
            height = height,
            sizeBytes = finalSize,
            processed = processed,
        )
    }

    fun preparePostImage(input: ImageAssetInput): PreparedImageFile {
        val sourcePath = requirePath(input.path)
        val initialType = MediaLogic.normalizeImageMime(input.mimeType, input.fileName)
            ?: throw FloraMediaException("unsupported_type", "Поддерживаются JPEG, PNG и WebP до 5 МБ.")
        val initialSize = input.sizeBytes ?: fileSizeOrNull(sourcePath)
        var outputPath = sourcePath
        var type = initialType
        var processed = false

        if (MediaLogic.postImageNeedsProcessing(initialSize)) {
            val target = newOutputFile(MediaLogic.PHOTO_OUTPUT_PREFIX, "jpg")
            val transcoded = transcode(
                inputPath = sourcePath,
                outputPath = target.path,
                maxDimension = MediaLogic.POST_IMAGE_MAX_DIMENSION,
                quality = MediaLogic.POST_IMAGE_QUALITY,
                format = DecodedImageFormat.JPEG,
            )
            if (transcoded != null) {
                outputPath = target.path
                type = transcoded.mimeType
                processed = true
            } else {
                target.delete()
            }
        }

        val finalSize = fileSize(outputPath)
        if (finalSize > MediaLogic.MAX_POST_IMAGE_BYTES) {
            throw FloraMediaException("too_large", "Фото слишком большое даже после сжатия.")
        }
        val (width, height) = readBounds(outputPath) ?: (0 to 0)
        return PreparedImageFile(
            uri = Uri.fromFile(File(outputPath)).toString(),
            path = outputPath,
            fileName = MediaLogic.fileNameForImageType(type),
            mimeType = type,
            width = width,
            height = height,
            sizeBytes = finalSize,
            processed = processed,
        )
    }

    /** Decodes FRC-I or raster input into [outputPath] at [maxDimension] and [quality]. */
    fun transcode(
        inputPath: String,
        outputPath: String,
        maxDimension: Int,
        quality: Int,
        format: DecodedImageFormat = DecodedImageFormat.JPEG,
    ): DecodedImageFormat? {
        val input = MediaLogic.resolveConfinedPath(inputPath, allowedRoots)?.path ?: return null
        val output = MediaLogic.resolveConfinedPath(outputPath, allowedRoots)?.path ?: return null
        val header = readHeaderBytes(input, MediaLogic.FRC_HEADER_LEN)
        val info = MediaLogic.sniffImageHeader(header)
        return when (info.container) {
            ImageContainer.FRC_I -> transcodeFrc(input, output, maxDimension, quality, format)
            ImageContainer.UNKNOWN -> null
            ImageContainer.JPEG, ImageContainer.PNG, ImageContainer.WEBP -> {
                if (compressRaster(input, output, maxDimension, quality, format)) format else null
            }
        }
    }

    fun decodeFrcScaled(
        inputPath: String,
        outputPath: String,
        maxDimension: Int,
        quality: Int = MediaLogic.FRC_DEFAULT_QUALITY,
    ): DecodedImageFormat {
        val input = MediaLogic.resolveConfinedPath(inputPath, allowedRoots)?.path
        val output = MediaLogic.resolveConfinedPath(outputPath, allowedRoots)?.path
        if (input == null || output == null) {
            throw FloraMediaException("invalid_path", "The media path is invalid.")
        }
        return when (
            val outcome = FrcI.decodeFileScaled(input, output, maxDimension, quality)
        ) {
            is FrcIOutcome.Success -> outcome.value
            FrcIOutcome.Unavailable -> throw FloraMediaException(
                "frc_unavailable",
                "FRC-I native decoder is unavailable.",
            )
            is FrcIOutcome.Failure -> throw FloraMediaException(
                "frc_codec",
                outcome.message,
            )
        }
    }

    /** Human-readable FRC-I info from the 20-byte header without decoding the body. */
    fun readImageBounds(inputPath: String): Pair<Int, Int>? = readBounds(inputPath)

    /**
     * Decodes a raster/FRC file into a software bitmap no larger than
     * [maxDimension] on the long side (avatar preview path).
     */
    fun decodeScaledBitmap(
        inputPath: String,
        maxDimension: Int = MediaLogic.AVATAR_MAX_DIMENSION,
    ): Bitmap? {
        val path = MediaLogic.resolveConfinedPath(inputPath, allowedRoots)?.path ?: return null
        val header = readHeaderBytes(path, MediaLogic.FRC_HEADER_LEN)
        val info = MediaLogic.sniffImageHeader(header)
        if (info.container == ImageContainer.FRC_I) {
            val temp = newOutputFile("decoded", "img")
            val outcome = FrcI.decodeFileScaled(
                path,
                temp.path,
                maxDimension.coerceAtLeast(1),
                MediaLogic.AVATAR_QUALITY,
            )
            if (outcome !is FrcIOutcome.Success) {
                temp.delete()
                return null
            }
            val bitmap = decodeScaledRaster(temp.path, maxDimension)
            temp.delete()
            return bitmap
        }
        return decodeScaledRaster(path, maxDimension)
    }

    fun readHeaderBytes(inputPath: String, length: Int): ByteArray {
        val path = MediaLogic.resolveConfinedPath(inputPath, allowedRoots)?.path ?: return ByteArray(0)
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

    private fun transcodeFrc(
        inputPath: String,
        outputPath: String,
        maxDimension: Int,
        quality: Int,
        format: DecodedImageFormat,
    ): DecodedImageFormat? {
        val temp = newOutputFile("frc", "img")
        val outcome = FrcI.decodeFileScaled(inputPath, temp.path, maxDimension, quality)
        if (outcome !is FrcIOutcome.Success) {
            temp.delete()
            return null
        }
        val decodedFormat = outcome.value
        val written = if (decodedFormat == format) {
            replaceFile(temp, File(outputPath))
        } else {
            compressRaster(temp.path, outputPath, maxDimension, quality, format)
        }
        temp.delete()
        return if (written) format else null
    }

    private fun replaceFile(source: File, target: File): Boolean {
        return try {
            target.parentFile?.mkdirs()
            if (target.exists()) target.delete()
            if (source.renameTo(target)) return true
            source.inputStream().use { input ->
                FileOutputStream(target).use { output -> input.copyTo(output) }
            }
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun readBounds(inputPath: String): Pair<Int, Int>? {
        val path = MediaLogic.resolveConfinedPath(inputPath, allowedRoots)?.path ?: return null
        val header = readHeaderBytes(path, MediaLogic.FRC_HEADER_LEN)
        if (MediaLogic.sniffImageHeader(header).container == ImageContainer.FRC_I) {
            return when (val outcome = FrcI.readInfo(path)) {
                is FrcIOutcome.Success -> outcome.value.width to outcome.value.height
                else -> null
            }
        }
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(path, options)
        if (options.outWidth <= 0 || options.outHeight <= 0) return null
        return options.outWidth to options.outHeight
    }

    private fun decodeScaledRaster(inputPath: String, maxDimension: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(inputPath, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        val sample = MediaLogic.computeSampleSize(bounds.outWidth, bounds.outHeight, maxDimension)
        val options = BitmapFactory.Options().apply { inSampleSize = sample }
        val decoded = BitmapFactory.decodeFile(inputPath, options) ?: return null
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

    private fun compressRaster(
        inputPath: String,
        outputPath: String,
        maxDimension: Int,
        quality: Int,
        format: DecodedImageFormat,
    ): Boolean {
        val bitmap = decodeScaledRaster(inputPath, maxDimension) ?: return false
        return try {
            val target = File(outputPath)
            target.parentFile?.mkdirs()
            FileOutputStream(target).use { output ->
                val compressFormat = when (format) {
                    DecodedImageFormat.JPEG -> Bitmap.CompressFormat.JPEG
                    DecodedImageFormat.PNG -> Bitmap.CompressFormat.PNG
                }
                val clampedQuality = quality.coerceIn(1, 100)
                bitmap.compress(compressFormat, clampedQuality, output)
            }
        } catch (_: Exception) {
            File(outputPath).delete()
            false
        } finally {
            bitmap.recycle()
        }
    }

    private fun requirePath(rawPath: String): String =
        MediaLogic.resolveConfinedPath(rawPath, allowedRoots)?.path
            ?: throw FloraMediaException("invalid_path", "The media path is invalid.")

    private fun fileSize(path: String): Long {
        val file = File(path)
        if (!file.isFile) {
            throw FloraMediaException("file_missing", "The media file is missing.")
        }
        return file.length()
    }

    private fun fileSizeOrNull(path: String): Long? {
        val file = File(path)
        return if (file.isFile) file.length() else null
    }

    private fun newOutputFile(prefix: String, extension: String): File {
        val directory = File(appContext.cacheDir, MediaLogic.MEDIA_CACHE_DIRECTORY)
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw FloraMediaException("cache_unavailable", "The media cache directory is unavailable.")
        }
        return File(directory, "${prefix}_${UUID.randomUUID()}.$extension")
    }
}
