package social.flora.platform.system.scroll

import kotlin.math.abs
import kotlin.math.sign

/**
 * P5-6 decision on `apps/mobile/modules/flora_scroll_fling`:
 * **not ported as a scroll workaround; Compose uses the native fling.**
 *
 * The RN module is a React Native/Fabric workaround, not product motion: it
 * reflects into `ReactScrollView`'s private `OverScroller`, wraps
 * `Window.Callback` to guard drawer edge swipes, and re-issues flings killed by
 * Fabric commits (opening/closing a menu collapses FlashList content and aborts
 * the scroller). Compose `LazyColumn`/`Modifier.verticalScroll` own their
 * platform `OverScroller` and have no Fabric commit step between input and
 * draw, so no custom `NestedScrollConnection`/`FlingBehavior`/reflection guard
 * is installed (`documents/plan/android_kotlin_migration.md` §3.5).
 *
 * The module constants and velocity/edge predicates stay ported below as a
 * testable record of the RN behaviour for the D8 motion decision. The D8
 * reference clips (`artifacts/visual_parity/motion/`) contain no vertical
 * scroll-fling recording; `settings_pager` covers pager snap, which is handled
 * by the Compose pager/snap code, not by this module.
 */
object ScrollFlingPolicy {
    const val MONITOR_MAX_FRAMES = 1800
    const val MONITOR_STILL_FRAMES = 2
    const val ENSURE_MAX_REFLINGS = 3
    const val RECOVER_TRY_FRAMES = 8
    const val MONITOR_HEARTBEAT_FRESH_MS = 600L
    const val MIN_RESUME_VELOCITY_PX = 60f
    const val MAX_PLAUSIBLE_VELOCITY_PX = 100_000f

    fun isPlausibleVelocity(velocityPx: Float): Boolean =
        velocityPx.isFinite() && abs(velocityPx) <= MAX_PLAUSIBLE_VELOCITY_PX

    fun isFreshHeartbeat(lastHeartbeatMs: Long, nowMs: Long): Boolean =
        nowMs - lastHeartbeatMs < MONITOR_HEARTBEAT_FRESH_MS

    /** Edge fling guard candidate (`maybeStartGuardSession`). */
    fun edgeFlingShouldEngage(
        rawX: Float,
        rawY: Float,
        viewLeft: Float,
        viewTop: Float,
        viewHeight: Float,
        edgeWidthPx: Float,
        finished: Boolean,
        direction: Float,
        velocityPx: Float,
    ): Boolean {
        if (finished) return false
        if (rawX < viewLeft || rawX > viewLeft + edgeWidthPx) return false
        if (rawY < viewTop || rawY > viewTop + viewHeight) return false
        if (direction == 0f) return false
        if (!velocityPx.isFinite() || abs(velocityPx) < 1f) return false
        if (abs(velocityPx) > MAX_PLAUSIBLE_VELOCITY_PX) return false
        return true
    }

    /** `atContentEdge`: at the top for negative velocity, bottom for positive. */
    fun atContentEdge(
        scrollY: Int,
        contentHeight: Int,
        viewportHeight: Int,
        velocityY: Float,
    ): Boolean {
        val maxY = (contentHeight - viewportHeight).coerceAtLeast(0)
        val y = scrollY.coerceIn(0, maxY)
        return (velocityY < 0f && y <= 1) || (velocityY > 0f && y >= maxY - 1)
    }

    /**
     * `monitorResumeVelocityPx`: `|v|` from the live scroller survives the abort;
     * the direction comes from observed motion and the fallback is the JS
     * estimate. `null` when there is nothing worth resuming.
     */
    fun coastResumeVelocityPx(
        observedMagnitudePx: Float?,
        lastDirection: Int,
        fallbackVelocityDp: Double,
        density: Float,
    ): Float? {
        val fallbackPx = (fallbackVelocityDp * density).toFloat()
        val magnitude = observedMagnitudePx
        if (magnitude == null || !magnitude.isFinite() || magnitude > MAX_PLAUSIBLE_VELOCITY_PX) {
            return if (abs(fallbackPx) >= MIN_RESUME_VELOCITY_PX) fallbackPx else null
        }
        if (magnitude < MIN_RESUME_VELOCITY_PX) return null
        val direction = when {
            lastDirection != 0 -> lastDirection.toFloat()
            else -> sign(fallbackPx)
        }
        if (direction == 0f) return null
        return direction * magnitude
    }

    /** `resolveResumeVelocityPx` for the manual cancel+resume helper. */
    fun manualResumeVelocityPx(
        observedMagnitudePx: Float?,
        fallbackVelocityDp: Double,
        density: Float,
    ): Float {
        val fallbackPx = (fallbackVelocityDp * density).toFloat()
        val magnitude = observedMagnitudePx
        if (magnitude == null || !magnitude.isFinite() || magnitude < 1f ||
            magnitude > MAX_PLAUSIBLE_VELOCITY_PX
        ) {
            return fallbackPx
        }
        val direction = if (fallbackPx != 0f) sign(fallbackPx) else 1f
        return direction * magnitude
    }

    /** `died` condition of the coast monitor when the scroller is observable. */
    fun coastDied(
        finished: Boolean?,
        wasRunning: Boolean,
        firstFrame: Boolean,
        fingerCaughtFling: Boolean,
    ): Boolean = finished == true &&
        (wasRunning || (firstFrame && !fingerCaughtFling))

    fun nextStillFrames(previous: Int, moved: Boolean): Int =
        if (moved) 0 else previous + 1

    fun shouldDeclareDeathWithoutScroller(stillFrames: Int): Boolean =
        stillFrames >= MONITOR_STILL_FRAMES
}
