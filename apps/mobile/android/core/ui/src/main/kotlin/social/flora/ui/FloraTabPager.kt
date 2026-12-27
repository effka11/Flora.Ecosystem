package social.flora.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.FloraPagerSnap
import social.flora.design.FloraSettle

/**
 * Pure motion math of the RN tab pager (`lib/use_tab_pager.ts`,
 * `components/chrome/tab_pager.tsx`): pan thresholds, drag offset, snap via
 * [FloraPagerSnap] (220 dp/s), settle via [FloraSettle] (150..450 ms, Open
 * easing), chip strip follow interpolation and free-strip decay threshold.
 * RN gesture constants are points (dp); Compose pointers report px, so call
 * sites scale thresholds/velocities by density.
 */
object FloraTabPagerMotion {
    /** RN `PAGER_AXIS_PX`: horizontal pager activation slop. */
    const val PAGER_AXIS_DP: Float = 10f

    /** RN `PAGER_AXIS_PX * 2`: pager vertical fail slop. */
    const val PAGER_FAIL_Y_DP: Float = 20f

    /** RN `CHIP_PAN_AXIS_PX`: chip strip activation and vertical fail slop. */
    const val CHIP_PAN_AXIS_DP: Float = 24f

    enum class PanDecision {
        PENDING,
        ACTIVE,
        FAILED,
    }

    data class PagerTarget(
        val offset: Float,
        val index: Int,
    )

    fun dpToPx(dp: Float, density: Float): Float = dp * scale(density)

    fun panDecision(
        translationX: Float,
        translationY: Float,
        activeOffsetPx: Float,
        failOffsetPx: Float,
    ): PanDecision = when {
        abs(translationY) >= failOffsetPx -> PanDecision.FAILED
        abs(translationX) >= activeOffsetPx -> PanDecision.ACTIVE
        else -> PanDecision.PENDING
    }

    /** RN pan update: offset grows when the finger moves left (`translationX < 0`). */
    fun dragOffset(
        dragStartOffset: Float,
        fingerTranslationX: Float,
        maxOffset: Float,
    ): Float = (dragStartOffset - fingerTranslationX).coerceIn(0f, max(maxOffset, 0f))

    /** RN `tabProgress = scrollX / pageWidth`. */
    fun progress(offsetPx: Float, pageWidthPx: Float): Float =
        if (pageWidthPx > 0f) offsetPx / pageWidthPx else 0f

    fun maxOffset(pageWidthPx: Float, pageCount: Int): Float =
        max(0f, pageWidthPx * (pageCount - 1).coerceAtLeast(0))

    /**
     * RN `snapPagerOffset(offset, width, count, velocity)`:
     * offsets/width/velocity are converted to RN points before calling
     * [FloraPagerSnap] so `PAGER_SNAP_VX` keeps its dp-per-second meaning.
     */
    fun target(
        offsetX: Float,
        pageWidth: Float,
        pageCount: Int,
        fingerVelocityPxPerSec: Float,
        density: Float,
    ): PagerTarget {
        if (pageWidth <= 0f || pageCount <= 0) return PagerTarget(0f, 0)
        val ratio = scale(density)
        val offsetDp = offsetX / ratio
        val widthDp = pageWidth / ratio
        val velocityDp = fingerVelocityPxPerSec / ratio
        val snappedDp = FloraPagerSnap.snapPagerOffset(offsetDp, widthDp, pageCount, velocityDp)
        val index = if (widthDp <= 0f) {
            0
        } else {
            (snappedDp / widthDp).roundToInt().coerceIn(0, pageCount - 1)
        }
        return PagerTarget(offset = index * pageWidth, index = index)
    }

    /**
     * RN `settleEnergetic(scrollX, target, width, 1, velocityX, OPEN_MS, Open)`.
     * Compose distances are px, so the settle min-velocity scales with density.
     */
    fun settleDurationMs(
        offsetPx: Float,
        targetPx: Float,
        pageWidthPx: Float,
        velocityPxPerSec: Float,
        density: Float,
    ): Int? = FloraSettle.durationMs(
        distance = abs(targetPx - offsetPx),
        fullSpan = pageWidthPx,
        pxPerUnit = 1f,
        velocityPxPerSec = velocityPxPerSec,
        fullSpanMs = FloraMotion.OPEN_MS,
        minMs = FloraMotion.SETTLE_MIN_MS,
        maxMs = FloraMotion.SETTLE_MAX_MS,
        minVelocity = FloraMotion.SETTLE_MIN_VELOCITY_PX_PER_SEC * scale(density),
    )

