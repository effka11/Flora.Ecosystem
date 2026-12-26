package social.flora.platform.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VideoTranscodeLogicTest {
    @Test
    fun `video limits and target parameters are stable`() {
        assertEquals(200L * 1024L * 1024L, VideoTranscodeLogic.MAX_BYTES)
        assertEquals(30L * 60L * 1000L, VideoTranscodeLogic.MAX_DURATION_MS)
        assertEquals(20L * 1024L * 1024L, VideoTranscodeLogic.TRANSCODE_THRESHOLD_BYTES)
        assertEquals(1280, VideoTranscodeLogic.TARGET_MAX_LONG_SIDE)
        assertEquals(2500, VideoTranscodeLogic.TARGET_VIDEO_BITRATE_KBPS)
        assertEquals(128, VideoTranscodeLogic.TARGET_AUDIO_BITRATE_KBPS)
        assertEquals("veryfast", VideoTranscodeLogic.PRESET)
        assertEquals(44_100, VideoTranscodeLogic.AUDIO_SAMPLE_RATE_HZ)
        assertEquals(600_000L, VideoTranscodeLogic.TRANSCODE_TIMEOUT_MS)
        assertEquals("video-out-42.mp4", VideoTranscodeLogic.outputFileName(42L))
    }

    @Test
    fun `command contains bounded scale h264 aac and faststart`() {
        val command = VideoTranscodeLogic.buildCommand(
            "file:///tmp/in.mov",
            "/tmp/out.mp4",
        )
        assertTrue(command.startsWith("-y -i \"/tmp/in.mov\" -map_metadata -1 -vf "))
        assertTrue(command.contains("scale=w='min(1280,iw)':h='min(1280,ih)'"))
        assertTrue(command.contains("force_original_aspect_ratio=decrease:force_divisible_by=2"))
        assertTrue(command.contains("-c:v libx264 -preset veryfast -b:v 2500k -maxrate 2500k -bufsize 5000k"))
        assertTrue(command.contains("-pix_fmt yuv420p"))
        assertTrue(command.contains("-c:a aac -b:a 128k -ar 44100"))
        assertTrue(command.contains("-movflags +faststart \"/tmp/out.mp4\""))
    }

    @Test
    fun `command honors options overrides and escapes quotes`() {
        val options = VideoTranscodeOptions(
            maxLongSide = 720,
            videoBitrateKbps = 1000,
            audioBitrateKbps = 64,
            preset = "ultrafast",
            audioSampleRateHz = 48_000,
        )
        val command = VideoTranscodeLogic.buildCommand("/a\"b.mov", "/c.mp4", options)
        assertTrue(command.contains("-i \"/a\\\"b.mov\""))
        assertTrue(command.contains("min(720,iw)"))
        assertTrue(command.contains("-preset ultrafast -b:v 1000k -maxrate 1000k -bufsize 2000k"))
        assertTrue(command.contains("-b:a 64k -ar 48000"))
        assertEquals("scale=w='min(2,iw)':h='min(2,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2", VideoTranscodeLogic.scaleFilter(0))
    }

    @Test
    fun `mp4 output validation checks ftyp and size bounds`() {
        val valid = ByteArray(64).also {
            it[4] = 'f'.code.toByte()
            it[5] = 't'.code.toByte()
            it[6] = 'y'.code.toByte()
            it[7] = 'p'.code.toByte()
        }
        assertTrue(VideoTranscodeLogic.isValidMp4Container(valid))
        assertFalse(VideoTranscodeLogic.isValidMp4Container(valid.copyOf(10)))
        assertFalse(VideoTranscodeLogic.isValidMp4Container(ByteArray(64)))
        assertTrue(VideoTranscodeLogic.validateOutput(1024L, valid))
        assertFalse(VideoTranscodeLogic.validateOutput(0L, valid))
        assertFalse(VideoTranscodeLogic.validateOutput(VideoTranscodeLogic.MAX_BYTES + 1L, valid))
    }

    @Test
    fun `transcode necessity follows size and long side`() {
        assertTrue(VideoTranscodeLogic.needsTranscode(null, 1280, 720))
        assertTrue(VideoTranscodeLogic.needsTranscode(5L * 1024L * 1024L, 1920, 1080))
        assertFalse(VideoTranscodeLogic.needsTranscode(5L * 1024L * 1024L, 1280, 720))
        assertFalse(
            VideoTranscodeLogic.needsTranscode(
                VideoTranscodeLogic.TRANSCODE_THRESHOLD_BYTES,
                720,
                1280,
            ),
        )
        assertTrue(
            VideoTranscodeLogic.needsTranscode(
                VideoTranscodeLogic.TRANSCODE_THRESHOLD_BYTES + 1L,
                640,
                480,
            ),
        )
    }

    @Test
    fun `plan rejects invalid source metadata`() {
        val mime = VideoTranscodeLogic.plan(
            mimeType = "image/jpeg",
            fileName = "a.jpg",
            sizeBytes = 1000L,
            width = 100,
            height = 100,
            durationMs = 1000L,
            ffmpegAvailable = true,
        )
        assertEquals(VideoTranscodePlan.Reject(VideoTranscodeLogic.UNSUPPORTED_MESSAGE), mime)
        val empty = VideoTranscodeLogic.plan(
            mimeType = "video/mp4",
            fileName = "a.mp4",
            sizeBytes = 0L,
            width = 100,
            height = 100,
            durationMs = 1000L,
            ffmpegAvailable = true,
        )
        assertEquals(VideoTranscodePlan.Reject(VideoTranscodeLogic.EMPTY_MESSAGE), empty)
        val tooBig = VideoTranscodeLogic.plan(
            mimeType = "video/mp4",
            fileName = "a.mp4",
            sizeBytes = VideoTranscodeLogic.MAX_BYTES + 1L,
            width = 100,
            height = 100,
            durationMs = 1000L,
            ffmpegAvailable = true,
        )
        assertEquals(VideoTranscodePlan.Reject(VideoTranscodeLogic.TOO_LARGE_MESSAGE), tooBig)
        val tooLong = VideoTranscodeLogic.plan(
            mimeType = "video/mp4",
            fileName = "a.mp4",
            sizeBytes = 1000L,
            width = 100,
            height = 100,
            durationMs = VideoTranscodeLogic.MAX_DURATION_MS + 1L,
            ffmpegAvailable = true,
        )
        assertEquals(VideoTranscodePlan.Reject(VideoTranscodeLogic.TOO_LONG_MESSAGE), tooLong)
    }

    @Test
    fun `plan passes through small or no-ffmpeg and transcodes large video`() {
        val small = VideoTranscodeLogic.plan(
            mimeType = "video/quicktime",
            fileName = "  ",
            sizeBytes = 1_000_000L,
            width = 1280,
            height = 720,
            durationMs = 5_000L,
            ffmpegAvailable = true,
        )
        assertEquals(VideoTranscodePlan.Passthrough("video/quicktime", "video.mov"), small)
        val noFfmpeg = VideoTranscodeLogic.plan(
            mimeType = null,
            fileName = "clip.mp4",
            sizeBytes = 50L * 1024L * 1024L,
            width = 1920,
            height = 1080,
            durationMs = 5_000L,
            ffmpegAvailable = false,
        )
        assertEquals(VideoTranscodePlan.Passthrough("video/mp4", "clip.mp4"), noFfmpeg)
        val transcode = VideoTranscodeLogic.plan(
            mimeType = "video/mp4",
            fileName = "clip.mp4",
            sizeBytes = 50L * 1024L * 1024L,
            width = 1920,
            height = 1080,
            durationMs = 5_000L,
            ffmpegAvailable = true,
        )
        assertEquals(VideoTranscodePlan.Transcode(VideoTranscodeOptions()), transcode)
    }

    @Test
    fun `error normalization trims and falls back`() {
        assertEquals("ffmpeg error", VideoTranscodeLogic.normalizeError("  ffmpeg error  "))
        assertEquals(VideoTranscodeLogic.DEFAULT_FAILURE_MESSAGE, VideoTranscodeLogic.normalizeError("   "))
        assertEquals(VideoTranscodeLogic.DEFAULT_FAILURE_MESSAGE, VideoTranscodeLogic.normalizeError(null))
        assertEquals("ftyp", VideoTranscodeLogic.readAscii("0000ftyp".toByteArray(), 4, 4))
        assertEquals("", VideoTranscodeLogic.readAscii(ByteArray(0), 4, 4))
    }
}
