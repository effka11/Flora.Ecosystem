package social.flora.platform.media

import java.io.File
import java.io.RandomAccessFile
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VoiceTranscoderTest {
    private class FakeRunner(
        var available: Boolean = true,
        var onExecute: (String) -> FfmpegExecutionResult = {
            FfmpegExecutionResult(
                available = true,
                success = false,
                returnCode = 1,
                logs = "fake failure",
                timedOut = false,
                cancelled = false,
            )
        },
    ) : FfmpegRunner {
        var calls = 0
        var lastCommand: String? = null

        override fun isAvailable(): Boolean = available

        override suspend fun execute(command: String, timeoutMs: Long): FfmpegExecutionResult {
            calls += 1
            lastCommand = command
            return onExecute(command)
        }
    }

    @Test
    fun `valid small m4a passes through without ffmpeg`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val input = File(dir, "in.m4a").apply { writeBytes(m4aBytes(300)) }
        val runner = FakeRunner()
        val transcoder = VoiceTranscoder(cacheDir = File(dir, "cache"), runner = runner, inputRoots = listOf(dir))
        val outcome = transcoder.transcode(input.absolutePath)
        val ready = outcome as VoiceTranscodeOutcome.Ready
        assertFalse(ready.transcoded)
        assertEquals("audio/mp4", ready.voice.contentType)
        assertEquals(input.absolutePath, ready.voice.uri)
        assertEquals(0, runner.calls)
    }

    @Test
    fun `small webm passes through and damaged file fails`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val webm = File(dir, "in.webm").apply { writeBytes(ByteArray(300)) }
        val damaged = File(dir, "bad.m4a").apply { writeBytes(ByteArray(300)) }
        val transcoder = VoiceTranscoder(cacheDir = File(dir, "cache"), runner = FakeRunner(), inputRoots = listOf(dir))
        val webmOutcome = transcoder.transcode(webm.absolutePath) as VoiceTranscodeOutcome.Ready
        assertEquals("audio/webm", webmOutcome.voice.contentType)
        assertFalse(webmOutcome.transcoded)
        val badOutcome = transcoder.transcode(damaged.absolutePath) as VoiceTranscodeOutcome.Failed
        assertEquals(VoiceTranscodeLogic.DAMAGED_MESSAGE, badOutcome.message)
    }

    @Test
    fun `empty and missing files fail with closed messages`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val empty = File(dir, "empty.m4a").apply { writeBytes(ByteArray(0)) }
        val missing = File(dir, "missing.m4a")
        val transcoder = VoiceTranscoder(cacheDir = File(dir, "cache"), runner = FakeRunner(), inputRoots = listOf(dir))
        assertEquals(
            VoiceTranscodeLogic.EMPTY_MESSAGE,
            (transcoder.transcode(empty.absolutePath) as VoiceTranscodeOutcome.Failed).message,
        )
        assertEquals(
            VoiceTranscodeLogic.EMPTY_MESSAGE,
            (transcoder.transcode(missing.absolutePath) as VoiceTranscodeOutcome.Failed).message,
        )
    }

    @Test
    fun `oversized input runs ffmpeg and validates output container`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val cacheDir = File(dir, "cache")
        val input = File(dir, "big.webm")
        RandomAccessFile(input, "rw").use { it.setLength(VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L) }
        val runner = FakeRunner(
            onExecute = { command ->
                val output = File(outputPathFromCommand(command))
                output.parentFile?.mkdirs()
                output.writeBytes(m4aBytes(300))
                FfmpegExecutionResult(true, true, 0, "ok", false, false)
            },
        )
        val transcoder = VoiceTranscoder(cacheDir = cacheDir, runner = runner, inputRoots = listOf(dir))
        val outcome = transcoder.transcode(input.absolutePath)
        val ready = outcome as VoiceTranscodeOutcome.Ready
        assertTrue(ready.transcoded)
        assertEquals("audio/mp4", ready.voice.contentType)
        assertTrue(ready.voice.uri.startsWith("file://"))
        assertEquals(1, runner.calls)
        val command = runner.lastCommand.orEmpty()
        assertTrue(command.contains("-c:a aac -profile:a aac_low -b:a 48k -ac 1 -ar 44100"))
        assertTrue(command.contains("-movflags +faststart"))
        assertEquals(1, cacheDir.listFiles().orEmpty().size)
    }

    @Test
    fun `ffmpeg failure and timeout return failed and clean output`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val cacheDir = File(dir, "cache")
        val input = File(dir, "big.m4a")
        RandomAccessFile(input, "rw").use { it.setLength(VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L) }
        val failure = FakeRunner(
            onExecute = { command ->
                val output = File(outputPathFromCommand(command))
                output.parentFile?.mkdirs()
                output.writeBytes(ByteArray(10))
                FfmpegExecutionResult(true, false, 1, "encoder exploded", false, false)
            },
        )
        val failed = VoiceTranscoder(cacheDir = cacheDir, runner = failure, inputRoots = listOf(dir))
            .transcode(input.absolutePath) as VoiceTranscodeOutcome.Failed
        assertEquals("encoder exploded", failed.message)
        assertTrue(cacheDir.listFiles().orEmpty().isEmpty())

        val timeout = FakeRunner(
            onExecute = { command ->
                val output = File(outputPathFromCommand(command))
                output.parentFile?.mkdirs()
                output.writeBytes(ByteArray(10))
                FfmpegExecutionResult(true, false, null, "", true, false)
            },
        )
        val timedOut = VoiceTranscoder(cacheDir = cacheDir, runner = timeout, inputRoots = listOf(dir))
            .transcode(input.absolutePath) as VoiceTranscodeOutcome.Failed
        assertEquals(VoiceTranscodeLogic.DEFAULT_FAILURE_MESSAGE, timedOut.message)
        assertTrue(cacheDir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `unavailable runner and bad cache dir degrade without throwing`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val input = File(dir, "big.webm")
        RandomAccessFile(input, "rw").use { it.setLength(VoiceTranscodeLogic.MAX_UPLOAD_BYTES + 1L) }
        val unavailable = FakeRunner(
            available = true,
            onExecute = { FfmpegExecutionResult.unavailableResult() },
        )
        val outcome = VoiceTranscoder(cacheDir = File(dir, "cache"), runner = unavailable, inputRoots = listOf(dir))
            .transcode(input.absolutePath)
        assertEquals(VoiceTranscodeOutcome.Unavailable, outcome)

        val cacheFile = File(dir, "not-a-dir").apply { writeText("x") }
        val badCache = VoiceTranscoder(cacheDir = cacheFile, runner = FakeRunner(), inputRoots = listOf(dir))
            .transcode(input.absolutePath)
        assertTrue(badCache is VoiceTranscodeOutcome.Failed)
    }

    @Test
    fun `input outside the allowed roots fails without running ffmpeg`() = runBlocking {
        val dir = Files.createTempDirectory("flora-voice-test").toFile()
        val cacheDir = File(dir, "cache").also { it.mkdirs() }
        val outside = File(dir, "outside.m4a").apply { writeBytes(m4aBytes(300)) }
        val sibling = File(dir, "cache2").also { it.mkdirs() }
        val siblingInput = File(sibling, "sibling.m4a").apply { writeBytes(m4aBytes(300)) }
        val runner = FakeRunner()
        val transcoder = VoiceTranscoder(cacheDir = cacheDir, runner = runner)

        val outsideOutcome =
            transcoder.transcode(outside.absolutePath) as VoiceTranscodeOutcome.Failed
        assertEquals(VoiceTranscodeLogic.DAMAGED_MESSAGE, outsideOutcome.message)
        val siblingOutcome =
            transcoder.transcode(siblingInput.absolutePath) as VoiceTranscodeOutcome.Failed
        assertEquals(VoiceTranscodeLogic.DAMAGED_MESSAGE, siblingOutcome.message)
        val traversalOutcome =
            transcoder.transcode(File(cacheDir, "../outside.m4a").absolutePath)
                as VoiceTranscodeOutcome.Failed
        assertEquals(VoiceTranscodeLogic.DAMAGED_MESSAGE, traversalOutcome.message)
        assertEquals(0, runner.calls)
    }

    private fun m4aBytes(size: Int): ByteArray = ByteArray(size).also {
        it[4] = 'f'.code.toByte()
        it[5] = 't'.code.toByte()
        it[6] = 'y'.code.toByte()
        it[7] = 'p'.code.toByte()
    }

    private fun outputPathFromCommand(command: String): String {
        val end = command.lastIndexOf('"')
        val start = command.lastIndexOf('"', end - 1)
        return command.substring(start + 1, end).replace("\\\"", "\"")
    }
}