    /** RN follow mode: interpolate chip strip offset from the pager offset. */
    fun followStripOffset(
        scrollXPx: Float,
        pageWidthPx: Float,
        typicalOffsets: List<Float>,
    ): Float {
        if (pageWidthPx <= 0f || typicalOffsets.isEmpty()) return 0f
        if (typicalOffsets.size == 1) return typicalOffsets[0]
        val maxIndex = typicalOffsets.lastIndex
        val position = (scrollXPx / pageWidthPx).coerceIn(0f, maxIndex.toFloat())
        val index = position.toInt().coerceAtMost(maxIndex - 1)
        val fraction = position - index
        return typicalOffsets[index] + (typicalOffsets[index + 1] - typicalOffsets[index]) * fraction
    }

    fun maxStripOffset(contentWidthPx: Float, viewportWidthPx: Float): Float =
        max(0f, contentWidthPx - viewportWidthPx)

    /** RN `typicalChipStripOffset`: center the active chip when the strip overflows. */
    fun typicalStripOffset(
        layoutX: Float,
        layoutWidth: Float,
        viewportWidth: Float,
        maxOffset: Float,
        padX: Float,
    ): Float {
        if (maxOffset <= 0f || viewportWidth <= 0f) return 0f
        val focus = padX + layoutX + layoutWidth / 2f
        return (focus - viewportWidth / 2f).coerceIn(0f, maxOffset)
    }

    /** Typical strip offsets for every chip; null until every chip has a layout. */
    fun typicalStripOffsets(
        bounds: List<FloraChipTabBounds?>,
        viewportWidth: Float,
        maxOffset: Float,
        padX: Float,
    ): List<Float>? {
        if (bounds.isEmpty()) return null
        val offsets = ArrayList<Float>(bounds.size)
        for (bound in bounds) {
            if (bound == null) return null
            offsets += typicalStripOffset(bound.left, bound.width, viewportWidth, maxOffset, padX)
        }
        return offsets
    }

    /** RN `Math.abs(event.velocityX) >= CHIP_DECAY_MIN_VX` (320 dp/s). */
    fun shouldDecayStrip(fingerVelocityPxPerSec: Float, density: Float): Boolean =
        abs(fingerVelocityPxPerSec) >= FloraMotion.CHIP_GRAB_VELOCITY_PX_PER_SEC * scale(density)

    private fun scale(density: Float): Float = if (density > 0f) density else 1f
}

/**
 * Shared state of a horizontal sub-tab pager: drag offset, release snap,
 * settle animation (150..450 ms Open) and tap-to-page transition, ported from
 * RN `useTabPager`. Reports touch/pager/strip busy flags into [FloraActivity],
 * mirroring `usePagerBusyFlags`.
 */
