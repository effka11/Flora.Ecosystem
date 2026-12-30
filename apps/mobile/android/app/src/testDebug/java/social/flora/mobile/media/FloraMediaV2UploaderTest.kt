package social.flora.mobile.media

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.ApiOutcome
import social.flora.ffi.FfiAbi
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.platform.media.AuthMediaLoader
import social.flora.platform.media.MediaLruCache
import social.flora.platform.media.MediaSandbox

class FloraMediaV2UploaderTest {
    private class FakeSandbox(private val root: File) : MediaSandbox {
        val files = mutableMapOf<String, File>()
        private var counter = 0

        override fun register(name: String): String? {
            val handle = "handle-${counter++}"
            files[handle] = File(root, name)
            return handle
        }

        override fun resolve(handle: String): File? = files[handle]

        override fun unregister(handle: String) {
            files.remove(handle)
        }
    }

    private class Harness {
        val root: File = Files.createTempDirectory("flora-media-v2-test").toFile()
        val cacheDir: File = File(root, "cache").also { it.mkdirs() }
        val sandbox = FakeSandbox(File(root, "sandbox").also { it.mkdirs() })
        var uploadRequest: BridgeApiUploadRequestDto? = null
        var multipart: ByteArray? = null
        var uploadStatus = 200
        var uploadBody: String? = null

        fun loader(): AuthMediaLoader = AuthMediaLoader(
            cacheDir = cacheDir,
            sandbox = sandbox,
            downloadCommand = { _, _ -> ApiOutcome.Unavailable },
            uploadCommand = { request, _ ->
                uploadRequest = request
                val file = sandbox.resolve(request.fileHandle)
                    ?: return@AuthMediaLoader ApiOutcome.Rejected(FfiAbi.HOST_ERROR, null)
                multipart = file.readBytes()
                ApiOutcome.Completed(
                    BridgeApiResponseDto(
                        body = uploadBody,
                        headers = BridgeApiResponseHeadersDto(
                            cacheControl = null,
                            contentType = "application/json",
                            etag = null,
                            requestId = "req-${request.requestId}",
                            retryAfter = null,
                        ),
                        requestId = request.requestId,
                        status = uploadStatus,
                    ),
                )
            },
            cancelCommand = { FfiAbi.OK },
            nextRequestId = { 7L },
            timeoutMs = 5_000L,
            maxDownloadBytes = 1024L * 1024L,
            maxUploadBytes = 16L * 1024L * 1024L,
            memoryCache = MediaLruCache(
                maxEntries = 8,
                maxWeightBytes = 16L * 1024L * 1024L,
                weigh = { it.sizeBytes },
            ),
        )
    }

