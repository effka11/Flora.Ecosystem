package social.flora.platform.media

import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import social.flora.ffi.ApiDownloadSandbox
import social.flora.ffi.ApiOutcome
import social.flora.ffi.ApiUploadSandbox
import social.flora.ffi.FfiAbi
import social.flora.ffi.FfiClient
import social.flora.ffi.FloraApiPath
import social.flora.ffi.contracts.BridgeApiDownloadRequestDto
import social.flora.ffi.contracts.BridgeApiResponseDto
import social.flora.ffi.contracts.BridgeApiTransferMetadataDto
import social.flora.ffi.contracts.BridgeApiUploadRequestDto
import social.flora.ffi.contracts.BridgeHttpMethod
import social.flora.platform.AndroidHostServices

/** Opaque sandbox handle seam over `AndroidHostServices` so the loader stays JVM-testable. */
interface MediaSandbox : ApiDownloadSandbox

object AndroidHostServicesSandbox : MediaSandbox, ApiUploadSandbox {
    override fun register(name: String): String? = AndroidHostServices.registerSandboxFile(name)

    override fun resolve(handle: String): File? = AndroidHostServices.resolveSandboxFile(handle)

    override fun unregister(handle: String) {
        AndroidHostServices.unregisterSandboxFile(handle)
    }
}

enum class MediaLoadErrorKind {
    INVALID_REQUEST,
    SANDBOX_UNAVAILABLE,
    NETWORK,
    TIMEOUT,
    CANCELLED,
    UNAVAILABLE,
    REJECTED,
    OVERSIZED,
    HTTP,
    FILE_MISSING,
    EMPTY,
    TOO_LARGE,
    IO,
}

data class MediaLoadError(
    val kind: MediaLoadErrorKind,
    val status: Int? = null,
    val errorCode: Int? = null,
)

data class CachedMedia(
    val key: String,
    val path: String,
    val uri: String,
    val sizeBytes: Long,
    val contentType: String?,
)

sealed interface MediaLoadResult {
    data class Success(
        val path: String,
        val uri: String,
        val sizeBytes: Long,
        val contentType: String?,
        val fromMemoryCache: Boolean,
        val fromDiskCache: Boolean = false,
    ) : MediaLoadResult

    data class Failure(val error: MediaLoadError) : MediaLoadResult
}

sealed interface MediaUploadResult {
    data class Success(
        val status: Int,
        val response: BridgeApiResponseDto,
    ) : MediaUploadResult

    data class Failure(val error: MediaLoadError) : MediaUploadResult
}

/**
 * Authenticated media transfer over the FFI `api.download` (43) / `api.upload` (42)
 * commands and the host sandbox handles (`AndroidHostServices`).
 *
 * Downloads stream into a host sandbox file (bytes never cross the FFI bridge),
 * are bounded by [maxDownloadBytes] and published into [cacheDir]. A small
 * in-memory [MediaLruCache] remembers recently loaded paths, and a published
 * file is served from [cacheDir] on later cold starts without another download,
 * located through a lazy hash index whether or not the caller supplies a
 * deterministic [contentType]. Identical concurrent loads of one path share a
 * single download; failures are not cached. Uploads accept only
 * local files inside [uploadRoots] (default: [cacheDir]) and reject paths that
 * escape them. The loader maps every [ApiOutcome] to a closed error and cancels
 * the active FFI request when its coroutine is cancelled.
 */
