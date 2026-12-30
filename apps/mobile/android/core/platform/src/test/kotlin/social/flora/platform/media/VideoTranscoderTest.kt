package social.flora.platform.media

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Test

class VideoTranscoderTest {
    @Test
    fun `input outside the allowed roots fails before any media read`() = runBlocking {
        val dir = Files.createTempDirectory("flora-video-test").toFile()
        val cacheDir = File(dir, "cache").also { it.mkdirs() }
        val outside = File(dir, "outside.mp4").apply { writeBytes(ByteArray(16)) }
        val transcoder = VideoTranscoder(cacheDir = cacheDir)

        val outcome =
            transcoder.transcode(outside.absolutePath) as VideoTranscodeOutcome.Failed
        assertEquals(VideoTranscodeLogic.EMPTY_MESSAGE, outcome.message)
    }
}
