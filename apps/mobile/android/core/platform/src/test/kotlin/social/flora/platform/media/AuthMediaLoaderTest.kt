package social.flora.platform.media

import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.ApiOutcome
import social.flora.ffi.FfiAbi
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiResponseHeadersDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto

class AuthMediaLoaderTest {
    private class FakeSandbox(private val root: File) : MediaSandbox {
        val files = mutableMapOf<String, File>()
        var failRegister = false
        var failResolve = false
        var unregistered = 0
        private var counter = 0

        override fun register(name: String): String? {
            if (failRegister) return null
            val handle = "handle-${counter++}"
            files[handle] = File(root, name)
            return handle
        }

        override fun resolve(handle: String): File? {
            if (failResolve) return null
            return files[handle]
        }

        override fun unregister(handle: String) {
            unregistered += 1
            files.remove(handle)
        }
    }

    private class Harness(
        val root: File = Files.createTempDirectory("flora-media-test").toFile(),
        val sandbox: FakeSandbox = FakeSandbox(File(root, "sandbox").also { it.mkdirs() }),
        val cacheDir: File = File(root, "cache").also { it.mkdirs() },
    ) {
        var downloadCalls = 0
        var uploadCalls = 0
        var nextId = 100L
        var cancelled = mutableListOf<Long>()
        var download: suspend (BridgeApiDownloadRequestDto, Long) -> ApiOutcome = { _, _ ->
            ApiOutcome.Unavailable
        }
        var upload: suspend (BridgeApiUploadRequestDto, Long) -> ApiOutcome = { _, _ ->
            ApiOutcome.Unavailable
        }

        fun loader(
            maxDownloadBytes: Long = 1024L * 1024L,
            maxUploadBytes: Long = 1024L * 1024L,
            memoryEntries: Int = 8,
            memoryBytes: Long = 64L * 1024L * 1024L,
        ): AuthMediaLoader = AuthMediaLoader(
            cacheDir = cacheDir,
            sandbox = sandbox,
            downloadCommand = { request, timeout ->
                downloadCalls += 1
                download(request, timeout)
            },
            uploadCommand = { request, timeout ->
                uploadCalls += 1
                upload(request, timeout)
            },
            cancelCommand = { id ->
                cancelled.add(id)
                FfiAbi.OK
            },
            nextRequestId = { nextId++ },
            timeoutMs = 5_000L,
            maxDownloadBytes = maxDownloadBytes,
            maxUploadBytes = maxUploadBytes,
            memoryCache = MediaLruCache(
                maxEntries = memoryEntries,
                maxWeightBytes = memoryBytes,
                weigh = { it.sizeBytes },
            ),
        )

        fun downloadWritten(
            bytes: ByteArray,
            status: Int = 200,
            contentType: String? = "image/jpeg",
        ): suspend (BridgeApiDownloadRequestDto, Long) -> ApiOutcome = { request, _ ->
            val file = sandbox.resolve(request.fileHandle)
                ?: error("sandbox file missing")
            file.parentFile?.mkdirs()
            file.writeBytes(bytes)
            ApiOutcome.Completed(mediaResponse(status, request.requestId, contentType))
        }
    }

    @Test
    fun `load downloads publishes file and serves memory cache hit`() = runBlocking {
        val harness = Harness()
        harness.download = harness.downloadWritten("hello-image".toByteArray())
        val loader = harness.loader()

        val first = loader.load("/api/media/a")
        assertTrue(first is MediaLoadResult.Success)
        first as MediaLoadResult.Success
        assertFalse(first.fromMemoryCache)
        assertEquals("hello-image".length.toLong(), first.sizeBytes)
        assertEquals("image/jpeg", first.contentType)
        assertTrue(first.path.endsWith(".jpg"))
        assertTrue(first.uri.startsWith("file://"))
        assertEquals("hello-image", File(first.path).readText())
        assertEquals(1, harness.downloadCalls)
        assertEquals(1, harness.sandbox.unregistered)

        val second = loader.load("/api/media/a")
        assertTrue(second is MediaLoadResult.Success)
        second as MediaLoadResult.Success
        assertTrue(second.fromMemoryCache)
        assertEquals(first.path, second.path)
        assertEquals(1, harness.downloadCalls)

        File(first.path).delete()
        assertNull(loader.cached("/api/media/a"))
        val third = loader.load("/api/media/a")
        assertTrue(third is MediaLoadResult.Success)
        assertFalse((third as MediaLoadResult.Success).fromMemoryCache)
        assertEquals(2, harness.downloadCalls)
    }

    @Test
    fun `load rejects invalid api paths before any command`() = runBlocking {
        val harness = Harness()
        val loader = harness.loader()
        val traversal = loader.load("/api/../secret")
        val absolute = loader.load("https://example.com/a")
        val empty = loader.load("")
        for (result in listOf(traversal, absolute, empty)) {
            assertEquals(
                MediaLoadErrorKind.INVALID_REQUEST,
                (result as MediaLoadResult.Failure).error.kind,
            )
        }
        assertEquals(0, harness.downloadCalls)
        assertEquals(0, harness.uploadCalls)
    }

