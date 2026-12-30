package social.flora.platform.files

import java.io.File
import java.util.Locale

class FloraFilesException(
    val code: String,
    message: String,
    cause: Throwable? = null,
) : Exception(message, cause)

data class FilesPickRequest(
    val multiple: Boolean,
    val mimeTypes: List<String>,
)

data class FilesAsset(
    val uri: String,
    val name: String,
    val mimeType: String,
    val sizeBytes: Long,
)

data class FilesInfo(
    val exists: Boolean,
    val sizeBytes: Long,
    val mimeType: String?,
)

/** Pure port of the `flora_files` limits, sanitizer, option normalization and size gates. */
object FilesLogic {
    const val CACHE_DIRECTORY_NAME = "flora_files"
    const val MAX_FILE_BYTES = 64L * 1024L * 1024L
    const val MAX_SELECTION_BYTES = 256L * 1024L * 1024L
    const val MAX_NAME_LENGTH = 128
    const val DEFAULT_FILE_NAME = "file"
    const val DEFAULT_MIME_TYPE = "application/octet-stream"
    const val DEFAULT_MIME_FILTER = "*/*"

    fun sanitizeFileName(raw: String?): String {
        val source = raw.orEmpty()
        val segment = source.split('/', '\\').lastOrNull { it.isNotEmpty() }.orEmpty()

        val withoutControls = StringBuilder(segment.length)
        for (ch in segment) {
            if (!ch.isISOControl()) withoutControls.append(ch)
        }

        val collapsed = collapseNameWhitespace(withoutControls.toString())
        var bounded = trimNameEdges(collapsed)
        if (bounded.length > MAX_NAME_LENGTH) {
            var end = MAX_NAME_LENGTH
            if (Character.isHighSurrogate(bounded[end - 1])) end -= 1
            bounded = trimNameEdges(bounded.substring(0, end))
        }
        return bounded.ifEmpty { DEFAULT_FILE_NAME }
    }

    fun normalizePickOptions(
        multiple: Boolean? = null,
        mimeTypes: List<String>? = null,
    ): FilesPickRequest {
        val cleaned = ArrayList<String>()
        mimeTypes.orEmpty().forEach { entry ->
            val normalized = entry.trim().lowercase(Locale.ROOT)
            if (normalized.isNotEmpty() && !cleaned.contains(normalized)) cleaned.add(normalized)
        }
        return FilesPickRequest(
            multiple = multiple == true,
            mimeTypes = if (cleaned.isEmpty()) listOf(DEFAULT_MIME_FILTER) else cleaned,
        )
    }

    fun validateDeclaredSize(declaredSize: Long?, selectionBytesBefore: Long): Long {
        if (declaredSize == null || declaredSize < 0L) return selectionBytesBefore
        if (declaredSize > MAX_FILE_BYTES) throw fileTooLarge()
        if (declaredSize > MAX_SELECTION_BYTES - selectionBytesBefore) throw selectionTooLarge()
        return selectionBytesBefore
    }

    fun validateCopiedSize(copiedBytes: Long, selectionBytesBefore: Long): Long {
        if (copiedBytes > MAX_FILE_BYTES) throw fileTooLarge()
        val total = selectionBytesBefore + copiedBytes
        if (total > MAX_SELECTION_BYTES) throw selectionTooLarge()
        return total
    }

    fun uniqueFileName(name: String, exists: (String) -> Boolean): String {
        if (!exists(name)) return name
        val dot = name.lastIndexOf('.')
        val base = if (dot > 0) name.substring(0, dot) else name
        val extension = if (dot > 0) name.substring(dot) else ""
        var index = 1
        while (true) {
            val candidate = "$base-$index$extension"
            if (!exists(candidate)) return candidate
            index += 1
        }
    }

    fun mimeTypeFromName(
        name: String,
        lookup: (String) -> String? = { null },
    ): String {
        val extension = name.substringAfterLast('.', "").lowercase(Locale.ROOT)
        if (extension.isEmpty()) return DEFAULT_MIME_TYPE
        val resolved = lookup(extension)?.trim().orEmpty().lowercase(Locale.ROOT)
        return resolved.ifEmpty { DEFAULT_MIME_TYPE }
    }

    /** Canonical-path containment check: the cache directory itself is not a file. */
    fun isWithinCache(rootCanonicalPath: String, candidateCanonicalPath: String): Boolean {
        if (candidateCanonicalPath == rootCanonicalPath) return false
        val prefix = rootCanonicalPath.trimEnd(File.separatorChar) + File.separator
        return candidateCanonicalPath.startsWith(prefix)
    }

    private fun fileTooLarge(): FloraFilesException = FloraFilesException(
        "file_too_large",
        "The selected document exceeds the $MAX_FILE_BYTES byte per-file limit.",
    )

    private fun selectionTooLarge(): FloraFilesException = FloraFilesException(
        "selection_too_large",
        "The selection exceeds the $MAX_SELECTION_BYTES byte total limit.",
    )
}

private fun collapseNameWhitespace(value: String): String {
    val output = StringBuilder(value.length)
    var pendingSpace = false
    for (ch in value) {
        if (isNameWhitespace(ch)) {
            pendingSpace = output.isNotEmpty()
            continue
        }
        if (pendingSpace) output.append(' ')
        pendingSpace = false
        output.append(ch)
    }
    return output.toString()
}

private fun trimNameEdges(value: String): String =
    value.trim { it == '.' || isNameWhitespace(it) }

private fun isNameWhitespace(ch: Char): Boolean =
    ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' || ch == '\u000B' || ch == '\u000C'
