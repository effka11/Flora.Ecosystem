package expo.modules.floracamera

import android.content.ContentResolver
import android.content.Context
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.OpenableColumns
import java.io.File
import java.io.FileOutputStream
import java.io.InputStream
import java.util.Locale
import java.util.UUID

internal const val SOURCE_CAMERA = "camera"
internal const val SOURCE_GALLERY = "gallery"
internal const val MEDIA_IMAGES = "images"
internal const val MEDIA_VIDEOS = "videos"
internal const val MEDIA_ALL = "all"

internal const val CACHE_DIRECTORY = "flora_camera"
internal const val MAX_ASSET_BYTES = 512L * 1024L * 1024L
private const val MAX_FILE_NAME_LENGTH = 120

internal const val ERROR_INVALID_OPTIONS = "invalid_options"
internal const val ERROR_PERMISSION_DENIED = "permission_denied"
internal const val ERROR_CAMERA_UNAVAILABLE = "camera_unavailable"
internal const val ERROR_ASSET_TOO_LARGE = "asset_too_large"
internal const val ERROR_ASSET_UNSUPPORTED_TYPE = "asset_unsupported_type"
internal const val ERROR_ASSET_COPY_FAILED = "asset_copy_failed"
internal const val ERROR_NATIVE_FAILURE = "native_failure"

internal val ALLOWED_MIME_TYPES: Set<String> = setOf(
  "image/jpeg",
  "image/png",
  "image/webp",
  "image/heic",
  "video/mp4",
  "video/quicktime",
)

internal fun cameraCacheDirectory(context: Context): File {
  val directory = File(context.cacheDir, CACHE_DIRECTORY)
  if (!directory.isDirectory && !directory.mkdirs()) {
    throw FloraCameraException(
      ERROR_ASSET_COPY_FAILED,
      "The camera cache directory could not be created.",
    )
  }
  return directory
}

internal fun sanitizeFileName(raw: String?, mimeType: String): String {
  val lastSegment = raw.orEmpty()
    .substringAfterLast('/')
    .substringAfterLast('\\')
  val cleaned = lastSegment
    .filterNot { it.isISOControl() }
    .replace("/", "")
    .replace("\\", "")
    .trim()
  val candidate = cleaned.take(MAX_FILE_NAME_LENGTH)
  if (candidate.isEmpty() || candidate == "." || candidate == "..") {
    return "asset.${fileExtensionForMimeType(mimeType)}"
  }
  return if (candidate.contains('.')) {
    candidate
  } else {
    "$candidate.${fileExtensionForMimeType(mimeType)}"
  }
}

internal fun copyContentUri(context: Context, uri: Uri): Map<String, Any> {
  val resolver = context.contentResolver
  val displayName = queryDisplayName(resolver, uri)
  val mimeType = resolveMimeType(resolver, uri, displayName)
  val declaredSize = querySize(resolver, uri)
  if (declaredSize > MAX_ASSET_BYTES) {
    throw FloraCameraException(
      ERROR_ASSET_TOO_LARGE,
      "The selected asset exceeds the 512 MiB limit.",
    )
  }
  val fileName = sanitizeFileName(displayName, mimeType)
  val target = File(cameraCacheDirectory(context), "${UUID.randomUUID()}_$fileName")
  try {
    val input = resolver.openInputStream(uri)
      ?: throw FloraCameraException(
        ERROR_ASSET_COPY_FAILED,
        "The selected asset could not be read.",
      )
    input.use { copyWithLimit(it, target) }
  } catch (error: FloraCameraException) {
    target.delete()
    throw error
  } catch (error: Exception) {
    target.delete()
    throw FloraCameraException(
      ERROR_ASSET_COPY_FAILED,
      "The selected asset could not be copied.",
      error,
    )
  }
  return buildAsset(target, mimeType, fileName)
}

internal fun copyCapturedFile(context: Context, capture: File): Map<String, Any> {
  val fileName = sanitizeFileName(capture.name, "image/jpeg")
  val target = File(cameraCacheDirectory(context), "${UUID.randomUUID()}_$fileName")
  try {
    capture.inputStream().use { copyWithLimit(it, target) }
  } catch (error: FloraCameraException) {
    target.delete()
    capture.delete()
    throw error
  } catch (error: Exception) {
    target.delete()
    capture.delete()
    throw FloraCameraException(
      ERROR_ASSET_COPY_FAILED,
      "The captured photo could not be copied.",
      error,
    )
  }
  capture.delete()
  return buildAsset(target, "image/jpeg", fileName)
}

internal fun deleteAssetFile(asset: Map<String, Any>) {
  val uri = asset["uri"] as? String ?: return
  val path = Uri.parse(uri).path ?: return
  File(path).delete()
}

private fun copyWithLimit(input: InputStream, target: File) {
  val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
  var total = 0L
  FileOutputStream(target).use { output ->
    while (true) {
      val read = input.read(buffer)
      if (read < 0) break
      total += read
      if (total > MAX_ASSET_BYTES) {
        throw FloraCameraException(
          ERROR_ASSET_TOO_LARGE,
          "The selected asset exceeds the 512 MiB limit.",
        )
      }
      output.write(buffer, 0, read)
    }
  }
}

private fun resolveMimeType(
  resolver: ContentResolver,
  uri: Uri,
  displayName: String?,
): String {
  val declared = normalizeMimeType(resolver.getType(uri))
  val inferred = mimeTypeFromFileName(displayName)
  val mimeType = declared?.takeIf { it in ALLOWED_MIME_TYPES } ?: inferred
  if (mimeType == null || mimeType !in ALLOWED_MIME_TYPES) {
    throw FloraCameraException(
      ERROR_ASSET_UNSUPPORTED_TYPE,
      "The selected asset type is not supported.",
    )
  }
  return mimeType
}

private fun normalizeMimeType(raw: String?): String? {
  if (raw == null) return null
  val normalized = raw.substringBefore(';').trim().lowercase(Locale.ROOT)
  return normalized.ifEmpty { null }
}

private fun mimeTypeFromFileName(name: String?): String? {
  val extension = name
    ?.substringAfterLast('.', missingDelimiterValue = "")
    ?.lowercase(Locale.ROOT)
    ?: return null
  return when (extension) {
    "jpg", "jpeg" -> "image/jpeg"
    "png" -> "image/png"
    "webp" -> "image/webp"
    "heic" -> "image/heic"
    "mp4" -> "video/mp4"
    "mov" -> "video/quicktime"
    else -> null
  }
}

private fun fileExtensionForMimeType(mimeType: String): String = when (mimeType) {
  "image/jpeg" -> "jpg"
  "image/png" -> "png"
  "image/webp" -> "webp"
  "image/heic" -> "heic"
  "video/mp4" -> "mp4"
  "video/quicktime" -> "mov"
  else -> "bin"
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

private fun buildAsset(file: File, mimeType: String, fileName: String): Map<String, Any> {
  val (width, height) = readDimensions(file, mimeType)
  return mapOf(
    "uri" to Uri.fromFile(file).toString(),
    "fileName" to fileName,
    "mimeType" to mimeType,
    "width" to width,
    "height" to height,
    "sizeBytes" to file.length(),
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
    if (rotation == 90 || rotation == 270) {
      height to width
    } else {
      width to height
    }
  } catch (_: RuntimeException) {
    0 to 0
  } finally {
    retriever.release()
  }
}
