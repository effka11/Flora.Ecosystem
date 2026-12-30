package social.flora.platform

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FfiHostCallException
import social.flora.ffi.FfiHostStatus

class AndroidHostServicesTest {
    @Test
    fun `unconfigured host services fail closed`() {
        assertFalse(AndroidHostServices.isConfigured())
        assertHostError { AndroidHostServices.httpExecute("{}".toByteArray()) }
        assertHostError { AndroidHostServices.httpTransfer("{}".toByteArray()) }
        assertHostError { AndroidHostServices.dpopSign("{}".toByteArray()) }
        assertHostError { AndroidHostServices.tokenLoad() }
        assertHostError { AndroidHostServices.tokenStore(byteArrayOf(1)) }
        assertHostError { AndroidHostServices.tokenClear() }
        assertNull(AndroidHostServices.resolveSandboxFile("handle"))
        assertNull(AndroidHostServices.registerSandboxFile("name"))
        AndroidHostServices.clearSandboxFiles()
    }

    @Test
    fun `clearSandboxFiles deletes staged files and invalidates handles`() {
        val root = Files.createTempDirectory("flora-sandbox-clear").toFile()
        val sandbox = File(root, "sandbox")
        val tokens = File(root, "tokens")
        try {
            assertTrue(
                AndroidHostServices.configureForTests("https://api.flora-s.net", sandbox, tokens),
            )
            val handle = requireNotNull(AndroidHostServices.registerSandboxFile("staged.bin"))
            val staged = requireNotNull(AndroidHostServices.resolveSandboxFile(handle))
            staged.parentFile?.mkdirs()
            staged.writeBytes(byteArrayOf(1, 2, 3))
            assertTrue(staged.isFile)

            AndroidHostServices.clearSandboxFiles()

            assertNull(AndroidHostServices.resolveSandboxFile(handle))
            assertFalse(staged.exists())
        } finally {
            AndroidHostServices.resetForTests()
            root.deleteRecursively()
        }
    }

    @Test
    fun `normalizeOrigin accepts only canonical origins`() {
        assertEquals("https://api.flora-s.net", AndroidHostServices.normalizeOrigin("https://api.flora-s.net/"))
        assertEquals(
            "https://api.flora-s.net",
            AndroidHostServices.normalizeOrigin("HTTPS://API.Flora-S.net:443"),
        )
        assertEquals(
            "http://localhost:5290",
            AndroidHostServices.normalizeOrigin("http://localhost:5290"),
        )
        assertEquals("http://localhost", AndroidHostServices.normalizeOrigin("http://localhost:80/"))
        assertEquals("http://[::1]:8080", AndroidHostServices.normalizeOrigin("http://[::1]:8080"))
        assertEquals("http://127.0.0.1:5290", AndroidHostServices.normalizeOrigin("http://127.0.0.1:5290"))
        assertNull(AndroidHostServices.normalizeOrigin("http://api.flora-s.net"))
        assertNull(AndroidHostServices.normalizeOrigin("http://192.168.1.10:8080"))
        assertNull(AndroidHostServices.normalizeOrigin("http://localhost.evil.example"))
        assertNull(AndroidHostServices.normalizeOrigin(""))
        assertNull(AndroidHostServices.normalizeOrigin("ftp://host"))
        assertNull(AndroidHostServices.normalizeOrigin("https://host/path"))
        assertNull(AndroidHostServices.normalizeOrigin("https://user@host"))
        assertNull(AndroidHostServices.normalizeOrigin("https://host?x=1"))
        assertNull(AndroidHostServices.normalizeOrigin("https://host#frag"))
        assertNull(AndroidHostServices.normalizeOrigin("/relative"))
    }

    @Test
    fun `sandbox names are sanitized against traversal`() {
        assertEquals("photo.jpg", AndroidHostServices.sanitizeSandboxName("photo.jpg"))
        assertNull(AndroidHostServices.sanitizeSandboxName(""))
        assertNull(AndroidHostServices.sanitizeSandboxName("."))
        assertNull(AndroidHostServices.sanitizeSandboxName(".."))
        assertNull(AndroidHostServices.sanitizeSandboxName("../x"))
        assertNull(AndroidHostServices.sanitizeSandboxName("a/b"))
        assertNull(AndroidHostServices.sanitizeSandboxName("a\\b"))
        assertNull(AndroidHostServices.sanitizeSandboxName("a\u0000b"))
    }

    @Test
    fun `writeDownloadFile rejects bodies above the bound and leaves no partial file`() {
        val dir = Files.createTempDirectory("flora-download-bound").toFile()
        val target = File(dir, "out.bin")
        try {
            val error = assertThrows(FfiHostCallException::class.java) {
                AndroidHostServices.writeDownloadFile(target, "0123456789".byteInputStream(), maxBytes = 5L)
            }
            assertEquals(FfiHostStatus.PROTOCOL, error.status)
            assertFalse(target.exists())
            assertTrue(dir.listFiles().orEmpty().isEmpty())
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun `token store is absent on empty directory and fails closed on corrupt blob`() {
        val directory = Files.createTempDirectory("flora-token-store").toFile()
        try {
            assertNull(AndroidTokenStore.load(directory))
            AndroidTokenStore.clear(directory)

            File(directory, "flora_v2_session_tokens_v1.sealed").writeBytes(ByteArray(5))
            assertThrows(IllegalStateException::class.java) {
                AndroidTokenStore.load(directory)
            }
        } finally {
            directory.deleteRecursively()
        }
    }

    @Test
    fun `token store refuses to write without android keystore and leaves no plaintext`() {
        val directory = Files.createTempDirectory("flora-token-store").toFile()
        try {
            assertThrows(IllegalStateException::class.java) {
                AndroidTokenStore.store(directory, "{\"access\":\"a\"}".toByteArray())
            }
            assertTrue(directory.listFiles().orEmpty().isEmpty())
        } finally {
            directory.deleteRecursively()
        }
    }

    private fun assertHostError(block: () -> Unit) {
        val error = assertThrows(FfiHostCallException::class.java) { block() }
        assertEquals(FfiHostStatus.INTERNAL, error.status)
    }
}
