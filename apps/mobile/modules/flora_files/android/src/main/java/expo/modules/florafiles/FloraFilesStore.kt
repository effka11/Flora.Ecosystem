package expo.modules.florafiles

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import expo.modules.kotlin.exception.CodedException
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.Locale

internal class FloraFilesException(
  code: String,
  message: String,
  cause: Throwable? = null,
) : CodedException(code, message, cause)

internal object FloraFilesLimits {
  const val CACHE_DIRECTORY_NAME = "flora_files"
  const val MAX_FILE_BYTES = 64L * 1024L * 1024L
  const val MAX_SELECTION_BYTES = 256L * 1024L * 1024L
  const val MAX_NAME_LENGTH = 128
  const val DEFAULT_FILE_NAME = "file"
  const val DEFAULT_MIME_TYPE = "application/octet-stream"
}

/**
 * Owns the `flora_files` cache directory: imports picked documents, describes cached files
 * and enforces the cache-only URI boundary. No path or byte payload is ever logged.
 */
internal class FloraFilesStore(private val context: Context) {
  private val contentResolver: ContentResolver
    get() = context.contentResolver

  @Synchronized
  fun importPicked(uris: List<Uri>): List<Map<String, Any>> {
    if (uris.isEmpty()) {
      return emptyList()
    }

    val directory = ensureCacheDirectory()
    val imported = mutableListOf<File>()
    val assets = mutableListOf<Map<String, Any>>()
    var totalBytes = 0L

    try {
      for (source in uris) {
        val displayName = queryDisplayName(source) ?: source.lastPathSegment
        val declaredSize = querySize(source)

        if (declaredSize != null) {
          if (declaredSize > FloraFilesLimits.MAX_FILE_BYTES) {
            throw fileTooLarge()
          }
          if (declaredSize > FloraFilesLimits.MAX_SELECTION_BYTES - totalBytes) {
            throw selectionTooLarge()
          }
        }

        val target = uniqueTarget(directory, sanitizeFloraFileName(displayName))
        val copiedBytes = try {
          copyBounded(source, target)
        } catch (cause: Exception) {
          target.delete()
          throw cause
        }

        if (copiedBytes > FloraFilesLimits.MAX_FILE_BYTES) {
          target.delete()
          throw fileTooLarge()
        }
        totalBytes += copiedBytes
        if (totalBytes > FloraFilesLimits.MAX_SELECTION_BYTES) {
          target.delete()
          throw selectionTooLarge()
        }

        imported.add(target)
        assets.add(
          mapOf(
            "uri" to Uri.fromFile(target).toString(),
            "name" to target.name,
            "mimeType" to (contentResolver.getType(source) ?: mimeTypeFromName(target.name)),
            "sizeBytes" to target.length(),
          ),
        )
      }
    } catch (cause: Exception) {
      imported.forEach { it.delete() }
      throw cause
    }

    return assets
  }

  @Synchronized
  fun getInfo(uri: String): Map<String, Any?> {
    val file = resolveCacheFile(uri)
    val exists = file.isFile
    return mapOf(
      "exists" to exists,
      "sizeBytes" to (if (exists) file.length() else 0L),
      "mimeType" to (if (exists) mimeTypeFromName(file.name) else null),
    )
  }

  @Synchronized
  fun deleteCacheFile(uri: String) {
    val file = resolveCacheFile(uri)
    if (file.isFile && !file.delete() && file.exists()) {
      throw writeFailed("The cached file could not be deleted.")
    }
  }

  @Synchronized
  fun clearCache() {
    val directory = ensureCacheDirectory()
    directory.listFiles()?.forEach { entry ->
      if (!entry.deleteRecursively() && entry.exists()) {
        throw writeFailed("A cached file could not be deleted.")
      }
    }
  }

  private fun ensureCacheDirectory(): File {
    val directory = File(context.cacheDir, FloraFilesLimits.CACHE_DIRECTORY_NAME)
    if (!directory.isDirectory && !directory.mkdirs()) {
      throw writeFailed("The flora_files cache directory is unavailable.")
    }
    return directory
  }

  private fun resolveCacheFile(uri: String): File {
    val parsed = try {
      Uri.parse(uri)
    } catch (cause: Exception) {
      throw outsideCache("The file URI is malformed.", cause)
    }
    if (parsed.scheme != ContentResolver.SCHEME_FILE) {
      throw outsideCache("Only file:// URIs inside the flora_files cache are accepted.")
    }
    val path = parsed.path ?: throw outsideCache("The file URI has no path.")
    if (path.indexOf('\u0000') >= 0) {
      throw outsideCache("The file URI is malformed.")
    }

    val root = try {
      File(context.cacheDir, FloraFilesLimits.CACHE_DIRECTORY_NAME).canonicalFile
    } catch (cause: IOException) {
      throw outsideCache("The flora_files cache directory could not be resolved.", cause)
    }
    val candidate = try {
      File(path).canonicalFile
    } catch (cause: IOException) {
      throw outsideCache("The file URI could not be resolved.", cause)
    }

    if (candidate == root) {
      throw outsideCache("The flora_files cache directory is not a file.")
    }
    if (!candidate.path.startsWith(root.path + File.separator)) {
      throw outsideCache("The file URI points outside the flora_files cache.")
    }
    return candidate
  }

