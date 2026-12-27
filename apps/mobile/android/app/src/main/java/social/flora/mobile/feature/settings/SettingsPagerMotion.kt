package social.flora.mobile.feature.settings

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import social.flora.design.FloraMotion
import social.flora.design.FloraPagerSnap
import social.flora.design.FloraSettle
import social.flora.ui.FloraChipTabBounds

/**
 * Pure motion math of the RN settings pager (`apps/mobile/app/(tabs)/settings/index.tsx`):
 * pan thresholds, strip follow interpolation, typical chip offsets, release snap and
 * decay decision. RN gesture constants are points (dp); Compose pointers report px, so
 * call sites scale thresholds/velocities by density and pass px offsets where noted.
 */
object SettingsPagerMotion {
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

    /** RN `interpolate(value, inputRange, outputRange, Extrapolation.CLAMP)`. */
    fun interpolateClamped(
        value: Float,
        inputRange: List<Float>,
        outputRange: List<Float>,
    ): Float {
        if (inputRange.size != outputRange.size || inputRange.isEmpty()) return 0f
        if (inputRange.size == 1) return outputRange[0]
        if (value <= inputRange.first()) return outputRange.first()
        if (value >= inputRange.last()) return outputRange.last()
        for (index in 0 until inputRange.lastIndex) {
            val start = inputRange[index]
            val end = inputRange[index + 1]
            if (value > end) continue
            val span = end - start
            if (span <= 0f) return outputRange[index]
            val fraction = (value - start) / span
            return outputRange[index] + (outputRange[index + 1] - outputRange[index]) * fraction
        }
        return outputRange.last()
    }

    /** RN `tabProgress = scrollX / pageWidth`. */
    fun pagerProgress(scrollXPx: Float, pageWidthPx: Float): Float =
        if (pageWidthPx > 0f) scrollXPx / pageWidthPx else 0f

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

    /** RN `typicalChipStripOffset` / `buildTabsChromeMotion` strip target. */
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

    /** RN pan update: offset grows when the finger moves left (`translationX < 0`). */
    fun pagerDragOffset(
        dragStartOffset: Float,
        fingerTranslationX: Float,
        maxOffset: Float,
    ): Float = (dragStartOffset - fingerTranslationX).coerceIn(0f, max(maxOffset, 0f))

    fun stripDragOffset(
        dragStartOffset: Float,
        fingerTranslationX: Float,
        maxOffset: Float,
    ): Float = (dragStartOffset - fingerTranslationX).coerceIn(0f, max(maxOffset, 0f))

    /** RN `Math.abs(event.velocityX) >= CHIP_DECAY_MIN_VX` (320 dp/s). */
    fun shouldDecayStrip(fingerVelocityPxPerSec: Float, density: Float): Boolean =
        abs(fingerVelocityPxPerSec) >= FloraMotion.CHIP_GRAB_VELOCITY_PX_PER_SEC * scale(density)

    fun targetPageIndex(offsetX: Float, pageWidth: Float): Int =
        if (pageWidth <= 0f) 0 else (offsetX / pageWidth).roundToInt()

    /**
     * RN `snapPagerOffset(offset, width, count, velocity)`:
     * offsets/width/velocity are converted to RN points before calling
     * [FloraPagerSnap] so `PAGER_SNAP_VX` keeps its dp-per-second meaning.
     */
    fun pagerTarget(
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
     * RN `settleEnergetic(scrollX, target, width, 1, velocityX, OPEN_MS, Open)`:
     * Compose distances are px, so the settle min-velocity scales with density.
     */
    fun pagerSettleDurationMs(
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

    /**
     * RN `settleEnergetic(stripOffset, typical, max(maxStripOffset, 1), 1, 0,
     * OPEN_MS, Open)`: strip distances are px, so the settle min-velocity scales
     * with density.
     */
    fun stripSettleDurationMs(
        offsetPx: Float,
        targetPx: Float,
        maxOffsetPx: Float,
        density: Float,
    ): Int? = FloraSettle.durationMs(
        distance = abs(targetPx - offsetPx),
        fullSpan = max(maxOffsetPx, 1f),
        pxPerUnit = 1f,
        velocityPxPerSec = 0f,
        fullSpanMs = FloraMotion.OPEN_MS,
        minMs = FloraMotion.SETTLE_MIN_MS,
        maxMs = FloraMotion.SETTLE_MAX_MS,
        minVelocity = FloraMotion.SETTLE_MIN_VELOCITY_PX_PER_SEC * scale(density),
    )

    private fun scale(density: Float): Float = if (density > 0f) density else 1f
}