    @Test
    fun `load maps http error and cleans sandbox file`() = runBlocking {
        val harness = Harness()
        harness.download = harness.downloadWritten("nope".toByteArray(), status = 404)
        val loader = harness.loader()
        val result = loader.load("/api/media/missing")
        val error = (result as MediaLoadResult.Failure).error
        assertEquals(MediaLoadErrorKind.HTTP, error.kind)
        assertEquals(404, error.status)
        assertTrue(harness.sandbox.files.values.all { !it.exists() })
    }

    @Test
    fun `load maps transport outcomes to closed errors`() = runBlocking {
        val harness = Harness()
        val loader = harness.loader()
        val outcomes = listOf(
            ApiOutcome.TimedOut to MediaLoadErrorKind.TIMEOUT,
            ApiOutcome.Cancelled to MediaLoadErrorKind.CANCELLED,
            ApiOutcome.Unavailable to MediaLoadErrorKind.UNAVAILABLE,
            ApiOutcome.Rejected(FfiAbi.HOST_ERROR, null) to MediaLoadErrorKind.NETWORK,
            ApiOutcome.Rejected(FfiAbi.PAYLOAD_TOO_LARGE, null) to MediaLoadErrorKind.OVERSIZED,
            ApiOutcome.Rejected(FfiAbi.FSCP_ERROR, null) to MediaLoadErrorKind.REJECTED,
        )
        for ((outcome, expected) in outcomes) {
            harness.download = { _, _ -> outcome }
            val result = loader.load("/api/media/x")
            assertEquals(expected, (result as MediaLoadResult.Failure).error.kind)
        }
        assertTrue(harness.sandbox.files.values.all { !it.exists() })
    }

    @Test
    fun `load rejects too large and empty downloads`() = runBlocking {
        val harness = Harness()
        val loader = harness.loader(maxDownloadBytes = 4L)
        harness.download = harness.downloadWritten(ByteArray(5) { 1 })
        val tooLarge = loader.load("/api/media/big")
        assertEquals(
            MediaLoadErrorKind.TOO_LARGE,
            (tooLarge as MediaLoadResult.Failure).error.kind,
        )
        harness.download = harness.downloadWritten(ByteArray(0))
        val empty = loader.load("/api/media/empty")
        assertEquals(
            MediaLoadErrorKind.EMPTY,
            (empty as MediaLoadResult.Failure).error.kind,
        )
        assertTrue(harness.sandbox.files.values.all { !it.exists() })
        assertTrue(harness.cacheDir.listFiles().orEmpty().isEmpty())
    }

    @Test
    fun `load fails when sandbox cannot register or resolve`() = runBlocking {
        val harness = Harness()
        val loader = harness.loader()
        harness.sandbox.failRegister = true
        val registerFail = loader.load("/api/media/a")
        assertEquals(
            MediaLoadErrorKind.SANDBOX_UNAVAILABLE,
            (registerFail as MediaLoadResult.Failure).error.kind,
        )
        harness.sandbox.failRegister = false
        harness.sandbox.failResolve = true
        val resolveFail = loader.load("/api/media/a")
        assertEquals(
            MediaLoadErrorKind.SANDBOX_UNAVAILABLE,
            (resolveFail as MediaLoadResult.Failure).error.kind,
        )
        assertEquals(0, harness.downloadCalls)
    }

    @Test
    fun `upload copies bytes into sandbox and maps success`() = runBlocking {
        val harness = Harness()
        val source = File(harness.cacheDir, "voice.m4a").apply { writeBytes(ByteArray(32) { 7 }) }
        var observedBytes: ByteArray? = null
        var observedContentType: String? = null
        var observedLength: Long? = null
        var observedMethod: String? = null
        harness.upload = { request, _ ->
            observedBytes = harness.sandbox.resolve(request.fileHandle)?.readBytes()
            observedContentType = request.metadata.contentType
            observedLength = request.metadata.contentLength
            observedMethod = request.method.name
            ApiOutcome.Completed(mediaResponse(201, request.requestId))
        }
        val loader = harness.loader()
        val result = loader.upload(
            localPath = source.absolutePath,
            pathAndQuery = "/api/messages/voice",
            contentType = "audio/mp4",
            fileName = "voice.m4a",
        )
        val success = result as MediaUploadResult.Success
        assertEquals(201, success.status)
        assertEquals(32, observedBytes?.size)
        assertEquals("audio/mp4", observedContentType)
        assertEquals(32L, observedLength)
        assertEquals("POST", observedMethod)
        assertEquals(1, harness.uploadCalls)
        assertEquals(1, harness.sandbox.unregistered)
        assertTrue(harness.sandbox.files.values.all { !it.exists() })
    }