  private fun uniqueTarget(directory: File, sanitizedName: String): File {
    val direct = File(directory, sanitizedName)
    if (!direct.exists()) {
      return direct
    }

    val dot = sanitizedName.lastIndexOf('.')
    val base = if (dot > 0) sanitizedName.substring(0, dot) else sanitizedName
    val extension = if (dot > 0) sanitizedName.substring(dot) else ""
    var index = 1
    while (true) {
      val candidate = File(directory, "$base-$index$extension")
      if (!candidate.exists()) {
        return candidate
      }
      index += 1
    }
  }

  private fun copyBounded(source: Uri, target: File): Long {
    val input = try {
      contentResolver.openInputStream(source)
    } catch (cause: Exception) {
      throw FloraFilesException("read_failed", "The selected document could not be opened.", cause)
    } ?: throw FloraFilesException("read_failed", "The selected document could not be opened.")

    var total = 0L
    try {
      input.use { stream ->
        FileOutputStream(target).use { output ->
          val buffer = ByteArray(BUFFER_SIZE)
          while (true) {
            val read = stream.read(buffer)
            if (read < 0) {
              break
            }
            total += read
            if (total > FloraFilesLimits.MAX_FILE_BYTES) {
              throw fileTooLarge()
            }
            output.write(buffer, 0, read)
          }
          output.flush()
        }
      }
    } catch (cause: FloraFilesException) {
      throw cause
    } catch (cause: Exception) {
      throw FloraFilesException("read_failed", "The selected document could not be copied.", cause)
    }
    return total
  }

  private fun queryDisplayName(uri: Uri): String? {
    return try {
      contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { cursor ->
          if (!cursor.moveToFirst()) {
            return@use null
          }
          val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
          if (index >= 0 && !cursor.isNull(index)) cursor.getString(index) else null
        }
    } catch (cause: Exception) {
      null
    }
  }

  private fun querySize(uri: Uri): Long? {
    return try {
      contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)
        ?.use { cursor ->
          if (!cursor.moveToFirst()) {
            return@use null
          }
          val index = cursor.getColumnIndex(OpenableColumns.SIZE)
          if (index >= 0 && !cursor.isNull(index)) {
            cursor.getLong(index).takeIf { it >= 0 }
          } else {
            null
          }
        }
    } catch (cause: Exception) {
      null
    }
  }

  private fun mimeTypeFromName(name: String): String {
    val extension = name.substringAfterLast('.', "").lowercase(Locale.ROOT)
    if (extension.isEmpty()) {
      return FloraFilesLimits.DEFAULT_MIME_TYPE
    }
    return MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension)
      ?: FloraFilesLimits.DEFAULT_MIME_TYPE
  }

  private fun fileTooLarge(): FloraFilesException = FloraFilesException(
    "file_too_large",
    "The selected document exceeds the ${FloraFilesLimits.MAX_FILE_BYTES} byte per-file limit.",
  )

  private fun selectionTooLarge(): FloraFilesException = FloraFilesException(
    "selection_too_large",
    "The selection exceeds the ${FloraFilesLimits.MAX_SELECTION_BYTES} byte total limit.",
  )

  private fun outsideCache(message: String, cause: Throwable? = null): FloraFilesException =
    FloraFilesException("outside_cache", message, cause)

  private fun writeFailed(message: String): FloraFilesException =
    FloraFilesException("write_failed", message)

  private companion object {
    const val BUFFER_SIZE = 64 * 1024
  }
}

/**
 * Mirrors `sanitizeFloraFileName` in `src/flora_files.ts`: last path segment only,
 * ISO control characters removed, runs of ASCII spaces collapsed, whitespace and dots
 * trimmed at both edges, at most [FloraFilesLimits.MAX_NAME_LENGTH] UTF-16 code units,
 * and `file` as the fallback.
 */
internal fun sanitizeFloraFileName(raw: String?): String {
  val source = raw.orEmpty()
  val segment = source.split('/', '\\').lastOrNull { it.isNotEmpty() }.orEmpty()

  val withoutControls = StringBuilder(segment.length)
  for (ch in segment) {
    if (!ch.isISOControl()) {
      withoutControls.append(ch)
    }
  }

  val collapsed = collapseNameWhitespace(withoutControls.toString())
  var bounded = trimNameEdges(collapsed)
  if (bounded.length > FloraFilesLimits.MAX_NAME_LENGTH) {
    var end = FloraFilesLimits.MAX_NAME_LENGTH
    if (Character.isHighSurrogate(bounded[end - 1])) {
      end -= 1
    }
    bounded = trimNameEdges(bounded.substring(0, end))
  }

  return bounded.ifEmpty { FloraFilesLimits.DEFAULT_FILE_NAME }
}

private fun collapseNameWhitespace(value: String): String {
  val output = StringBuilder(value.length)
  var pendingSpace = false
  for (ch in value) {
    if (isNameWhitespace(ch)) {
      pendingSpace = output.isNotEmpty()
      continue
    }
    if (pendingSpace) {
      output.append(' ')
    }
    pendingSpace = false
    output.append(ch)
  }
  return output.toString()
}

private fun trimNameEdges(value: String): String =
  value.trim { it == '.' || isNameWhitespace(it) }

private fun isNameWhitespace(ch: Char): Boolean =
  ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' || ch == '\u000B' || ch == '\u000C'
