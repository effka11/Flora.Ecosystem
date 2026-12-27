package social.flora.platform.media

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MediaLogicTest {
    @Test
    fun `normalizes file uris localhost and percent escapes`() {
        assertEquals("/data/user/0/app/a b.jpg", MediaLogic.normalizeFilePath("file:///data/user/0/app/a%20b.jpg"))
        assertEquals("/tmp/x.m4a", MediaLogic.normalizeFilePath("file://localhost/tmp/x.m4a"))
        assertEquals("/tmp/x.m4a", MediaLogic.normalizeFilePath("file:/tmp/x.m4a"))
        assertEquals("/tmp/x.m4a", MediaLogic.normalizeFilePath("/tmp/x.m4a"))
        assertEquals("/x.jpg", MediaLogic.normalizeFilePath("file://share/x.jpg"))
        assertNull(MediaLogic.normalizeFilePath(""))
        assertNull(MediaLogic.normalizeFilePath("file://"))
        assertNull(MediaLogic.normalizeFilePath("file://localhost"))
        assertNull(MediaLogic.normalizeFilePath("/tmp/a\u0000b.jpg"))
        assertNull(MediaLogic.normalizeFilePath("file:///tmp/a\nb.jpg"))
    }

    @Test
    fun `builds canonical file uri`() {
        assertEquals("file:///tmp/a b.jpg", MediaLogic.toFileUri("/tmp/a b.jpg"))
        assertEquals("file:///tmp/x.png", MediaLogic.toFileUri("file:///tmp/x.png"))
        assertNull(MediaLogic.toFileUri(""))
    }

    @Test
    fun `confined media paths reject roots siblings and traversal`() {
        val root = Files.createTempDirectory("flora-media-root").toFile()
        val cacheRoot = File(root, "cache").also { it.mkdirs() }
        val inside = File(cacheRoot, "sub/voice.m4a").also {
            it.parentFile?.mkdirs()
            it.writeBytes(byteArrayOf(1))
        }
        val sibling = File(root, "cache2/voice.m4a").also {
            it.parentFile?.mkdirs()
            it.writeBytes(byteArrayOf(1))
        }
        val outside = File(root, "secret.txt").apply { writeText("x") }
        val roots = listOf(cacheRoot)

        assertEquals(
            inside.canonicalPath,
            MediaLogic.resolveConfinedPath(inside.absolutePath, roots)?.path,
        )
        assertNull(MediaLogic.resolveConfinedPath(cacheRoot.absolutePath, roots))
        assertNull(MediaLogic.resolveConfinedPath(sibling.absolutePath, roots))
        assertNull(MediaLogic.resolveConfinedPath(outside.absolutePath, roots))
        assertNull(
            MediaLogic.resolveConfinedPath(File(cacheRoot, "../secret.txt").absolutePath, roots),
        )
        assertNull(MediaLogic.resolveConfinedPath(inside.absolutePath, emptyList()))
        assertNull(MediaLogic.resolveConfinedPath("", roots))
        assertTrue(MediaLogic.isWithinRoots(listOf(cacheRoot.canonicalPath), inside.canonicalPath))
        assertFalse(MediaLogic.isWithinRoots(listOf(cacheRoot.canonicalPath), cacheRoot.canonicalPath))
        assertFalse(MediaLogic.isWithinRoots(listOf(cacheRoot.canonicalPath), sibling.canonicalPath))
    }

    @Test
    fun `delete confined file only removes files inside the roots`() {
        val root = Files.createTempDirectory("flora-media-delete").toFile()
        val cacheRoot = File(root, "cache").also { it.mkdirs() }
        val inside = File(cacheRoot, "voice.m4a").apply { writeText("x") }
        val outside = File(root, "secret.txt").apply { writeText("x") }

        assertFalse(MediaLogic.deleteConfinedFile(outside.absolutePath, listOf(cacheRoot)))
        assertTrue(outside.exists())
        assertFalse(MediaLogic.deleteConfinedFile(cacheRoot.absolutePath, listOf(cacheRoot)))
        assertTrue(cacheRoot.isDirectory)
        assertTrue(MediaLogic.deleteConfinedFile(inside.absolutePath, listOf(cacheRoot)))
        assertFalse(inside.exists())
    }

    @Test
    fun `media mime normalization matches rn rules`() {
        assertEquals("image/jpeg", MediaLogic.normalizeImageMime("IMAGE/JPEG; charset=binary", null))
        assertEquals("image/webp", MediaLogic.normalizeImageMime(null, "Photo.WEBP"))
        assertEquals("image/png", MediaLogic.normalizeImageMime("", "a.png"))
        assertNull(MediaLogic.normalizeImageMime("image/heic", "a.heic"))
        assertNull(MediaLogic.normalizeImageMime("video/mp4", "clip.mp4"))
        assertNull(MediaLogic.normalizeImageMime(null, null))
        assertEquals("image/jpeg", MediaLogic.normalizeAvatarMime("application/octet-stream", "x.bin"))
        assertEquals("image/png", MediaLogic.normalizeAvatarMime(null, "avatar.PNG"))
        assertEquals("image/webp", MediaLogic.normalizeAvatarMime("image/webp", "x.jpg"))
        assertTrue(MediaLogic.isAllowedImageMime("IMAGE/PNG; x=1"))
        assertFalse(MediaLogic.isAllowedImageMime("image/heic"))
    }

    @Test
    fun `video mime normalization matches compose rules`() {
        assertEquals("video/mp4", MediaLogic.normalizeVideoMime("video/mp4", null))
        assertEquals("video/quicktime", MediaLogic.normalizeVideoMime("VIDEO/QUICKTIME; charset=binary", null))
        assertEquals("video/mp4", MediaLogic.normalizeVideoMime("", "clip.mp4"))
        assertEquals("video/mp4", MediaLogic.normalizeVideoMime(null, "clip.m4v"))
        assertEquals("video/quicktime", MediaLogic.normalizeVideoMime(null, "clip.MOV"))
        assertEquals("video/webm", MediaLogic.normalizeVideoMime(null, "clip.webm"))
        assertEquals("video/x-matroska", MediaLogic.normalizeVideoMime(null, "clip.mkv"))
        assertNull(MediaLogic.normalizeVideoMime("image/jpeg", "photo.jpg"))
        assertNull(MediaLogic.normalizeVideoMime(null, null))
    }

    @Test
    fun `names for image avatar and video types`() {
        assertEquals("photo.jpg", MediaLogic.fileNameForImageType("image/jpeg"))
        assertEquals("photo.png", MediaLogic.fileNameForImageType("image/png"))
        assertEquals("photo.webp", MediaLogic.fileNameForImageType("image/webp"))
        assertEquals("avatar.jpg", MediaLogic.avatarFileNameForType("image/jpeg"))
        assertEquals("avatar.png", MediaLogic.avatarFileNameForType("image/png"))
        assertEquals("avatar.webp", MediaLogic.avatarFileNameForType("image/webp"))
        assertEquals("video.mp4", MediaLogic.fileNameForVideoType("video/mp4"))
        assertEquals("video.mov", MediaLogic.fileNameForVideoType("video/quicktime"))
        assertEquals("video.webm", MediaLogic.fileNameForVideoType("video/webm"))
        assertEquals("video.mkv", MediaLogic.fileNameForVideoType("video/x-matroska"))
    }

    @Test
    fun `message image asset filter keeps empty mime and rejects non-images`() {
        assertTrue(MediaLogic.isSupportedMessageImageAsset("image/jpeg"))
        assertTrue(MediaLogic.isSupportedMessageImageAsset("IMAGE/HEIC; charset=x"))
        assertTrue(MediaLogic.isSupportedMessageImageAsset(""))
        assertTrue(MediaLogic.isSupportedMessageImageAsset("   "))
        assertTrue(MediaLogic.isSupportedMessageImageAsset(null))
        assertFalse(MediaLogic.isSupportedMessageImageAsset("video/mp4"))
        assertFalse(MediaLogic.isSupportedMessageImageAsset("application/pdf"))
    }

    @Test
    fun `message image processing decision mirrors rn conditions`() {
        assertFalse(
            MediaLogic.messageImageNeedsProcessing(
                initialType = "image/jpeg",
                sizeBytes = 1_000_000L,
                width = 1080,
                height = 1920,
            ),
        )
        assertTrue(MediaLogic.messageImageNeedsProcessing(null, 1_000L, 100, 100))
        assertTrue(MediaLogic.messageImageNeedsProcessing("image/jpeg", null, 100, 100))
        assertTrue(MediaLogic.messageImageNeedsProcessing("image/jpeg", 1_000L, 0, 0))
        assertTrue(MediaLogic.messageImageNeedsProcessing("image/jpeg", 1_000L, 2049, 100))
        assertTrue(
            MediaLogic.messageImageNeedsProcessing(
                "image/jpeg",
                MediaLogic.MESSAGE_IMAGE_THRESHOLD_BYTES + 1L,
                100,
                100,
            ),
        )
        assertFalse(
            MediaLogic.messageImageNeedsProcessing(
                "image/jpeg",
                MediaLogic.MESSAGE_IMAGE_THRESHOLD_BYTES,
                2048,
                2048,
            ),
        )
    }

    @Test
    fun `avatar and post image processing decisions`() {
        assertFalse(MediaLogic.avatarNeedsProcessing("image/jpeg", 1_000L))
        assertTrue(MediaLogic.avatarNeedsProcessing("image/heic", 1_000L))
        assertTrue(MediaLogic.avatarNeedsProcessing(null, 1_000L))
        assertTrue(MediaLogic.avatarNeedsProcessing("image/jpeg", null))
        assertTrue(MediaLogic.avatarNeedsProcessing("image/jpeg", MediaLogic.MAX_AVATAR_BYTES + 1L))
        assertFalse(MediaLogic.postImageNeedsProcessing(1_000L))
        assertTrue(MediaLogic.postImageNeedsProcessing(null))
        assertTrue(MediaLogic.postImageNeedsProcessing(MediaLogic.POST_IMAGE_THRESHOLD_BYTES + 1L))
        assertFalse(MediaLogic.postImageNeedsProcessing(MediaLogic.POST_IMAGE_THRESHOLD_BYTES))
    }

    @Test
    fun `merge message images counts and attach error priority`() {
        val merged = MediaLogic.mergeMessageImages(currentCount = 8, pickedCount = 5, validCount = 4)
        assertEquals(2, merged.added)
        assertEquals(1, merged.skippedInvalid)
        assertEquals(2, merged.skippedLimit)
        assertNull(MediaLogic.messageImageAttachError(merged))
        assertEquals(
            "Можно прикрепить не более 10 фото.",
            MediaLogic.messageImageAttachError(MergeMessageImagesResult(0, 0, 2)),
        )
        assertEquals(
            "Можно прикрепить не более 10 фото.",
            MediaLogic.messageImageAttachError(MergeMessageImagesResult(0, 1, 1)),
        )
        assertEquals(
            "Можно прикреплять только изображения до 5 МБ.",
            MediaLogic.messageImageAttachError(MergeMessageImagesResult(0, 2, 0)),
        )
        assertNull(MediaLogic.messageImageAttachError(MergeMessageImagesResult(0, 0, 0)))
        val full = MediaLogic.mergeMessageImages(currentCount = 10, pickedCount = 3, validCount = 3)
        assertEquals(0, full.added)
        assertEquals(3, full.skippedLimit)
    }

    @Test
    fun `fit within keeps aspect and never upscales`() {
        assertEquals(2048 to 1024, MediaLogic.fitWithin(4000, 2000, 2048))
        assertEquals(512 to 2048, MediaLogic.fitWithin(1000, 4000, 2048))
        assertEquals(1000 to 500, MediaLogic.fitWithin(1000, 500, 2048))
        assertEquals(1 to 512, MediaLogic.fitWithin(1, 10000, 512))
        assertEquals(0 to 0, MediaLogic.fitWithin(0, 100, 512))
        assertEquals(100 to 50, MediaLogic.fitWithin(100, 50, 0))
    }

    @Test
    fun `compute sample size uses powers of two`() {
        assertEquals(1, MediaLogic.computeSampleSize(512, 512, 512))
        assertEquals(2, MediaLogic.computeSampleSize(1024, 512, 512))
        assertEquals(8, MediaLogic.computeSampleSize(4000, 3000, 512))
        assertEquals(1, MediaLogic.computeSampleSize(0, 0, 512))
        assertEquals(1, MediaLogic.computeSampleSize(100, 100, 0))
        assertEquals(16, MediaLogic.computeSampleSize(8192, 8192, 512))
    }

    @Test
    fun `frc buckets quality and max dimension follow cache rules`() {
        assertEquals(128, MediaLogic.bucketForWidth(45.0, 3.0))
        assertEquals(512, MediaLogic.bucketForWidth(180.0, 3.0))
        assertEquals(1024, MediaLogic.bucketForWidth(360.0, 3.0))
        assertEquals(2048, MediaLogic.bucketForWidth(1000.0, 3.0))
        assertEquals(2048, MediaLogic.bucketForWidth(0.0))
        assertEquals(2048, MediaLogic.bucketForWidth(Double.NaN))
        assertEquals(128, MediaLogic.bucketForWidth(100.0, 1.0))
        assertEquals(128, MediaLogic.bucketForWidth(130.0, 1.0))
        assertEquals(256, MediaLogic.bucketForWidth(139.0, 1.0))
        assertEquals(95, MediaLogic.qualityForBucket(2048))
        assertEquals(85, MediaLogic.qualityForBucket(1024))
        assertEquals(1024, MediaLogic.maxDimensionForBucket(512, 1000, 2000))
        assertEquals(512, MediaLogic.maxDimensionForBucket(512, 2000, 1000))
        assertEquals(400, MediaLogic.maxDimensionForBucket(512, 400, 400))
        assertEquals(0, MediaLogic.maxDimensionForBucket(512, 0, 0))
        assertEquals(100, MediaLogic.maxDimensionForBucket(512, 100, 100))
    }

    @Test
    fun `header sniff classifies frc jpeg png webp and rejects bad frc`() {
        val frc = frcHeader(version = 14, width = 1024, height = 768)
        val info = MediaLogic.sniffImageHeader(frc)
        assertEquals(ImageContainer.FRC_I, info.container)
        assertEquals(14, info.version)
        assertEquals(1024, info.width)
        assertEquals(768, info.height)

        assertEquals(
            ImageContainer.JPEG,
            MediaLogic.sniffImageHeader(byteArrayOf(0xff.toByte(), 0xd8.toByte(), 0xff.toByte())).container,
        )
        assertEquals(
            ImageContainer.PNG,
            MediaLogic.sniffImageHeader(
                byteArrayOf(
                    0x89.toByte(), 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a,
                ),
            ).container,
        )
        val webp = "RIFFxxxxWEBP".toByteArray(Charsets.US_ASCII)
        assertEquals(ImageContainer.WEBP, MediaLogic.sniffImageHeader(webp).container)
        assertEquals(ImageContainer.UNKNOWN, MediaLogic.sniffImageHeader(ByteArray(0)).container)
        assertEquals(ImageContainer.UNKNOWN, MediaLogic.sniffImageHeader(ByteArray(20)).container)
        assertEquals(
            ImageContainer.UNKNOWN,
            MediaLogic.sniffImageHeader(frcHeader(version = 15, width = 100, height = 100)).container,
        )
        assertEquals(
            ImageContainer.UNKNOWN,
            MediaLogic.sniffImageHeader(frcHeader(version = 1, width = 0, height = 100)).container,
        )
        assertEquals(
            ImageContainer.UNKNOWN,
            MediaLogic.sniffImageHeader(frcHeader(version = 1, width = 32_768, height = 32_768)).container,
        )
        assertEquals(
            ImageContainer.UNKNOWN,
            MediaLogic.sniffImageHeader(frc.copyOf(10)).container,
        )
    }

    @Test
    fun `frc decode codes statuses and argument validation`() {
        assertEquals(DecodedImageFormat.JPEG, DecodedImageFormat.fromFrcDecodeCode(0))
        assertEquals(DecodedImageFormat.PNG, DecodedImageFormat.fromFrcDecodeCode(1))
        assertNull(DecodedImageFormat.fromFrcDecodeCode(-1))
        assertNull(DecodedImageFormat.fromFrcDecodeCode(2))
        assertEquals("ok", MediaLogic.frcStatusMessage(0))
        assertEquals("invalid argument", MediaLogic.frcStatusMessage(-1))
        assertEquals("io error", MediaLogic.frcStatusMessage(-2))
        assertEquals("codec error", MediaLogic.frcStatusMessage(-3))
        assertEquals("unknown error 7", MediaLogic.frcStatusMessage(7))
        assertTrue(MediaLogic.isValidFrcQuality(1))
        assertTrue(MediaLogic.isValidFrcQuality(100))
        assertFalse(MediaLogic.isValidFrcQuality(0))
        assertFalse(MediaLogic.isValidFrcQuality(101))
        assertTrue(MediaLogic.isValidFrcMaxDimension(1))
        assertFalse(MediaLogic.isValidFrcMaxDimension(0))
        assertEquals(DecodedImageFormat.PNG, DecodedImageFormat.fromMimeType("IMAGE/PNG"))
        assertNull(DecodedImageFormat.fromMimeType("image/webp"))
    }

    @Test
    fun `cache and sandbox names are deterministic hashes`() {
        assertEquals(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            MediaLogic.sha256Hex("abc"),
        )
        assertEquals(
            MediaLogic.mediaCacheFileName("/api/media/a", "jpg"),
            MediaLogic.mediaCacheFileName("/api/media/a", "JPG"),
        )
        assertTrue(MediaLogic.mediaCacheFileName("/api/media/a", "jpg").endsWith(".jpg"))
        assertTrue(MediaLogic.mediaCacheFileName("/api/media/a", "../").endsWith(".bin"))
        val sandbox = MediaLogic.sandboxFileName("media", 42L, "/api/media/a")
        assertTrue(sandbox.startsWith("media_42_"))
        assertTrue(sandbox.endsWith(".bin"))
        assertEquals(sandbox, MediaLogic.sandboxFileName("media", 42L, "/api/media/a"))
        assertTrue(MediaLogic.sandboxFileName("bad prefix!", 1L, "/x").startsWith("badprefix_"))
        assertTrue(MediaLogic.sandboxFileName("", 1L, "/x").startsWith("media_"))
    }

    @Test
    fun `caps and policy constants match rn and api`() {
        assertEquals(10, MediaLogic.MAX_MESSAGE_IMAGES)
        assertEquals(5L * 1024L * 1024L, MediaLogic.MAX_MESSAGE_IMAGE_BYTES)
        assertEquals(10, MediaLogic.MAX_POST_IMAGES)
        assertEquals(5L * 1024L * 1024L, MediaLogic.MAX_POST_IMAGE_BYTES)
        assertEquals(200L * 1024L * 1024L, MediaLogic.MAX_POST_VIDEO_BYTES)
        assertEquals(2L * 1024L * 1024L, MediaLogic.MAX_AVATAR_BYTES)
        assertEquals(512, MediaLogic.AVATAR_MAX_DIMENSION)
        assertEquals(85, MediaLogic.AVATAR_QUALITY)
        assertEquals(2048, MediaLogic.MESSAGE_IMAGE_MAX_LONG_SIDE)
        assertEquals(88, MediaLogic.MESSAGE_IMAGE_QUALITY)
        assertEquals(15_000L, MediaLogic.MESSAGE_IMAGE_PREPARE_TIMEOUT_MS)
        assertEquals(4_718_592L, MediaLogic.MESSAGE_IMAGE_THRESHOLD_BYTES)
        assertEquals(BUCKETS_SUM, MediaLogic.FRC_BUCKET_WIDTHS.sum())
        assertEquals(2048, MediaLogic.FRC_BUCKET_WIDTHS.last())
        assertEquals(20, MediaLogic.FRC_HEADER_LEN)
    }

    private fun frcHeader(version: Int, width: Int, height: Int): ByteArray {
        val header = ByteArray(MediaLogic.FRC_HEADER_LEN)
        header[0] = 0x8f.toByte()
        header[1] = 0x46
        header[2] = 0x52
        header[3] = 0x49
        header[4] = version.toByte()
        writeLittleEndian(header, 6, width)
        writeLittleEndian(header, 10, height)
        return header
    }

    private fun writeLittleEndian(target: ByteArray, offset: Int, value: Int) {
        target[offset] = (value and 0xff).toByte()
        target[offset + 1] = ((value ushr 8) and 0xff).toByte()
        target[offset + 2] = ((value ushr 16) and 0xff).toByte()
        target[offset + 3] = ((value ushr 24) and 0xff).toByte()
    }

    private companion object {
        const val BUCKETS_SUM = 128 + 256 + 384 + 512 + 768 + 1024 + 2048
    }
}
