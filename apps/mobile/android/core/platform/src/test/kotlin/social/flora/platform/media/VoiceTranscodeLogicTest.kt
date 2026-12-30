package social.flora.platform.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VoiceTranscodeLogicTest {
    @Test
    fun `limits and content type match rn voice limits`() {
        assertEquals(14L * 1024L * 1024L, VoiceTranscodeLogic.MAX_UPLOAD_BYTES)
        assertEquals(30L * 60L * 1000L, VoiceTranscodeLogic.MAX_DURATION_MS)
        assertEquals("audio/mp4", VoiceTranscodeLogic.HE_AAC_CONTENT_TYPE)
        assertEquals(256, VoiceTranscodeLogic.MIN_VALID_M4A_BYTES)
        assertEquals(120_000L, VoiceTranscodeLogic.TRANSCODE_TIMEOUT_MS)
        assertEquals(
            "-c:a aac -profile:a aac_low -b:a 48k -ac 1 -ar 44100",
            VoiceTranscodeLogic.ENCODE_ARGS,
        )
    }

    @Test
    fun `strip quote and command builder mirror rn ffmpeg command`() {
        assertEquals("/tmp/in.m4a", VoiceTranscodeLogic.stripFileUri("file:///tmp/in.m4a"))
        assertEquals("\"/tmp/a\\\"b.m4a\"", VoiceTranscodeLogic.quotePath("/tmp/a\"b.m4a"))
        assertEquals(
            "-y -i \"/tmp/in.m4a\" -vn -map_metadata -1 " +
                "-c:a aac -profile:a aac_low -b:a 48k -ac 1 -ar 44100 " +
                "-movflags +faststart \"/tmp/out.m4a\"",
            VoiceTranscodeLogic.buildCommand("file:///tmp/in.m4a", "/tmp/out.m4a"),
        )
        assertEquals(
            "-y -i \"/a b.m4a\" -vn -map_metadata -1 -c:a aac -movflags +faststart \"/c.m4a\"",
            VoiceTranscodeLogic.buildCommand("/a b.m4a", "/c.m4a", "-c:a aac"),
        )
    }

    @Test
    fun `output file name and ascii helper`() {
        assertEquals("voice-out-12345.m4a", VoiceTranscodeLogic.outputFileName(12_345L))
        val bytes = byteArrayOf(0, 1, 0x66, 0x74, 0x79, 0x70, 0) // ftyp at offset 2
        assertEquals("ftyp", VoiceTranscodeLogic.readAscii(bytes, 2, 4))
        assertEquals("", VoiceTranscodeLogic.readAscii(bytes, 20, 4))
        assertEquals("", VoiceTranscodeLogic.readAscii(bytes, -1, 2))
    }

    @Test
    fun `m4a container validation requires ftyp and minimum size`() {
        val valid = ByteArray(256).also { it[4] = 'f'.code.toByte(); it[5] = 't'.code.toByte(); it[6] = 'y'.code.toByte(); it[7] = 'p'.code.toByte() }
        assertTrue(VoiceTranscodeLogic.isValidM4aContainer(valid))
        assertFalse(VoiceTranscodeLogic.isValidM4aContainer(valid.copyOf(255)))
        val wrong = valid.copyOf()
        wrong[4] = 'm'.code.toByte()
        assertFalse(VoiceTranscodeLogic.isValidM4aContainer(wrong))
        assertFalse(VoiceTranscodeLogic.isValidM4aContainer(ByteArray(0)))
        assertTrue(VoiceTranscodeLogic.validateOutput(300L, valid))
        assertFalse(VoiceTranscodeLogic.validateOutput(255L, valid))
    }

    @Test
    fun `content type from uri covers legacy containers`() {
        assertEquals("audio/x-caf", VoiceTranscodeLogic.contentTypeFromUri("/x/a.CAF"))
        assertEquals("audio/3gpp", VoiceTranscodeLogic.contentTypeFromUri("/x/a.3gp"))
        assertEquals("audio/webm", VoiceTranscodeLogic.contentTypeFromUri("file:///x/a.webm"))
        assertEquals("audio/ogg", VoiceTranscodeLogic.contentTypeFromUri("/x/a.ogg"))
        assertEquals("audio/mp4", VoiceTranscodeLogic.contentTypeFromUri("file:///x/a.m4a"))
    }

    @Test
    fun `plan passes through native m4a and small webm`() {
        val head = validM4a()
        val nativePlan = VoiceTranscodeLogic.plan(1024L, head, "file:///a.m4a", ffmpegAvailable = true)
        assertEquals(VoiceTranscodePlan.Passthrough("audio/mp4"), nativePlan)
        val webmPlan = VoiceTranscodeLogic.plan(1024L, ByteArray(300), "file:///a.webm", ffmpegAvailable = false)
        assertEquals(VoiceTranscodePlan.Passthrough("audio/webm"), webmPlan)
        val smallUnknown = VoiceTranscodeLogic.plan(1024L, ByteArray(300), "file:///a.bin", ffmpegAvailable = true)
        assertEquals(VoiceTranscodeDecision.Failed(VoiceTranscodeLogic.DAMAGED_MESSAGE).message, (smallUnknown as VoiceTranscodePlan.Reject).message)
    }

    @Test
    fun `plan rejects empty oversized without ffmpeg and damaged`() {
        val head = validM4a()
        val empty = VoiceTranscodeLogic.plan(0L, head, "/a.m4a", ffmpegAvailable = true)
        assertEquals(VoiceTranscodePlan.Reject(VoiceTranscodeLogic.EMPTY_MESSAGE), empty)
        val oversized = VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L
        val noFfmpeg = VoiceTranscodeLogic.plan(oversized, head, "/a.m4a", ffmpegAvailable = false)
        assertEquals(
            VoiceTranscodePlan.Reject(VoiceTranscodeLogic.TOO_LARGE_WITHOUT_FFMPEG_MESSAGE),
            noFfmpeg,
        )
        val damaged = VoiceTranscodeLogic.plan(1024L, ByteArray(300), "/a.m4a", ffmpegAvailable = true)
        assertEquals(VoiceTranscodePlan.Reject(VoiceTranscodeLogic.DAMAGED_MESSAGE), damaged)
    }

    @Test
    fun `plan transcodes oversized input when ffmpeg is available`() {
        val oversized = VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L
        val plan = VoiceTranscodeLogic.plan(oversized, ByteArray(300), "/a.webm", ffmpegAvailable = true)
        assertEquals(VoiceTranscodePlan.Transcode(VoiceTranscodeLogic.ENCODE_ARGS), plan)
        val badM4a = ByteArray(300)
        val planBad = VoiceTranscodeLogic.plan(oversized, badM4a, "/a.webm", ffmpegAvailable = true)
        assertTrue(planBad is VoiceTranscodePlan.Transcode)
    }

    @Test
    fun `passthrough decision validates size and container`() {
        val ok = VoiceTranscodeLogic.passthroughDecision(1024L, validM4a(), "/a.m4a")
        assertEquals(VoiceTranscodeDecision.Passthrough("audio/mp4"), ok)
        val zero = VoiceTranscodeLogic.passthroughDecision(0L, validM4a(), "/a.m4a")
        assertEquals(VoiceTranscodeDecision.Failed(VoiceTranscodeLogic.EMPTY_MESSAGE), zero)
        val big = VoiceTranscodeLogic.passthroughDecision(
            VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L,
            validM4a(),
            "/a.m4a",
        )
        assertEquals(
            VoiceTranscodeDecision.Failed(VoiceTranscodeLogic.TOO_LARGE_WITHOUT_FFMPEG_MESSAGE),
            big,
        )
        val damaged = VoiceTranscodeLogic.passthroughDecision(1024L, ByteArray(300), "/a.m4a")
        assertEquals(VoiceTranscodeDecision.Failed(VoiceTranscodeLogic.DAMAGED_MESSAGE), damaged)
    }

    @Test
    fun `transcode fallbacks mirror rn error handling`() {
        val oversized = VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L
        val head = validM4a()
        val runtime = VoiceTranscodeLogic.afterTranscodeFailure(
            inputSizeBytes = oversized,
            inputHead = ByteArray(300),
            inputUri = "/a.webm",
            ffmpegAvailable = true,
            rawError = "ffmpegSession failed",
            runtimeError = true,
        )
        assertEquals(
            VoiceTranscodeDecision.Failed(VoiceTranscodeLogic.TOO_LARGE_WITHOUT_FFMPEG_MESSAGE),
            runtime,
        )
        val runtimeSmall = VoiceTranscodeLogic.afterTranscodeFailure(
            inputSizeBytes = 1024L,
            inputHead = head,
            inputUri = "/a.m4a",
            ffmpegAvailable = true,
            rawError = "ffmpegSession failed",
            runtimeError = true,
        )
        assertEquals(
            VoiceTranscodeDecision.Passthrough("audio/mp4"),
            runtimeSmall,
        )
        val small = VoiceTranscodeLogic.afterTranscodeFailure(
            inputSizeBytes = 1024L,
            inputHead = head,
            inputUri = "/a.m4a",
            ffmpegAvailable = true,
            rawError = "boom",
            runtimeError = false,
        )
        assertEquals(VoiceTranscodeDecision.Passthrough("audio/mp4"), small)
        val failed = VoiceTranscodeLogic.afterTranscodeFailure(
            inputSizeBytes = oversized,
            inputHead = head,
            inputUri = "/a.m4a",
            ffmpegAvailable = true,
            rawError = "  encoder exploded ",
            runtimeError = false,
        )
        assertEquals(VoiceTranscodeDecision.Failed("encoder exploded"), failed)
        val tooLarge = VoiceTranscodeLogic.afterOutputTooLarge(oversized, head, "/a.m4a")
        assertEquals(
            VoiceTranscodeDecision.Failed(VoiceTranscodeLogic.TOO_LARGE_WITHOUT_FFMPEG_MESSAGE),
            tooLarge,
        )
    }

    @Test
    fun `error normalization and return codes`() {
        assertEquals(
            VoiceTranscodeLogic.UNAVAILABLE_MESSAGE,
            VoiceTranscodeLogic.normalizeError("FFmpegKitReactNativeModule is null", true),
        )
        assertEquals(
            VoiceTranscodeLogic.UNAVAILABLE_MESSAGE,
            VoiceTranscodeLogic.normalizeError("value is null", ffmpegAvailable = false),
        )
        assertEquals(
            "raw failure",
            VoiceTranscodeLogic.normalizeError("  raw failure ", true),
        )
        assertEquals(
            VoiceTranscodeLogic.DEFAULT_FAILURE_MESSAGE,
            VoiceTranscodeLogic.normalizeError("   ", true),
        )
        assertTrue(VoiceTranscodeLogic.isSuccessReturnCode(0))
        assertFalse(VoiceTranscodeLogic.isSuccessReturnCode(1))
        assertFalse(VoiceTranscodeLogic.isSuccessReturnCode(null))
        assertTrue(VoiceTranscodeLogic.isCancelReturnCode(255))
        assertFalse(VoiceTranscodeLogic.isCancelReturnCode(0))
    }

    private fun validM4a(): ByteArray = ByteArray(300).also {
        it[4] = 'f'.code.toByte()
        it[5] = 't'.code.toByte()
        it[6] = 'y'.code.toByte()
        it[7] = 'p'.code.toByte()
    }
}