    @Test
    fun `uploadImage posts sealed multipart stream and parses the asset uuid`() = runBlocking {
        val harness = Harness()
        val assetUuid = "01a2bc65-862d-4273-a383-c99e75d4a77a"
        harness.uploadBody =
            "{\"mediaAssetUuid\":\"$assetUuid\",\"kind\":\"image\",\"size\":26,\"streamLength\":67}"
        val uploader = FloraMediaV2Uploader(harness.cacheDir, harness.loader())
        val plaintext = "fcs2 media image payload".toByteArray()

        val uploaded = uploader.uploadImage(
            toUserUuid = "00000000-0000-4000-8000-000000000511",
            friBytes = plaintext,
        )
        assertNotNull(uploaded)
        assertEquals(assetUuid, uploaded!!.assetUuid)
        assertEquals(plaintext.size.toLong(), uploaded.encryption.size)
        assertEquals(FSCP_MEDIA_STREAM_CHUNK_SIZE, uploaded.encryption.chunkSize)

        val request = requireNotNull(harness.uploadRequest)
        assertEquals(BridgeHttpMethod.POST, request.method)
        assertEquals("/api/messaging/media-assets", request.pathAndQuery)
        assertTrue(request.metadata.contentType!!.startsWith("multipart/form-data; boundary="))
        val boundary = request.metadata.contentType!!.substringAfter("boundary=")
        val body = requireNotNull(harness.multipart)

        // Everything before the file part is ASCII multipart fields.
        val fileHeader = "Content-Disposition: form-data; name=\"file\"; filename=\"asset.bin\""
        val fileHeaderOffset = body.indexOfBytes(fileHeader)
        assertTrue(fileHeaderOffset > 0)
        val fields = body.copyOfRange(0, fileHeaderOffset).toString(Charsets.UTF_8)
        assertTrue(fields.contains("name=\"kind\"\r\n\r\nimage\r\n"))
        assertTrue(fields.contains("name=\"toUserUuid\"\r\n\r\n00000000-0000-4000-8000-000000000511\r\n"))
        assertTrue(fields.contains("name=\"contentType\"\r\n\r\nimage/x-flora-frc-i\r\n"))
        assertTrue(fields.contains("\"version\":2"))
        assertTrue(fields.contains("\"algorithm\":\"xchacha20-poly1305-stream\""))
        assertTrue(fields.contains("\"chunkSize\":65536"))
        assertTrue(fields.contains("\"size\":${plaintext.size}"))
        assertFalse(fields.contains("keyBase64Url"))
        assertFalse(fields.contains("headerBase64Url"))
        assertFalse(fields.contains("durationMs"))

        val streamMarker = "Content-Type: image/x-flora-frc-i\r\n\r\n"
        val streamStart = body.indexOfBytes(streamMarker) + streamMarker.length
        val closing = "\r\n--$boundary--\r\n"
        val streamEnd = body.size - closing.length
        assertEquals(closing, body.copyOfRange(streamEnd, body.size).toString(Charsets.UTF_8))
        val stream = body.copyOfRange(streamStart, streamEnd)
        assertEquals(24 + plaintext.size + 17, stream.size)
        assertArrayEquals(plaintext, fscpOpenMediaStreamV2(stream, uploaded.encryption))

        assertTrue(harness.cacheDir.listFiles().orEmpty().none { it.name.startsWith("media_upload_") })
    }

    @Test
    fun `uploadVoice includes duration and rejects invalid recipients or responses`() = runBlocking {
        val harness = Harness()
        val assetUuid = "01a2bc65-862d-4273-a383-c99e75d4a77a"
        harness.uploadBody =
            "{\"mediaAssetUuid\":\"$assetUuid\",\"kind\":\"voice\",\"size\":10,\"streamLength\":51}"
        val uploader = FloraMediaV2Uploader(harness.cacheDir, harness.loader())

        val uploaded = uploader.uploadVoice(
            toUserUuid = "00000000-0000-4000-8000-000000000511",
            audioBytes = ByteArray(10) { it.toByte() },
            durationMs = 2345L,
        )
        assertNotNull(uploaded)
        val body = requireNotNull(harness.multipart)
        val fileHeaderOffset = body.indexOfBytes("Content-Disposition: form-data; name=\"file\"")
        val fields = body.copyOfRange(0, fileHeaderOffset).toString(Charsets.UTF_8)
        assertTrue(fields.contains("name=\"kind\"\r\n\r\nvoice\r\n"))
        assertTrue(fields.contains("name=\"durationMs\"\r\n\r\n2345\r\n"))
        assertTrue(fields.contains("name=\"contentType\"\r\n\r\naudio/mp4\r\n"))
        assertFalse(fields.contains("keyBase64Url"))

        // Zero duration and non-uuid recipients never hit the network.
        harness.uploadRequest = null
        assertNull(
            uploader.uploadVoice(
                toUserUuid = "00000000-0000-4000-8000-000000000511",
                audioBytes = ByteArray(10),
                durationMs = 0L,
            ),
        )
        assertNull(uploader.uploadVoice("not-a-uuid", ByteArray(10), 1000L))
        assertNull(harness.uploadRequest)

        // A non-v4 asset id is rejected by the §6.2 plaintext contract.
        val v7 = "01a2bc65-862d-7273-a383-c99e75d4a77a"
        harness.uploadBody =
            "{\"mediaAssetUuid\":\"$v7\",\"kind\":\"voice\",\"size\":10,\"streamLength\":51}"
        assertNull(
            uploader.uploadVoice(
                toUserUuid = "00000000-0000-4000-8000-000000000511",
                audioBytes = ByteArray(10),
                durationMs = 1000L,
            ),
        )

        harness.uploadBody = "not json"
        assertNull(uploader.uploadImage("00000000-0000-4000-8000-000000000511", ByteArray(10)))
    }