@Stable
class FloraTabPagerState(
    pageCount: Int,
    initialIndex: Int = 0,
    initialPageWidthPx: Float = 0f,
    private val scope: CoroutineScope,
) {
    val owner: Any = Any()

    var pageCount: Int by mutableIntStateOf(pageCount.coerceAtLeast(1))
        private set

    var pageWidthPx: Float by mutableFloatStateOf(initialPageWidthPx.coerceAtLeast(0f))
        private set

    var offsetPx: Float by mutableFloatStateOf(0f)
        private set

    var targetIndex: Int by mutableIntStateOf(initialIndex)
        private set

    var density: Float = 1f

    var onCommitIndex: (Int) -> Unit = {}

    private var touchCount = 0
    private var pagerMotion = false
    private var stripMotion = false
    private var settleJob: Job? = null

    init {
        val safeIndex = initialIndex.coerceIn(0, this.pageCount - 1)
        targetIndex = safeIndex
        offsetPx = safeIndex * pageWidthPx
    }

    /** Current fractional page position (0..pageCount-1), continuous while dragging. */
    val progress: Float
        get() = FloraTabPagerMotion.progress(offsetPx, pageWidthPx)

    fun onPageWidthChanged(widthPx: Float) {
        if (widthPx <= 0f) return
        val previous = pageWidthPx
        if (previous == widthPx) return
        pageWidthPx = widthPx
        cancelSettle()
        offsetPx = if (previous > 0f) {
            (offsetPx * (widthPx / previous)).coerceIn(0f, maxOffset())
        } else {
            (targetIndex * widthPx).coerceIn(0f, maxOffset())
        }
    }

    /** Updates the page count (dynamic folder tabs) keeping the current index valid. */
    fun onPageCountChanged(count: Int, currentIndex: Int = targetIndex) {
        val nextCount = count.coerceAtLeast(1)
        if (nextCount == pageCount && currentIndex == targetIndex) return
        val safeIndex = currentIndex.coerceIn(0, nextCount - 1)
        val keepIndex = nextCount == pageCount && safeIndex == targetIndex
        pageCount = nextCount
        targetIndex = safeIndex
        if (!keepIndex) {
            cancelSettle()
            offsetPx = (safeIndex * pageWidthPx).coerceIn(0f, maxOffset())
        } else {
            offsetPx = offsetPx.coerceIn(0f, maxOffset())
        }
    }

    fun selectIndex(index: Int) {
        val safe = index.coerceIn(0, pageCount - 1)
        val targetOffset = safe * pageWidthPx
        if (safe == targetIndex && abs(offsetPx - targetOffset) < 1f) return
        targetIndex = safe
        if (pageWidthPx <= 0f) {
            offsetPx = 0f
            onCommitIndex(safe)
            return
        }
        launchSettle(targetOffset = targetOffset, fingerVelocityPxPerSec = 0f, commitIndex = safe)
    }

    fun touchBegin() {
        touchCount += 1
        publishBusy()
    }

    fun touchFinalize() {
        touchCount = (touchCount - 1).coerceAtLeast(0)
        publishBusy()
    }

    fun onPanStart(): Float {
        cancelSettle()
        return offsetPx
    }

    fun dragTo(offsetPx: Float) {
        this.offsetPx = offsetPx.coerceIn(0f, maxOffset())
    }

    fun onPanEnd(fingerVelocityPxPerSec: Float) {
        if (pageWidthPx <= 0f) {
            setPagerMotion(false)
            return
        }
        val target = FloraTabPagerMotion.target(
            offsetX = offsetPx,
            pageWidth = pageWidthPx,
            pageCount = pageCount,
            fingerVelocityPxPerSec = fingerVelocityPxPerSec,
            density = density,
        )
        launchSettle(
            targetOffset = target.offset,
            fingerVelocityPxPerSec = fingerVelocityPxPerSec,
            commitIndex = target.index,
        )
    }

    /** Strip follow/decay helpers shared with [RnChipTabs]. */
    fun reportStripMotion(active: Boolean) = setStripMotion(active)

    fun cancelSettle() {
        settleJob?.cancel()
        settleJob = null
    }

    fun dispose() {
        cancelSettle()
        FloraActivity.clearOwner(owner)
    }

    private fun launchSettle(
        targetOffset: Float,
        fingerVelocityPxPerSec: Float,
        commitIndex: Int,
    ) {
        cancelSettle()
        val clampedTarget = targetOffset.coerceIn(0f, maxOffset())
        val duration = FloraTabPagerMotion.settleDurationMs(
            offsetPx = offsetPx,
            targetPx = clampedTarget,
            pageWidthPx = pageWidthPx,
            velocityPxPerSec = fingerVelocityPxPerSec,
            density = density,
        )
        setPagerMotion(true)
        if (duration == null) {
            offsetPx = clampedTarget
            setPagerMotion(false)
            commit(commitIndex)
            return
        }
        val start = offsetPx
        settleJob = scope.launch {
            val animatable = Animatable(start)
            animatable.animateTo(
                targetValue = clampedTarget,
                animationSpec = tween(
                    durationMillis = duration,
                    easing = FloraEasing.Open,
                ),
            ) {
                offsetPx = value.coerceIn(0f, maxOffset())
            }
            settleJob = null
            setPagerMotion(false)
            commit(commitIndex)
        }
    }

    private fun commit(index: Int) {
        targetIndex = index.coerceIn(0, pageCount - 1)
        onCommitIndex(targetIndex)
    }

    private fun maxOffset(): Float =
        FloraTabPagerMotion.maxOffset(pageWidthPx, pageCount)

    private fun setPagerMotion(active: Boolean) {
        if (pagerMotion == active) return
        pagerMotion = active
        publishBusy()
    }

    private fun setStripMotion(active: Boolean) {
        if (stripMotion == active) return
        stripMotion = active
        publishBusy()
    }

    private fun publishBusy() {
        FloraActivity.setPagerBusy(
            owner = owner,
            touch = touchCount > 0,
            pager = pagerMotion,
            strip = stripMotion,
        )
    }
}

