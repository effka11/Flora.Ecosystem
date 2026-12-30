package social.flora.platform.files

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class FilesLogicTest {
    @Test
    fun `file name sanitizer keeps last segment and collapses whitespace`() {
        assertEquals("photo name.png", FilesLogic.sanitizeFileName("dir/sub\\ photo  name.png "))
        assertEquals("abc.txt", FilesLogic.sanitizeFileName("a/b/a\u0000b\u001fc.txt"))
        assertEquals("file", FilesLogic.sanitizeFileName("../.."))
        assertEquals("file", FilesLogic.sanitizeFileName("   ...  "))
        assertEquals("file", FilesLogic.sanitizeFileName(null))
        assertEquals("name.tar.gz", FilesLogic.sanitizeFileName("name.tar.gz"))
    }

    @Test
    fun `file name sanitizer truncates to limit without splitting surrogate pair`() {
        val plain = FilesLogic.sanitizeFileName("a".repeat(200))
        assertEquals(FilesLogic.MAX_NAME_LENGTH, plain.length)
        val withSurrogate = FilesLogic.sanitizeFileName("a".repeat(127) + "\uD83D\uDE00")
        assertEquals(127, withSurrogate.length)
        assertEquals("a".repeat(127), withSurrogate)
    }

    @Test
    fun `pick options normalize defaults lowercase and dedupe`() {
        val defaults = FilesLogic.normalizePickOptions()
        assertEquals(FilesPickRequest(false, listOf("*/*")), defaults)
        val normalized = FilesLogic.normalizePickOptions(
            multiple = true,
            mimeTypes = listOf(" Image/PNG ", "image/png", "", "AUDIO/*"),
        )
        assertEquals(FilesPickRequest(true, listOf("image/png", "audio/*")), normalized)
        assertEquals(
            FilesPickRequest(false, listOf("*/*")),
            FilesLogic.normalizePickOptions(multiple = false, mimeTypes = listOf(" ", "")),
        )
    }

    @Test
    fun `declared size validates per file and selection limits`() {
        assertEquals(0L, FilesLogic.validateDeclaredSize(null, 0L))
        assertEquals(5L, FilesLogic.validateDeclaredSize(-1L, 5L))
        assertEquals(0L, FilesLogic.validateDeclaredSize(FilesLogic.MAX_FILE_BYTES, 0L))
        assertEquals("file_too_large", errorCode {
            FilesLogic.validateDeclaredSize(FilesLogic.MAX_FILE_BYTES + 1L, 0L)
        })
        assertEquals(
            "selection_too_large",
            errorCode {
                FilesLogic.validateDeclaredSize(100L, FilesLogic.MAX_SELECTION_BYTES - 50L)
            },
        )
    }

    @Test
    fun `copied size accumulates and rejects over limit`() {
        assertEquals(15L, FilesLogic.validateCopiedSize(10L, 5L))
        assertEquals(
            "file_too_large",
            errorCode { FilesLogic.validateCopiedSize(FilesLogic.MAX_FILE_BYTES + 1L, 0L) },
        )
        assertEquals(
            "selection_too_large",
            errorCode {
                FilesLogic.validateCopiedSize(100L, FilesLogic.MAX_SELECTION_BYTES - 50L)
            },
        )
    }

    @Test
    fun `unique target appends numeric suffix before extension`() {
        assertEquals("a.txt", FilesLogic.uniqueFileName("a.txt") { false })
        assertEquals(
            "a-2.txt",
            FilesLogic.uniqueFileName("a.txt") { it == "a.txt" || it == "a-1.txt" },
        )
        assertEquals(
            "file-2",
            FilesLogic.uniqueFileName("file") { it == "file" || it == "file-1" },
        )
        assertEquals(
            ".hidden-1",
            FilesLogic.uniqueFileName(".hidden") { it == ".hidden" },
        )
    }

    @Test
    fun `mime lookup falls back to octet stream`() {
        assertEquals(
            "image/png",
            FilesLogic.mimeTypeFromName("A.PNG") { if (it == "png") "IMAGE/PNG" else null },
        )
        assertEquals(
            FilesLogic.DEFAULT_MIME_TYPE,
            FilesLogic.mimeTypeFromName("A.UNKNOWN") { null },
        )
        assertEquals(FilesLogic.DEFAULT_MIME_TYPE, FilesLogic.mimeTypeFromName("README"))
        assertEquals(
            FilesLogic.DEFAULT_MIME_TYPE,
            FilesLogic.mimeTypeFromName("a.mp3") { "  " },
        )
    }

    @Test
    fun `cache containment rejects root self siblings and traversal`() {
        val root = File("cache/flora_files").canonicalPath
        val child = File("cache/flora_files/sub/file.bin").canonicalPath
        val sibling = File("cache/flora_files2/file.bin").canonicalPath
        val escape = File("cache/flora_files/../secret").canonicalPath
        assertTrue(FilesLogic.isWithinCache(root, child))
        assertFalse(FilesLogic.isWithinCache(root, root))
        assertFalse(FilesLogic.isWithinCache(root, sibling))
        assertFalse(FilesLogic.isWithinCache(root, escape))
    }

    private fun errorCode(block: () -> Unit): String {
        val error = assertThrows(FloraFilesException::class.java) { block() }
        return error.code
    }
}
