package social.flora.platform.camera

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class CameraLogicTest {
    @Test
    fun `valid options normalize camera multiple and keep gallery multiple`() {
        val gallery = CameraLogic.validateOptions("gallery", allowsMultiple = true, mediaType = "all")
        assertEquals(CameraPickOptions("gallery", true, "all"), gallery)
        val camera = CameraLogic.validateOptions("camera", allowsMultiple = true, mediaType = "images")
        assertEquals(CameraPickOptions("camera", false, "images"), camera)
    }

    @Test
    fun `invalid camera options throw stable code`() {
        assertCameraError("invalid_options") {
            CameraLogic.validateOptions("screen", false, "images")
        }
        assertCameraError("invalid_options") {
            CameraLogic.validateOptions("gallery", false, "audio")
        }
        assertCameraError("invalid_options") {
            CameraLogic.validateOptions("camera", false, "videos")
        }
    }

    @Test
    fun `file name sanitizer strips paths controls and appends extension`() {
        assertEquals("photo.jpg", CameraLogic.sanitizeFileName("dir/sub\\photo.jpg", "image/jpeg"))
        assertEquals("ab.png", CameraLogic.sanitizeFileName("a\u0000b\u001f.png", "image/png"))
        assertEquals("clip.mp4", CameraLogic.sanitizeFileName("clip", "video/mp4"))
        assertEquals("clip.mp4", CameraLogic.sanitizeFileName("C:\\tmp\\clip", "video/mp4"))
    }

    @Test
    fun `file name sanitizer falls back for empty traversal and long dot names`() {
        assertEquals("asset.jpg", CameraLogic.sanitizeFileName("", "image/jpeg"))
        assertEquals("asset.jpg", CameraLogic.sanitizeFileName(".", "image/jpeg"))
        assertEquals("asset.jpg", CameraLogic.sanitizeFileName("..", "image/jpeg"))
        assertEquals("asset.mov", CameraLogic.sanitizeFileName("a/../", "video/quicktime"))
        val longName = CameraLogic.sanitizeFileName("a".repeat(200) + ".png", "image/png")
        assertEquals(CameraLogic.MAX_FILE_NAME_LENGTH + 4, longName.length)
        assertTrue(longName.startsWith("a".repeat(10)))
    }

    @Test
    fun `mime resolution prefers allowed declared type then file name`() {
        assertEquals("image/png", CameraLogic.resolveMimeType(" IMAGE/PNG ; charset=x ", "photo.jpg"))
        assertEquals("image/webp", CameraLogic.resolveMimeType(null, "Photo.WEBP"))
        assertEquals("video/quicktime", CameraLogic.resolveMimeType("application/pdf", "clip.MOV"))
        assertCameraError("asset_unsupported_type") {
            CameraLogic.resolveMimeType("application/pdf", "note.txt")
        }
        assertCameraError("asset_unsupported_type") {
            CameraLogic.resolveMimeType(null, null)
        }
        assertNull(CameraLogic.mimeTypeFromFileName("no extension"))
    }

    @Test
    fun `extension mapping covers allowed formats and falls back bin`() {
        assertEquals("jpg", CameraLogic.fileExtensionForMimeType("image/jpeg"))
        assertEquals("png", CameraLogic.fileExtensionForMimeType("image/png"))
        assertEquals("webp", CameraLogic.fileExtensionForMimeType("image/webp"))
        assertEquals("heic", CameraLogic.fileExtensionForMimeType("image/heic"))
        assertEquals("mp4", CameraLogic.fileExtensionForMimeType("video/mp4"))
        assertEquals("mov", CameraLogic.fileExtensionForMimeType("video/quicktime"))
        assertEquals("bin", CameraLogic.fileExtensionForMimeType("application/pdf"))
        assertEquals("image/jpeg", CameraLogic.mimeTypeFromFileName("a.JPEG"))
        assertEquals("video/mp4", CameraLogic.mimeTypeFromFileName("a.mp4"))
        assertNull(CameraLogic.normalizeMimeType("  "))
        assertNull(CameraLogic.normalizeMimeType(null))
    }

    @Test
    fun `video rotation swaps dimensions and negatives clamp to zero`() {
        assertEquals(1080 to 1920, CameraLogic.normalizeDimensions(1920, 1080, 90))
        assertEquals(1080 to 1920, CameraLogic.normalizeDimensions(1920, 1080, 270))
        assertEquals(1920 to 1080, CameraLogic.normalizeDimensions(1920, 1080, 180))
        assertEquals(1920 to 1080, CameraLogic.normalizeDimensions(1920, 1080, 0))
        assertEquals(0 to 0, CameraLogic.normalizeDimensions(-5, -7, 0))
    }

    @Test
    fun `asset size limit accepts cap and rejects over cap`() {
        CameraLogic.assertWithinLimit(0L)
        CameraLogic.assertWithinLimit(CameraLogic.MAX_ASSET_BYTES)
        assertCameraError("asset_too_large") {
            CameraLogic.assertWithinLimit(CameraLogic.MAX_ASSET_BYTES + 1L)
        }
        assertFalse(CameraLogic.copyWouldExceed(CameraLogic.MAX_ASSET_BYTES))
        assertTrue(CameraLogic.copyWouldExceed(CameraLogic.MAX_ASSET_BYTES + 1L))
    }

    private fun assertCameraError(code: String, block: () -> Unit) {
        val error = assertThrows(FloraCameraException::class.java) { block() }
        assertEquals(code, error.code)
    }
}
