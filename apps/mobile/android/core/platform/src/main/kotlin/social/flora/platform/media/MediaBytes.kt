package social.flora.platform.media

import java.io.File
import java.io.FileInputStream

/** ASCII view of `[offset, offset + length)` clamped to the array; empty on invalid bounds. */
internal fun transcodeAscii(bytes: ByteArray, offset: Int, length: Int): String {
    if (offset < 0 || length <= 0 || offset >= bytes.size) return ""
    val end = minOf(bytes.size, offset + length)
    val builder = StringBuilder(end - offset)
    for (index in offset until end) {
        builder.append((bytes[index].toInt() and 0xff).toChar())
    }
    return builder.toString()
}

/** First [maxBytes] of a media file, or an empty array when missing/unreadable. */
internal fun readMediaHead(file: File, maxBytes: Int): ByteArray {
    if (!file.isFile || maxBytes <= 0) return ByteArray(0)
    return try {
        FileInputStream(file).use { input ->
            val buffer = ByteArray(maxBytes)
            val read = input.read(buffer)
            if (read <= 0) ByteArray(0) else buffer.copyOf(read)
        }
    } catch (_: Exception) {
        ByteArray(0)
    }
}
