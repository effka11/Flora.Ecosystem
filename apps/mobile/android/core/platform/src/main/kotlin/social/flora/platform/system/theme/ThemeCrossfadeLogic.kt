package social.flora.platform.system.theme

import kotlin.math.abs

/**
 * Symmetric cubic-bezier evaluation matching Android `PathInterpolator`
 * (`cubic-bezier(x1, y1, x2, y2)`). Pure JVM so the theme crossfade curve is
 * testable without Compose.
 */
class CubicBezierEasing(
    val x1: Float,
    val y1: Float,
    val x2: Float,
    val y2: Float,
) {
    private val cx: Float = 3f * x1
    private val bx: Float = 3f * (x2 - x1) - cx
    private val ax: Float = 1f - cx - bx
    private val cy: Float = 3f * y1
    private val by: Float = 3f * (y2 - y1) - cy
    private val ay: Float = 1f - cy - by

    fun transform(fraction: Float): Float {
        val x = fraction.coerceIn(0f, 1f)
        if (x <= 0f) return 0f
        if (x >= 1f) return 1f
        return sampleY(solveTForX(x))
    }

    private fun sampleX(t: Float): Float = ((ax * t + bx) * t + cx) * t

    private fun sampleY(t: Float): Float = ((ay * t + by) * t + cy) * t

    private fun sampleDx(t: Float): Float = (3f * ax * t + 2f * bx) * t + cx

    private fun solveTForX(x: Float): Float {
        var t = x
        repeat(8) {
            val dx = sampleDx(t)
            if (abs(dx) >= 1e-6f) {
                val error = sampleX(t) - x
                if (abs(error) < 1e-7f) return t
                t -= error / dx
            }
        }
        // Bisection fallback: x1/x2 in [0, 1] keeps x(t) monotonic.
        var low = 0f
        var high = 1f
        t = x
        repeat(24) {
            val current = sampleX(t)
            if (abs(current - x) < 1e-6f) return t
            if (current < x) low = t else high = t
            t = (low + high) / 2f
        }
        return t
    }
}

/**
 * Theme crossfade timeline constants and curve, ported from
 * `FloraThemeCrossfadeModule.kt` + `flora_theme_crossfade.ts` (D8):
 * 240 ms symmetric `PathInterpolator(0.36, 0, 0.64, 1)`, watchdog 1500 ms,
 * frame settle timeout 120 ms.
 */
object ThemeCrossfadeTimeline {
    const val CROSSFADE_MS = 240
    const val WATCHDOG_MS = 1500L
    const val SETTLE_TIMEOUT_MS = 120L
    const val OVERLAY_Z = 1_000_000f

    val REVEAL_BEZIER = CubicBezierEasing(0.36f, 0f, 0.64f, 1f)

    /** Eased fade progress for elapsed time (0 at start, 1 at end). */
    fun progressAt(elapsedMs: Long, durationMs: Int): Float {
        if (durationMs <= 0) return 1f
        if (elapsedMs <= 0L) return 0f
        if (elapsedMs >= durationMs) return 1f
        val fraction = elapsedMs.toFloat() / durationMs.toFloat()
        return REVEAL_BEZIER.transform(fraction)
    }

    /** Overlay alpha fading 1 → 0 with the reveal curve. */
    fun overlayAlphaAt(elapsedMs: Long, durationMs: Int): Float =
        if (durationMs <= 0) 0f else 1f - progressAt(elapsedMs, durationMs)
}

enum class CrossfadePhase { IDLE, COVERING, FADING }

sealed interface FreezeDecision {
    /** No snapshot: caller switches the theme immediately. */
    data object Decline : FreezeDecision

    /** Take a new snapshot for [session]; generation invalidates stale frames. */
    data class Capture(val session: Int) : FreezeDecision

    /** A covering snapshot already covers the screen: reuse it. */
    data class Reuse(val session: Int) : FreezeDecision
}

/**
 * State machine of `FloraThemeCrossfadeModule.kt`:
 * IDLE → COVERING (opaque snapshot, waiting for reveal) → FADING → IDLE.
 *
 * The module captured the Android window with PixelCopy; in Compose the same
 * lifecycle is driven by [ThemeCrossfadeNative] + the app overlay controller.
 * All timestamps are uptime milliseconds supplied by the caller, so the
 * timeline, watchdog, settle timeout and interruptions are JVM-testable.
 */