    @Test
    fun `upload validates local file and maps transport failures`() = runBlocking {
        val harness = Harness()
        val loader = harness.loader(maxUploadBytes = 4L)
        val missing = loader.upload(
            localPath = File(harness.cacheDir, "missing.bin").absolutePath,
            pathAndQuery = "/api/upload",
        )
        assertEquals(
            MediaLoadErrorKind.FILE_MISSING,
            (missing as MediaUploadResult.Failure).error.kind,
        )
        val empty = File(harness.cacheDir, "empty.bin").apply { writeBytes(ByteArray(0)) }
        val emptyResult = loader.upload(empty.absolutePath, "/api/upload")
        assertEquals(MediaLoadErrorKind.EMPTY, (emptyResult as MediaUploadResult.Failure).error.kind)
        val tooLarge = File(harness.cacheDir, "large.bin").apply { writeBytes(ByteArray(5)) }
        val largeResult = loader.upload(tooLarge.absolutePath, "/api/upload")
        assertEquals(
            MediaLoadErrorKind.TOO_LARGE,
            (largeResult as MediaUploadResult.Failure).error.kind,
        )
        val invalid = loader.upload(empty.absolutePath, "/api/../x")
        assertEquals(
            MediaLoadErrorKind.INVALID_REQUEST,
            (invalid as MediaUploadResult.Failure).error.kind,
        )
        val outside = File(harness.root, "outside.bin").apply { writeBytes(ByteArray(3)) }
        val outsideResult = loader.upload(outside.absolutePath, "/api/upload")
        assertEquals(
            MediaLoadErrorKind.INVALID_REQUEST,
            (outsideResult as MediaUploadResult.Failure).error.kind,
        )
        val traversal = loader.upload(
            File(harness.cacheDir, "../escape.bin").absolutePath,
            "/api/upload",
        )
        assertEquals(
            MediaLoadErrorKind.INVALID_REQUEST,
            (traversal as MediaUploadResult.Failure).error.kind,
        )
        assertEquals(0, harness.uploadCalls)

        val small = File(harness.cacheDir, "small.bin").apply { writeBytes(ByteArray(3)) }
        harness.upload = { request, _ -> ApiOutcome.Completed(mediaResponse(500, request.requestId)) }
        assertEquals(
            500,
            ((loader.upload(small.absolutePath, "/api/upload") as MediaUploadResult.Failure).error).status,
        )
        harness.upload = { _, _ -> ApiOutcome.Unavailable }
        assertEquals(
            MediaLoadErrorKind.UNAVAILABLE,
            (loader.upload(small.absolutePath, "/api/upload") as MediaUploadResult.Failure).error.kind,
        )
        harness.upload = { _, _ -> ApiOutcome.TimedOut }
        assertEquals(
            MediaLoadErrorKind.TIMEOUT,
            (loader.upload(small.absolutePath, "/api/upload") as MediaUploadResult.Failure).error.kind,
        )
        harness.upload = { _, _ -> ApiOutcome.Rejected(FfiAbi.HOST_ERROR, null) }
        assertEquals(
            MediaLoadErrorKind.NETWORK,
            (loader.upload(small.absolutePath, "/api/upload") as MediaUploadResult.Failure).error.kind,
        )
        assertTrue(harness.sandbox.files.values.all { !it.exists() })
    }

    @Test
    fun `cancellation propagates and cancels active ffi request`() {
        val harness = Harness()
        harness.download = { _, _ -> throw CancellationException("cancelled") }
        val loader = harness.loader()
        assertThrows(CancellationException::class.java) {
            runBlocking { loader.load("/api/media/cancel") }
        }
        assertEquals(listOf(100L), harness.cancelled)
        assertTrue(harness.sandbox.files.values.all { !it.exists() })
    }

    @Test
    fun `cancel delegates request id and clear memory cache`() = runBlocking {
        val harness = Harness()
        harness.download = harness.downloadWritten("data".toByteArray(), contentType = "image/png")
        val loader = harness.loader()
        val loaded = loader.load("/api/media/png") as MediaLoadResult.Success
        assertTrue(loaded.path.endsWith(".png"))
        assertEquals(FfiAbi.OK, loader.cancel(777L))
        assertEquals(listOf(777L), harness.cancelled)
        loader.clearMemoryCache()
        assertNull(loader.cached("/api/media/png"))
    }

}

private fun mediaResponse(
    status: Int,
    requestId: Long,
    contentType: String? = null,
): BridgeApiResponseDto = BridgeApiResponseDto(
    body = null,
    headers = BridgeApiResponseHeadersDto(
        cacheControl = null,
        contentType = contentType,
        etag = null,
        requestId = null,
        retryAfter = null,
    ),
    requestId = requestId,
    status = status,
)
