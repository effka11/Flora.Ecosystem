package social.flora.platform.files

import android.content.ContentResolver
import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

/**
 * Android adapter over ContentResolver and the `flora_files` cache directory.
 * It mirrors the legacy [FloraFilesStore] boundary: only files inside the
 * module cache are addressable, and byte limits are enforced while copying.
 */
class PlatformFilesStore(context: Context) {
    private val appContext: Context = context.applicationContext ?: context
    private val contentResolver: ContentResolver
        get() = appContext.contentResolver

    @Synchronized
    fun importPicked(uris: List<Uri>): List<FilesAsset> {
        if (uris.isEmpty()) return emptyList()
        val directory = ensureCacheDirectory()
        val imported = mutableListOf<File>()
        val assets = mutableListOf<FilesAsset>()
        var totalBytes = 0L
        try {
            for (source in uris) {
                val displayName = queryDisplayName(source) ?: source.lastPathSegment
                val declaredSize = querySize(source)
                FilesLogic.validateDeclaredSize(declaredSize, totalBytes)
                val targetName = FilesLogic.sanitizeFileName(displayName)
                val target = uniqueTarget(directory, targetName)
                val copiedBytes = try {
                    copyBounded(source, target)
                } catch (cause: Exception) {
                    target.delete()
                    throw cause
                }
                totalBytes = try {
                    FilesLogic.validateCopiedSize(copiedBytes, totalBytes)
                } catch (cause: Exception) {
                    target.delete()
                    throw cause
                }
                imported.add(target)
                assets.add(
                    FilesAsset(
                        uri = Uri.fromFile(target).toString(),
                        name = target.name,
                        mimeType = contentResolver.getType(source)
                            ?: mimeTypeFromName(target.name),
                        sizeBytes = target.length(),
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
    fun getInfo(uri: String): FilesInfo {
        val file = resolveCacheFile(uri)
        val exists = file.isFile
        return FilesInfo(
            exists = exists,
            sizeBytes = if (exists) file.length() else 0L,
            mimeType = if (exists) mimeTypeFromName(file.name) else null,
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
        val directory = File(appContext.cacheDir, FilesLogic.CACHE_DIRECTORY_NAME)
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
            File(appContext.cacheDir, FilesLogic.CACHE_DIRECTORY_NAME).canonicalFile
        } catch (cause: IOException) {
            throw outsideCache("The flora_files cache directory could not be resolved.", cause)
        }
        val candidate = try {
            File(path).canonicalFile
        } catch (cause: IOException) {
            throw outsideCache("The file URI could not be resolved.", cause)
        }
        if (!FilesLogic.isWithinCache(root.path, candidate.path)) {
            throw outsideCache("The file URI points outside the flora_files cache.")
        }
        return candidate
    }

    private fun uniqueTarget(directory: File, sanitizedName: String): File {
        val chosen = FilesLogic.uniqueFileName(sanitizedName) { candidate ->
            File(directory, candidate).exists()
        }
        return File(directory, chosen)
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
                        if (read < 0) break
                        total += read
                        if (total > FilesLogic.MAX_FILE_BYTES) throw fileTooLarge()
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
                    if (!cursor.moveToFirst()) return@use null
                    val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (index >= 0 && !cursor.isNull(index)) cursor.getString(index) else null
                }
        } catch (_: Exception) {
            null
        }
    }

    private fun querySize(uri: Uri): Long? {
        return try {
            contentResolver.query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)
                ?.use { cursor ->
                    if (!cursor.moveToFirst()) return@use null
                    val index = cursor.getColumnIndex(OpenableColumns.SIZE)
                    if (index >= 0 && !cursor.isNull(index)) {
                        cursor.getLong(index).takeIf { it >= 0L }
                    } else {
                        null
                    }
                }
        } catch (_: Exception) {
            null
        }
    }

    private fun mimeTypeFromName(name: String): String =
        FilesLogic.mimeTypeFromName(name) { extension ->
            MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension)
        }

    private fun fileTooLarge(): FloraFilesException = FloraFilesException(
        "file_too_large",
        "The selected document exceeds the ${FilesLogic.MAX_FILE_BYTES} byte per-file limit.",
    )

    private fun outsideCache(message: String, cause: Throwable? = null): FloraFilesException =
        FloraFilesException("outside_cache", message, cause)

    private fun writeFailed(message: String): FloraFilesException =
        FloraFilesException("write_failed", message)

    private companion object {
        const val BUFFER_SIZE = 64 * 1024
    }
}