class ThemeCrossfadeLogic(
    private val watchdogMs: Long = ThemeCrossfadeTimeline.WATCHDOG_MS,
    private val settleTimeoutMs: Long = ThemeCrossfadeTimeline.SETTLE_TIMEOUT_MS,
) {
    var phase: CrossfadePhase = CrossfadePhase.IDLE
        private set

    var overlayPresent: Boolean = false
        private set

    var generation: Int = 0
        private set

    private var watchdogDeadlineMs: Long? = null
    private var settleDeadlineMs: Long? = null
    private var awaitDurationMs: Int = 0
    private var fadeStartMs: Long? = null
    private var fadeDurationMs: Int = 0

    fun requestFreeze(nowMs: Long, canCapture: Boolean, reduceMotion: Boolean): FreezeDecision {
        if (!canCapture || reduceMotion) return FreezeDecision.Decline
        if (phase == CrossfadePhase.COVERING && overlayPresent) {
            armWatchdog(nowMs)
            return FreezeDecision.Reuse(generation)
        }
        val session = ++generation
        watchdogDeadlineMs = null
        settleDeadlineMs = null
        awaitDurationMs = 0
        fadeStartMs = null
        fadeDurationMs = 0
        return FreezeDecision.Capture(session)
    }

    /** Completes the asynchronous snapshot; false when stale or failed. */
    fun onCaptureResult(session: Int, success: Boolean, nowMs: Long): Boolean {
        if (session != generation) return false
        if (!success) {
            resetOverlay()
            return false
        }
        overlayPresent = true
        phase = CrossfadePhase.COVERING
        armWatchdog(nowMs)
        return true
    }

    /**
     * `reveal(durationMs)` while COVERING. Returns the session that owns the
     * fade, or `null` when there is nothing covering / already fading.
     */
    fun requestReveal(nowMs: Long, durationMs: Int): Int? {
        if (!overlayPresent || phase != CrossfadePhase.COVERING) return null
        phase = CrossfadePhase.FADING
        watchdogDeadlineMs = null
        awaitDurationMs = durationMs.coerceAtLeast(0)
        settleDeadlineMs = nowMs + settleTimeoutMs
        fadeStartMs = null
        fadeDurationMs = 0
        return generation
    }

    /**
     * The new palette's content frame drew (or the 120 ms settle timeout
     * elapsed). Starts the fade, or finishes immediately for `durationMs <= 0`.
     * Returns true when the overlay was removed.
     */
    fun onContentFrame(nowMs: Long): Boolean {
        if (phase != CrossfadePhase.FADING) return false
        if (fadeStartMs != null) return false
        settleDeadlineMs = null
        if (awaitDurationMs <= 0) {
            resetOverlay()
            return true
        }
        fadeStartMs = nowMs
        fadeDurationMs = awaitDurationMs
        return false
    }

    /** Completes the fade animation for [session]. */
    fun completeFade(session: Int): Boolean {
        if (session != generation || phase != CrossfadePhase.FADING) return false
        resetOverlay()
        return true
    }

    fun cancel() {
        generation++
        resetOverlay()
    }

    /**
     * Advances watchdog / settle-timeout deadlines. Returns true when the
     * state changed (watchdog fired or settle timeout started the fade).
     */
    fun tick(nowMs: Long): Boolean {
        var changed = false
        if (phase == CrossfadePhase.COVERING) {
            val deadline = watchdogDeadlineMs
            if (deadline != null && nowMs >= deadline) {
                if (requestReveal(nowMs, 0) != null) changed = true
            }
        }
        if (phase == CrossfadePhase.FADING) {
            val settle = settleDeadlineMs
            if (settle != null && nowMs >= settle) {
                if (onContentFrame(nowMs)) changed = true else changed = true
            }
            val start = fadeStartMs
            if (start != null && fadeDurationMs > 0 && nowMs >= start + fadeDurationMs) {
                resetOverlay()
                changed = true
            }
        }
        return changed
    }

    fun alphaAt(nowMs: Long): Float {
        if (!overlayPresent) return 0f
        return when (phase) {
            CrossfadePhase.COVERING -> 1f
            CrossfadePhase.FADING -> {
                val start = fadeStartMs ?: return 1f
                if (fadeDurationMs <= 0) return 0f
                ThemeCrossfadeTimeline.overlayAlphaAt(
                    (nowMs - start).coerceAtLeast(0L),
                    fadeDurationMs,
                )
            }

            CrossfadePhase.IDLE -> 0f
        }
    }

    fun watchdogRemainingMs(nowMs: Long): Long? =
        watchdogDeadlineMs?.let { (it - nowMs).coerceAtLeast(0L) }

    fun settleRemainingMs(nowMs: Long): Long? =
        settleDeadlineMs?.let { (it - nowMs).coerceAtLeast(0L) }

    fun isCurrent(session: Int): Boolean = session == generation

    private fun armWatchdog(nowMs: Long) {
        watchdogDeadlineMs = nowMs + watchdogMs
    }

    private fun resetOverlay() {
        phase = CrossfadePhase.IDLE
        overlayPresent = false
        watchdogDeadlineMs = null
        settleDeadlineMs = null
        awaitDurationMs = 0
        fadeStartMs = null
        fadeDurationMs = 0
    }
}

/**
 * Port of `createFloraThemeTransition` coalescing: while a snapshot is being
 * taken, further selections are dropped — the single pending `apply` reads the
 * latest store choice. A covering snapshot is dropped when the applied palette
 * did not actually change.
 */
class ThemeCrossfadeCoalescer {
    var isFreezing: Boolean = false
        private set

    fun tryBegin(): Boolean {
        if (isFreezing) return false
        isFreezing = true
        return true
    }

    /** Returns true when the caller must drop the covering snapshot. */
    fun finish(covering: Boolean, changed: Boolean): Boolean {
        isFreezing = false
        return covering && !changed
    }

    fun reset() {
        isFreezing = false
    }
}

/** `use_flora_reduce_motion.ts` + module `isReduceMotionEnabled` policy. */
object ReduceMotionPolicy {
    fun parseAnimationScale(raw: String?): Float? {
        val normalized = raw?.trim()?.replace(',', '.') ?: return null
        return normalized.toFloatOrNull()
    }

    /** Mirrors `FloraThemeCrossfadeModule.isReduceMotionEnabled`. */
    fun isReduceMotionEnabled(animationScaleRaw: String?, animatorsEnabled: Boolean?): Boolean {
        if (animatorsEnabled == false) return true
        return parseAnimationScale(animationScaleRaw) == 0f
    }

    /** `use_flora_reduce_motion.ts`: enabled or not yet known skips motion. */
    fun shouldSkipFloraMotion(reduceMotion: Boolean?): Boolean = reduceMotion != false
}
