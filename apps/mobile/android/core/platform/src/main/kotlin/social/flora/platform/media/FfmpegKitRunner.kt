package social.flora.platform.media

import com.arthenica.ffmpegkit.FFmpegKit
import com.arthenica.ffmpegkit.FFmpegSession
import com.arthenica.ffmpegkit.FFmpegSessionCompleteCallback
import com.arthenica.ffmpegkit.ReturnCode
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext

data class FfmpegExecutionResult(
    val available: Boolean,
    val success: Boolean,
    val returnCode: Int?,
    val logs: String,
    val timedOut: Boolean,
    val cancelled: Boolean,
) {
    fun unavailable(): Boolean = !available

    companion object {
        fun unavailableResult(): FfmpegExecutionResult = FfmpegExecutionResult(
            available = false,
            success = false,
            returnCode = null,
            logs = "",
            timedOut = false,
            cancelled = false,
        )
    }
}

interface FfmpegRunner {
    fun isAvailable(): Boolean

    suspend fun execute(command: String, timeoutMs: Long): FfmpegExecutionResult
}

/**
 * Runs `ffmpeg-kit-full-gpl` (the local AAR bundled with `:app`) asynchronously
 * with timeout and coroutine-cancellation. The AAR classes are a compileOnly
 * dependency of `:core:platform`; presence is probed at runtime so a host
 * without the AAR degrades to [FfmpegExecutionResult.available] = false.
 */
object FfmpegKitRunner : FfmpegRunner {
    private val classesPresent: Boolean = try {
        Class.forName("com.arthenica.ffmpegkit.FFmpegKit")
        Class.forName("com.arthenica.ffmpegkit.FFmpegSession")
        Class.forName("com.arthenica.ffmpegkit.FFmpegSessionCompleteCallback")
        Class.forName("com.arthenica.ffmpegkit.ReturnCode")
        true
    } catch (_: Throwable) {
        false
    }

    override fun isAvailable(): Boolean = classesPresent

    override suspend fun execute(
        command: String,
        timeoutMs: Long,
    ): FfmpegExecutionResult = withContext(Dispatchers.IO) {
        if (!classesPresent) return@withContext FfmpegExecutionResult.unavailableResult()
        try {
            executeDirect(command, timeoutMs)
        } catch (error: CancellationException) {
            throw error
        } catch (_: Throwable) {
            FfmpegExecutionResult.unavailableResult()
        }
    }

    private suspend fun executeDirect(
        command: String,
        timeoutMs: Long,
    ): FfmpegExecutionResult {
        val latch = CountDownLatch(1)
        val callback = FFmpegSessionCompleteCallback { latch.countDown() }
        val session: FFmpegSession = FFmpegKit.executeAsync(command, callback)
        val deadline = System.nanoTime() + timeoutMs.coerceAtLeast(1L) * 1_000_000L
        while (!latch.await(50, TimeUnit.MILLISECONDS)) {
            if (!currentCoroutineContext().isActive) {
                runCatching { session.cancel() }
                runCatching { FFmpegKit.cancel(session.sessionId) }
                return FfmpegExecutionResult(
                    available = true,
                    success = false,
                    returnCode = session.returnCode?.value,
                    logs = session.allLogsAsString ?: "",
                    timedOut = false,
                    cancelled = true,
                )
            }
            if (System.nanoTime() >= deadline) {
                runCatching { session.cancel() }
                runCatching { FFmpegKit.cancel(session.sessionId) }
                return FfmpegExecutionResult(
                    available = true,
                    success = false,
                    returnCode = session.returnCode?.value,
                    logs = session.allLogsAsString ?: "",
                    timedOut = true,
                    cancelled = false,
                )
            }
        }
        val returnCode = session.returnCode
        return FfmpegExecutionResult(
            available = true,
            success = ReturnCode.isSuccess(returnCode),
            returnCode = returnCode?.value,
            logs = session.allLogsAsString ?: "",
            timedOut = false,
            cancelled = ReturnCode.isCancel(returnCode),
        )
    }
}