@Composable
fun rememberFloraTabPagerState(
    pageCount: Int,
    initialIndex: Int = 0,
    onCommitIndex: (Int) -> Unit = {},
): FloraTabPagerState {
    val scope = rememberCoroutineScope()
    val widthDp = LocalConfiguration.current.screenWidthDp
    val density = LocalDensity.current
    val widthPx = with(density) { widthDp.dp.toPx() }
    val state = remember(initialIndex) {
        FloraTabPagerState(
            pageCount = pageCount,
            initialIndex = initialIndex,
            initialPageWidthPx = widthPx,
            scope = scope,
        )
    }
    state.density = density.density
    state.onCommitIndex = onCommitIndex
    DisposableEffect(state) {
        onDispose { state.dispose() }
    }
    return state
}

/**
 * Horizontal tab pager with RN `useTabPager` gesture behaviour: a horizontal
 * drag (10 dp activation, 20 dp vertical fail) slides the page track 1:1 with
 * the finger, release snaps to the nearest page or a 220 dp/s flick, and taps
 * settle with the same energetic timing. Touches are observed at
 * `PointerEventPass.Initial` without consuming until activation, so vertical
 * scrolling and taps inside pages keep working.
 */
@Composable
fun FloraTabPager(
    state: FloraTabPagerState,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    pageContent: @Composable (Int) -> Unit,
) {
    val density = LocalDensity.current
    val densityScale = density.density
    BoxWithConstraints(
        modifier = modifier
            .fillMaxWidth()
            .clipToBounds()
            .pointerInput(state, enabled, densityScale) {
                val activeOffsetPx = FloraTabPagerMotion.dpToPx(
                    FloraTabPagerMotion.PAGER_AXIS_DP,
                    densityScale,
                )
                val failOffsetPx = FloraTabPagerMotion.dpToPx(
                    FloraTabPagerMotion.PAGER_FAIL_Y_DP,
                    densityScale,
                )
                awaitEachGesture {
                    val down = awaitFirstDown(
                        requireUnconsumed = false,
                        pass = PointerEventPass.Initial,
                    )
                    if (!enabled) return@awaitEachGesture
                    state.touchBegin()
                    val velocityTracker = VelocityTracker()
                    velocityTracker.addPosition(down.uptimeMillis, down.position)
                    val pointerId = down.id
                    var decision = FloraTabPagerMotion.PanDecision.PENDING
                    var dragStartOffset = 0f
                    try {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                            if (!change.pressed) break
                            velocityTracker.addPosition(change.uptimeMillis, change.position)
                            val dx = change.position.x - down.position.x
                            val dy = change.position.y - down.position.y
                            if (decision == FloraTabPagerMotion.PanDecision.PENDING) {
                                when (
                                    FloraTabPagerMotion.panDecision(
                                        translationX = dx,
                                        translationY = dy,
                                        activeOffsetPx = activeOffsetPx,
                                        failOffsetPx = failOffsetPx,
                                    )
                                ) {
                                    FloraTabPagerMotion.PanDecision.ACTIVE -> {
                                        decision = FloraTabPagerMotion.PanDecision.ACTIVE
                                        dragStartOffset = state.onPanStart()
                                    }

                                    FloraTabPagerMotion.PanDecision.FAILED -> break
                                    FloraTabPagerMotion.PanDecision.PENDING -> Unit
                                }
                            }
                            if (decision == FloraTabPagerMotion.PanDecision.ACTIVE) {
                                val maxOffset = FloraTabPagerMotion.maxOffset(
                                    state.pageWidthPx,
                                    state.pageCount,
                                )
                                state.dragTo(
                                    FloraTabPagerMotion.dragOffset(
                                        dragStartOffset = dragStartOffset,
                                        fingerTranslationX = dx,
                                        maxOffset = maxOffset,
                                    ),
                                )
                                change.consume()
                            }
                        }
                        if (decision == FloraTabPagerMotion.PanDecision.ACTIVE) {
                            state.onPanEnd(velocityTracker.calculateVelocity().x)
                        }
                    } finally {
                        state.touchFinalize()
                    }
                }
            },
    ) {
        val pageWidth = maxWidth
        val pageWidthPx = with(density) { pageWidth.toPx() }
        val pageHeight = maxHeight
        LaunchedEffect(state, pageWidthPx) {
            state.onPageWidthChanged(pageWidthPx)
        }
        SideEffect { state.density = densityScale }
        Row(
            modifier = Modifier
                .graphicsLayer { translationX = -state.offsetPx }
                .width(pageWidth * state.pageCount)
                .height(pageHeight),
        ) {
            for (index in 0 until state.pageCount) {
                Box(
                    modifier = Modifier
                        .width(pageWidth)
                        .fillMaxHeight(),
                ) {
                    pageContent(index)
                }
            }
        }
    }
}