    @Test
    fun `loadMessageVoice downloads decrypts into ephemeral cache and clear wipes it`() = runBlocking {
        val root = Files.createTempDirectory("flora-voice-store-test").toFile()
        val cacheDir = File(root, "cache").also { it.mkdirs() }
        val sandboxRoot = File(root, "sandbox").also { it.mkdirs() }
        val sandbox = FakeSandbox(sandboxRoot)
        val assetUuid = "01a2bc65-862d-4273-a383-c99e75d4a77a"
        val plaintext = ByteArray(4096) { index -> (index * 7 and 0xFF).toByte() }
        val key = ByteArray(32) { (it + 1).toByte() }
        val header = ByteArray(24) { (it + 3).toByte() }
        val sealed = fscpSealMediaStreamV2(plaintext, key, header)!!
        var downloads = 0
        val loader = AuthMediaLoader(
            cacheDir = cacheDir,
            sandbox = sandbox,
            downloadCommand = { request, _ ->
                downloads += 1
                val file = sandbox.resolve(request.fileHandle)
                    ?: return@AuthMediaLoader ApiOutcome.Rejected(FfiAbi.HOST_ERROR, null)
                file.parentFile?.mkdirs()
                file.writeBytes(sealed.stream)
                ApiOutcome.Completed(
                    BridgeApiResponseDto(
                        body = null,
                        headers = BridgeApiResponseHeadersDto(
                            cacheControl = null,
                            contentType = "application/octet-stream",
                            etag = null,
                            requestId = "req-${request.requestId}",
                            retryAfter = null,
                        ),
                        requestId = request.requestId,
                        status = 200,
                    ),
                )
            },
            uploadCommand = { _, _ -> ApiOutcome.Unavailable },
            cancelCommand = { FfiAbi.OK },
            nextRequestId = { 11L },
            timeoutMs = 5_000L,
            maxDownloadBytes = 1024L * 1024L,
            maxUploadBytes = 1024L * 1024L,
            memoryCache = MediaLruCache(
                maxEntries = 4,
                maxWeightBytes = 16L * 1024L * 1024L,
                weigh = { it.sizeBytes },
            ),
        )
        val store = FloraVoiceStore(cacheDir, loader)

        val uri = store.loadMessageVoice(assetUuid, "audio/mp4", sealed.encryption)
        assertNotNull(uri)
        assertTrue(uri!!.startsWith("file://"))
        val path = uri.removePrefix("file://").let { if (it.startsWith("/")) it else "/$it" }
        val file = File(path)
        assertTrue(file.isFile)
        assertArrayEquals(plaintext, file.readBytes())
        assertTrue(file.name.startsWith("voice_$assetUuid."))
        assertTrue(file.name.endsWith(".m4a"))
        assertEquals(1, downloads)
        assertEquals(uri, store.cachedVoiceUri(assetUuid))
        assertEquals(uri, store.loadMessageVoice(assetUuid, "audio/mp4", sealed.encryption))
        assertEquals(1, downloads)

        store.clear()
        assertNull(store.cachedVoiceUri(assetUuid))
        assertFalse(file.exists())
        assertTrue(cacheDir.listFiles().orEmpty().none { it.name == "voice_ephemeral" })
    }

    private fun ByteArray.indexOfBytes(needle: String): Int {
        val pattern = needle.toByteArray(Charsets.UTF_8)
        if (pattern.isEmpty() || pattern.size > size) return -1
        outer@ for (start in 0..size - pattern.size) {
            for (index in pattern.indices) {
                if (this[start + index] != pattern[index]) continue@outer
            }
            return start
        }
        return -1
    }
}