class AuthMediaLoader(
    private val cacheDir: File,
    private val sandbox: MediaSandbox = AndroidHostServicesSandbox,
    private val downloadCommand: suspend (BridgeApiDownloadRequestDto, Long) -> ApiOutcome,
    private val uploadCommand: suspend (BridgeApiUploadRequestDto, Long) -> ApiOutcome = { _, _ ->
        ApiOutcome.Unavailable
    },
    private val cancelCommand: (Long) -> Int = { FfiAbi.INVALID_ARGUMENT },
    private val nextRequestId: () -> Long,
    private val timeoutMs: Long = DEFAULT_DOWNLOAD_TIMEOUT_MS,
    private val maxDownloadBytes: Long = DEFAULT_MAX_DOWNLOAD_BYTES,
    private val maxUploadBytes: Long = DEFAULT_MAX_UPLOAD_BYTES,
    private val memoryCache: MediaLruCache<String, CachedMedia> = MediaLruCache(
        maxEntries = DEFAULT_MEMORY_ENTRIES,
        maxWeightBytes = DEFAULT_MEMORY_BYTES,
        weigh = { it.sizeBytes },
    ),
    private val prefix: String = "media",
    private val uploadRoots: List<File> = listOf(cacheDir),
) {
    private val activeRequests = ConcurrentHashMap.newKeySet<Long>()
    private val inFlightLoads = ConcurrentHashMap<String, CompletableDeferred<MediaLoadResult>>()
    private val diskIndexLock = Any()
    private var diskIndex: MutableMap<String, File>? = null

    fun cached(pathAndQuery: String): CachedMedia? {
        val cached = memoryCache.get(pathAndQuery) ?: return null
        if (!File(cached.path).isFile) {
            memoryCache.remove(pathAndQuery)
            return null
        }
        return cached
    }

    fun clearMemoryCache() {
        memoryCache.clear()
    }

    /**
     * A file published by an earlier process, found by the sha256 of its path
     * through a lazy index of `<64 hex>.<ext>` files in [cacheDir].
     */
    private fun diskCached(pathAndQuery: String, contentType: String?): CachedMedia? {
        val hash = MediaLogic.sha256Hex(pathAndQuery)
        var target: File? = null
        var sizeBytes = 0L
        synchronized(diskIndexLock) {
            val index = diskIndex ?: buildDiskIndex().also { diskIndex = it }
            val candidate = index[hash] ?: return null
            val length = candidate.length()
            if (!candidate.isFile || length <= 0L || length > maxDownloadBytes) {
                index.remove(hash)
                return null
            }
            target = candidate
            sizeBytes = length
        }
        val file = target ?: return null
        val match = CACHE_FILE_NAME.matchEntire(file.name) ?: return null
        val resolvedContentType = contentTypeForExtension(match.groupValues[2]) ?: contentType
        val uri = MediaLogic.toFileUri(file.path) ?: "file://${file.path}"
        return CachedMedia(
            key = pathAndQuery,
            path = file.path,
            uri = uri,
            sizeBytes = sizeBytes,
            contentType = resolvedContentType,
        )
    }

    /** Caller must hold [diskIndexLock]. */
    private fun buildDiskIndex(): MutableMap<String, File> {
        val index = HashMap<String, File>()
        for (file in cacheDir.listFiles().orEmpty()) {
            if (!file.isFile) continue
            val match = CACHE_FILE_NAME.matchEntire(file.name) ?: continue
            val length = file.length()
            if (length <= 0L || length > maxDownloadBytes) continue
            val hash = match.groupValues[1]
            val existing = index[hash]
            if (existing == null || file.lastModified() > existing.lastModified()) {
                index[hash] = file
            }
        }
        return index
    }

    private fun indexPublishedFile(file: File) {
        val match = CACHE_FILE_NAME.matchEntire(file.name) ?: return
        val hash = match.groupValues[1]
        synchronized(diskIndexLock) {
            diskIndex?.set(hash, file)
        }
    }

    /** Cancels one in-flight FFI transfer by request id. */
    fun cancel(requestId: Long): Int {
        activeRequests.remove(requestId)
        return cancelCommand(requestId)
    }

    suspend fun load(
        pathAndQuery: String,
        contentType: String? = null,
        fileName: String? = null,
        timeoutMs: Long = this.timeoutMs,
    ): MediaLoadResult {
        if (!FloraApiPath.isValid(pathAndQuery)) {
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.INVALID_REQUEST))
        }
        cached(pathAndQuery)?.let { hit ->
            return MediaLoadResult.Success(
                path = hit.path,
                uri = hit.uri,
                sizeBytes = hit.sizeBytes,
                contentType = hit.contentType,
                fromMemoryCache = true,
            )
        }
        diskCached(pathAndQuery, contentType)?.let { hit ->
            memoryCache.put(pathAndQuery, hit)
            return MediaLoadResult.Success(
                path = hit.path,
                uri = hit.uri,
                sizeBytes = hit.sizeBytes,
                contentType = hit.contentType,
                fromMemoryCache = false,
                fromDiskCache = true,
            )
        }

        val own = CompletableDeferred<MediaLoadResult>()
        val leader = inFlightLoads.putIfAbsent(pathAndQuery, own)
        if (leader != null) return leader.await()
        try {
            val result = download(pathAndQuery, contentType, fileName, timeoutMs)
            own.complete(result)
            return result
        } catch (error: CancellationException) {
            own.cancel(error)
            throw error
        } catch (error: Throwable) {
            own.completeExceptionally(error)
            throw error
        } finally {
            inFlightLoads.remove(pathAndQuery, own)
        }
    }

    private suspend fun download(
        pathAndQuery: String,
        contentType: String?,
        fileName: String?,
        timeoutMs: Long,
    ): MediaLoadResult {
        val requestId = nextRequestId()
        val sandboxName = MediaLogic.sandboxFileName(prefix, requestId, pathAndQuery)
        val handle = sandbox.register(sandboxName)
            ?: return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.SANDBOX_UNAVAILABLE))
        val sandboxFile = sandbox.resolve(handle)
            ?: run {
                sandbox.unregister(handle)
                return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.SANDBOX_UNAVAILABLE))
            }
        if (sandboxFile.exists()) sandboxFile.delete()

        val request = BridgeApiDownloadRequestDto(
            fileHandle = handle,
            metadata = BridgeApiTransferMetadataDto(
                contentLength = null,
                contentType = contentType,
                fileName = fileName,
            ),
            method = BridgeHttpMethod.GET,
            pathAndQuery = pathAndQuery,
            requestId = requestId,
        )

        activeRequests.add(requestId)
        val outcome = try {
            downloadCommand(request, timeoutMs)
        } catch (error: CancellationException) {
            runCatching { cancelCommand(requestId) }
            deleteQuietly(sandboxFile)
            sandbox.unregister(handle)
            throw error
        } catch (_: Exception) {
            deleteQuietly(sandboxFile)
            sandbox.unregister(handle)
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.IO))
        } finally {
            activeRequests.remove(requestId)
        }

        val result = when (outcome) {
            is ApiOutcome.Completed -> publishDownload(
                response = outcome.response,
                pathAndQuery = pathAndQuery,
                sandboxFile = sandboxFile,
                contentType = contentType,
            )
            is ApiOutcome.Rejected -> {
                deleteQuietly(sandboxFile)
                MediaLoadResult.Failure(mapRejection(outcome.errorCode))
            }
            ApiOutcome.Cancelled -> {
                deleteQuietly(sandboxFile)
                MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.CANCELLED))
            }
            ApiOutcome.Unavailable -> {
                deleteQuietly(sandboxFile)
                MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.UNAVAILABLE))
            }
            ApiOutcome.TimedOut -> {
                deleteQuietly(sandboxFile)
                MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.TIMEOUT))
            }
        }
        sandbox.unregister(handle)
        return result
    }

    suspend fun upload(
        localPath: String,
        pathAndQuery: String,
        contentType: String? = null,
        fileName: String? = null,
        method: BridgeHttpMethod = BridgeHttpMethod.POST,
        timeoutMs: Long = this.timeoutMs,
    ): MediaUploadResult {
        if (!FloraApiPath.isValid(pathAndQuery)) {
            return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.INVALID_REQUEST))
        }
        val source = MediaLogic.resolveConfinedPath(localPath, uploadRoots)
            ?: return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.INVALID_REQUEST))
        if (!source.isFile) {
            return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.FILE_MISSING))
        }
        val sizeBytes = source.length()
        if (sizeBytes <= 0L) {
            return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.EMPTY))
        }
        if (sizeBytes > maxUploadBytes) {
            return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.TOO_LARGE))
        }

        val requestId = nextRequestId()
        val sandboxName = MediaLogic.sandboxFileName("upload", requestId, pathAndQuery)
        val handle = sandbox.register(sandboxName)
            ?: return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.SANDBOX_UNAVAILABLE))
        val sandboxFile = sandbox.resolve(handle)
            ?: run {
                sandbox.unregister(handle)
                return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.SANDBOX_UNAVAILABLE))
            }
        try {
            copyFile(source, sandboxFile)
        } catch (_: IOException) {
            deleteQuietly(sandboxFile)
            sandbox.unregister(handle)
            return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.IO))
        }

        val request = BridgeApiUploadRequestDto(
            fileHandle = handle,
            metadata = BridgeApiTransferMetadataDto(
                contentLength = sizeBytes,
                contentType = contentType,
                fileName = fileName ?: source.name,
            ),
            method = method,
            pathAndQuery = pathAndQuery,
            requestId = requestId,
        )
        activeRequests.add(requestId)
        val outcome = try {
            uploadCommand(request, timeoutMs)
        } catch (error: CancellationException) {
            runCatching { cancelCommand(requestId) }
            deleteQuietly(sandboxFile)
            sandbox.unregister(handle)
            throw error
        } catch (_: Exception) {
            deleteQuietly(sandboxFile)
            sandbox.unregister(handle)
            return MediaUploadResult.Failure(MediaLoadError(MediaLoadErrorKind.IO))
        } finally {
            activeRequests.remove(requestId)
            deleteQuietly(sandboxFile)
            sandbox.unregister(handle)
        }

        return when (outcome) {
            is ApiOutcome.Completed -> {
                val response = outcome.response
                if (response.status in 200..299) {
                    MediaUploadResult.Success(response.status, response)
                } else {
                    MediaUploadResult.Failure(
                        MediaLoadError(MediaLoadErrorKind.HTTP, status = response.status),
                    )
                }
            }
            is ApiOutcome.Rejected -> MediaUploadResult.Failure(mapRejection(outcome.errorCode))
            ApiOutcome.Cancelled -> MediaUploadResult.Failure(
                MediaLoadError(MediaLoadErrorKind.CANCELLED),
            )
            ApiOutcome.Unavailable -> MediaUploadResult.Failure(
                MediaLoadError(MediaLoadErrorKind.UNAVAILABLE),
            )
            ApiOutcome.TimedOut -> MediaUploadResult.Failure(
                MediaLoadError(MediaLoadErrorKind.TIMEOUT),
            )
        }
    }

    private fun publishDownload(
        response: BridgeApiResponseDto,
        pathAndQuery: String,
        sandboxFile: File,
        contentType: String?,
    ): MediaLoadResult {
        if (response.status !in 200..299) {
            deleteQuietly(sandboxFile)
            return MediaLoadResult.Failure(
                MediaLoadError(MediaLoadErrorKind.HTTP, status = response.status),
            )
        }
        if (!sandboxFile.isFile) {
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.FILE_MISSING))
        }
        val sizeBytes = sandboxFile.length()
        if (sizeBytes <= 0L) {
            deleteQuietly(sandboxFile)
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.EMPTY))
        }
        if (sizeBytes > maxDownloadBytes) {
            deleteQuietly(sandboxFile)
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.TOO_LARGE))
        }
        if (!cacheDir.isDirectory && !cacheDir.mkdirs()) {
            deleteQuietly(sandboxFile)
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.IO))
        }
        val extension = extensionForContentType(contentType ?: response.headers.contentType)
        val target = File(cacheDir, MediaLogic.mediaCacheFileName(pathAndQuery, extension))
        val temp = try {
            File.createTempFile(target.name, ".tmp", cacheDir)
        } catch (_: IOException) {
            deleteQuietly(sandboxFile)
            return MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.IO))
        }
        return try {
            // Publish atomically: a crash mid-copy must not leave a partial cache file
            // that a later cold start would serve as a complete image.
            copyFile(sandboxFile, temp)
            if (target.exists()) target.delete()
            if (!temp.renameTo(target)) {
                throw IOException("cannot publish media cache file")
            }
            deleteQuietly(sandboxFile)
            indexPublishedFile(target)
            val uri = MediaLogic.toFileUri(target.path) ?: "file://${target.path}"
            val cached = CachedMedia(
                key = pathAndQuery,
                path = target.path,
                uri = uri,
                sizeBytes = sizeBytes,
                contentType = contentType ?: response.headers.contentType,
            )
            memoryCache.put(pathAndQuery, cached)
            MediaLoadResult.Success(
                path = target.path,
                uri = uri,
                sizeBytes = sizeBytes,
                contentType = cached.contentType,
                fromMemoryCache = false,
            )
        } catch (_: IOException) {
            deleteQuietly(temp)
            deleteQuietly(sandboxFile)
            MediaLoadResult.Failure(MediaLoadError(MediaLoadErrorKind.IO))
        }
    }

    private fun mapRejection(errorCode: Int?): MediaLoadError = when (errorCode) {
        FfiAbi.PAYLOAD_TOO_LARGE -> MediaLoadError(MediaLoadErrorKind.OVERSIZED, errorCode = errorCode)
        FfiAbi.HOST_ERROR -> MediaLoadError(MediaLoadErrorKind.NETWORK, errorCode = errorCode)
        else -> MediaLoadError(MediaLoadErrorKind.REJECTED, errorCode = errorCode)
    }

    private fun contentTypeForExtension(extension: String): String? = when (extension) {
        "jpg" -> "image/jpeg"
        "png" -> "image/png"
        "webp" -> "image/webp"
        "fri" -> "image/x-flora-frc-i"
        "mp4" -> "video/mp4"
        "mov" -> "video/quicktime"
        "webm" -> "video/webm"
        "m4a" -> "audio/mp4"
        "mp3" -> "audio/mpeg"
        "json" -> "application/json"
        else -> null
    }

    private fun extensionForContentType(contentType: String?): String {
        val normalized = MediaLogic.normalizeMimeType(contentType) ?: return "bin"
        return when (normalized) {
            "image/jpeg" -> "jpg"
            "image/png" -> "png"
            "image/webp" -> "webp"
            "image/x-frc-i", "image/frc-i", "image/x-flora-frc-i" -> "fri"
            "video/mp4" -> "mp4"
            "video/quicktime" -> "mov"
            "video/webm" -> "webm"
            "audio/mp4" -> "m4a"
            "audio/mpeg" -> "mp3"
            "application/json" -> "json"
            else -> "bin"
        }
    }

    private fun copyFile(source: File, target: File) {
        target.parentFile?.mkdirs()
        source.inputStream().use { input ->
            FileOutputStream(target).use { output ->
                input.copyTo(output, BUFFER_BYTES)
            }
        }
    }

    private fun deleteQuietly(file: File) {
        runCatching { if (file.exists()) file.delete() }
    }

    companion object {
        const val DEFAULT_DOWNLOAD_TIMEOUT_MS = 60_000L
        const val DEFAULT_MAX_DOWNLOAD_BYTES = 128L * 1024L * 1024L
        const val DEFAULT_MAX_UPLOAD_BYTES = MediaLogic.MAX_POST_VIDEO_BYTES
        const val DEFAULT_MEMORY_ENTRIES = 64
        const val DEFAULT_MEMORY_BYTES = 64L * 1024L * 1024L
        private const val BUFFER_BYTES = 64 * 1024
        private val CACHE_FILE_NAME = Regex("^([0-9a-f]{64})\\.([a-z0-9]+)$")

        fun fromFfiClient(
            cacheDir: File,
            ffiClient: FfiClient,
            timeoutMs: Long = DEFAULT_DOWNLOAD_TIMEOUT_MS,
        ): AuthMediaLoader = AuthMediaLoader(
            cacheDir = cacheDir,
            downloadCommand = { request, timeout -> ffiClient.apiDownload(request, timeout) },
            uploadCommand = { request, timeout -> ffiClient.apiUpload(request, timeout) },
            cancelCommand = { requestId -> ffiClient.cancel(requestId) },
            nextRequestId = { ffiClient.nextRequestId() },
            timeoutMs = timeoutMs,
        )
    }
}
