package social.flora.mobile.app

import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.graphics.Bitmap
import android.os.SystemClock
import android.util.Log
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import social.flora.design.FloraEasing
import social.flora.platform.system.theme.CrossfadePhase
import social.flora.platform.system.theme.FreezeDecision
import social.flora.platform.system.theme.ThemeCrossfadeCoalescer
import social.flora.platform.system.theme.ThemeCrossfadeLogic
import social.flora.platform.system.theme.ThemeCrossfadeNative
import social.flora.platform.system.theme.ThemeCrossfadeTimeline

private const val TAG = "FloraThemeCrossfade"

/**
 * Compose port of the `flora_theme_crossfade` module:
 * freeze (PixelCopy snapshot covers the screen) → palette changes under it →
 * `reveal(240 ms)` fades the snapshot with the symmetric
 * `cubic-bezier(0.36, 0, 0.64, 1)` curve. The [ThemeCrossfadeLogic] state
 * machine carries the module semantics (generation, reuse, watchdog 1500 ms,
 * 120 ms frame settle timeout, reduce-motion decline); [Animatable] drives the
 * overlay alpha with the same curve. Fixtures never start a crossfade so
 * conformance captures stay deterministic.
 */
class FloraThemeCrossfadeController(
    private val enabled: Boolean,
    private val scope: CoroutineScope,
    private val activityProvider: () -> Activity?,
    private val reduceMotionProvider: () -> Boolean,
) {
    private val logic = ThemeCrossfadeLogic()
    private val coalescer = ThemeCrossfadeCoalescer()
    private val alpha = Animatable(1f)

    var overlayBitmap by mutableStateOf<Bitmap?>(null)
        private set

    val overlayAlpha: Float
        get() = alpha.value

    private var watchdogJob: Job? = null
    private var revealJob: Job? = null
    private var pendingReveal = false

    /**
     * Freezes the current screen, applies [apply] under the snapshot and
     * schedules the reveal after the new palette commit. Mirrors
     * `createFloraThemeTransition`: selections while the snapshot is being
     * taken are coalesced (the pending apply reads the latest choice), and a
     * covering snapshot is dropped when the palette did not change.
     */
    fun transition(apply: () -> Boolean) {
        if (!enabled || reduceMotionProvider()) {
            apply()
            return
        }
        val activity = activityProvider() ?: run {
            apply()
            return
        }
        val content = ThemeCrossfadeNative.contentRoot(activity) ?: run {
            apply()
            return
        }
        if (!coalescer.tryBegin()) return
        when (val decision = logic.requestFreeze(
            nowMs = SystemClock.uptimeMillis(),
            canCapture = true,
            reduceMotion = false,
        )) {
            FreezeDecision.Decline -> {
                coalescer.finish(covering = false, changed = false)
                apply()
            }

            is FreezeDecision.Reuse -> {
                coalescer.finish(covering = false, changed = false)
                armWatchdog()
                val changed = apply()
                if (changed) pendingReveal = true else reveal(0)
            }

            is FreezeDecision.Capture -> {
                revealJob?.cancel()
                revealJob = null
                watchdogJob?.cancel()
                watchdogJob = null
                val session = decision.session
                ThemeCrossfadeNative.capture(activity, content) { bitmap ->
                    if (!logic.isCurrent(session)) {
                        coalescer.finish(covering = false, changed = false)
                        return@capture
                    }
                    val covering = logic.onCaptureResult(
                        session = session,
                        success = bitmap != null,
                        nowMs = SystemClock.uptimeMillis(),
                    )
                    if (!covering) {
                        overlayBitmap = null
                        coalescer.finish(covering = false, changed = apply())
                        return@capture
                    }
                    Log.i(TAG, "covered ${bitmap?.width}x${bitmap?.height}")
                    overlayBitmap = bitmap
                    scope.launch(start = CoroutineStart.UNDISPATCHED) { alpha.snapTo(1f) }
                    armWatchdog()
                    val changed = apply()
                    val drop = coalescer.finish(covering = true, changed = changed)
                    if (drop) {
                        reveal(0)
                    } else if (changed) {
                        pendingReveal = true
                    }
                }
            }
        }
    }

    /** Called after the new palette committed to the composition. */
    fun onThemeCommitted() {
        if (!pendingReveal) return
        pendingReveal = false
        reveal(ThemeCrossfadeTimeline.CROSSFADE_MS)
    }

    fun reveal(durationMs: Int) {
        val session = logic.requestReveal(SystemClock.uptimeMillis(), durationMs) ?: return
        watchdogJob?.cancel()
        watchdogJob = null
        revealJob?.cancel()
        revealJob = scope.launch {
            // Wait for the first frame with the new palette under the snapshot
            // (bounded by the 120 ms settle timeout of the RN module).
            withTimeoutOrNull(ThemeCrossfadeTimeline.SETTLE_TIMEOUT_MS) {
                withFrameNanos { }
            }
            if (!logic.isCurrent(session)) return@launch
            val removed = logic.onContentFrame(SystemClock.uptimeMillis())
            if (removed) {
                clearOverlay()
                return@launch
            }
            if (durationMs <= 0) {
                if (logic.completeFade(session)) clearOverlay()
                return@launch
            }
            Log.i(TAG, "reveal fade ${durationMs}ms")
            alpha.animateTo(
                targetValue = 0f,
                animationSpec = tween(
                    durationMillis = durationMs,
                    easing = FloraEasing.Close,
                ),
            )
            if (logic.completeFade(session)) clearOverlay()
        }
    }

    fun cancel() {
        logic.cancel()
        coalescer.reset()
        pendingReveal = false
        watchdogJob?.cancel()
        watchdogJob = null
        revealJob?.cancel()
        revealJob = null
        clearOverlay()
    }

    private fun armWatchdog() {
        watchdogJob?.cancel()
        val remaining = logic.watchdogRemainingMs(SystemClock.uptimeMillis()) ?: return
        watchdogJob = scope.launch {
            delay(remaining)
            if (logic.phase == CrossfadePhase.COVERING) {
                Log.w(TAG, "reveal was not requested in ${ThemeCrossfadeTimeline.WATCHDOG_MS}ms; dropping the snapshot")
                reveal(0)
            }
        }
    }

    private fun clearOverlay() {
        overlayBitmap = null
    }
}

@Composable
fun rememberFloraThemeCrossfade(enabled: Boolean): FloraThemeCrossfadeController {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    return remember(enabled, scope, context) {
        FloraThemeCrossfadeController(
            enabled = enabled,
            scope = scope,
            activityProvider = { context.findActivity() },
            reduceMotionProvider = { ThemeCrossfadeNative.isReduceMotionEnabled(context) },
        )
    }
}

val LocalFloraThemeCrossfade = staticCompositionLocalOf<FloraThemeCrossfadeController?> { null }

/** Last-child overlay of the root box; does not intercept touches. */
@Composable
fun FloraThemeCrossfadeOverlay(
    controller: FloraThemeCrossfadeController,
    modifier: Modifier = Modifier,
) {
    val bitmap = controller.overlayBitmap ?: return
    val image = remember(bitmap) { bitmap.asImageBitmap() }
    Image(
        bitmap = image,
        contentDescription = null,
        modifier = modifier.graphicsLayer { alpha = controller.overlayAlpha.coerceIn(0f, 1f) },
    )
}

private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}
