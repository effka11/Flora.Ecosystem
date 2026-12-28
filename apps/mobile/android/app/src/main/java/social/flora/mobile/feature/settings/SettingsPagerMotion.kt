package social.flora.mobile.feature.settings

import kotlin.math.max
import kotlin.math.roundToInt
import social.flora.ui.FloraChipTabBounds
import social.flora.ui.FloraTabPagerMotion

/**
 * Pure motion math of the RN settings pager (`apps/mobile/app/(tabs)/settings/index.tsx`):
 * pan thresholds, strip follow interpolation, typical chip offsets, release snap and
 * decay decision. RN gesture constants are points (dp); Compose pointers report px, so
 * call sites scale thresholds/velocities by density and pass px offsets where noted.
 *
 * The shared pager math lives in [FloraTabPagerMotion]; this object keeps the
 * settings-specific type names and the strip-only helpers.
 */
object SettingsPagerMotion {
    /** RN `PAGER_AXIS_PX`: horizontal pager activation slop. */
    const val PAGER_AXIS_DP: Float = FloraTabPagerMotion.PAGER_AXIS_DP

    /** RN `PAGER_AXIS_PX * 2`: pager vertical fail slop. */
    const val PAGER_FAIL_Y_DP: Float = FloraTabPagerMotion.PAGER_FAIL_Y_DP

    /** RN `CHIP_PAN_AXIS_PX`: chip strip activation and vertical fail slop. */
    const val CHIP_PAN_AXIS_DP: Float = FloraTabPagerMotion.CHIP_PAN_AXIS_DP

    enum class PanDecision {
        PENDING,
        ACTIVE,
        FAILED,
    }

    data class PagerTarget(
        val offset: Float,
        val index: Int,
    )

    fun dpToPx(dp: Float, density: Float): Float =
        FloraTabPagerMotion.dpToPx(dp, density)

    fun panDecision(
        translationX: Float,
        translationY: Float,
        activeOffsetPx: Float,
        failOffsetPx: Float,
    ): PanDecision = when (
        FloraTabPagerMotion.panDecision(
            translationX = translationX,
            translationY = translationY,
            activeOffsetPx = activeOffsetPx,
            failOffsetPx = failOffsetPx,
        )
    ) {
        FloraTabPagerMotion.PanDecision.PENDING -> PanDecision.PENDING
        FloraTabPagerMotion.PanDecision.ACTIVE -> PanDecision.ACTIVE
        FloraTabPagerMotion.PanDecision.FAILED -> PanDecision.FAILED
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
        FloraTabPagerMotion.progress(scrollXPx, pageWidthPx)

    /** RN follow mode: interpolate chip strip offset from the pager offset. */
    fun followStripOffset(
        scrollXPx: Float,
        pageWidthPx: Float,
        typicalOffsets: List<Float>,
    ): Float = FloraTabPagerMotion.followStripOffset(scrollXPx, pageWidthPx, typicalOffsets)

    fun maxStripOffset(contentWidthPx: Float, viewportWidthPx: Float): Float =
        FloraTabPagerMotion.maxStripOffset(contentWidthPx, viewportWidthPx)

    /** RN `typicalChipStripOffset` / `buildTabsChromeMotion` strip target. */
    fun typicalStripOffset(
        layoutX: Float,
        layoutWidth: Float,
        viewportWidth: Float,
        maxOffset: Float,
        padX: Float,
    ): Float = FloraTabPagerMotion.typicalStripOffset(
        layoutX = layoutX,
        layoutWidth = layoutWidth,
        viewportWidth = viewportWidth,
        maxOffset = maxOffset,
        padX = padX,
    )

    /** Typical strip offsets for every chip; null until every chip has a layout. */
    fun typicalStripOffsets(
        bounds: List<FloraChipTabBounds?>,
        viewportWidth: Float,
        maxOffset: Float,
        padX: Float,
    ): List<Float>? = FloraTabPagerMotion.typicalStripOffsets(bounds, viewportWidth, maxOffset, padX)

    /** RN pan update: offset grows when the finger moves left (`translationX < 0`). */
    fun pagerDragOffset(
        dragStartOffset: Float,
        fingerTranslationX: Float,
        maxOffset: Float,
    ): Float = FloraTabPagerMotion.dragOffset(dragStartOffset, fingerTranslationX, maxOffset)

    fun stripDragOffset(
        dragStartOffset: Float,
        fingerTranslationX: Float,
        maxOffset: Float,
    ): Float = FloraTabPagerMotion.dragOffset(dragStartOffset, fingerTranslationX, maxOffset)

    /** RN `Math.abs(event.velocityX) >= CHIP_DECAY_MIN_VX` (320 dp/s). */
    fun shouldDecayStrip(fingerVelocityPxPerSec: Float, density: Float): Boolean =
        FloraTabPagerMotion.shouldDecayStrip(fingerVelocityPxPerSec, density)

    fun targetPageIndex(offsetX: Float, pageWidth: Float): Int =
        FloraTabPagerMotion.progress(offsetX, pageWidth).roundToInt()

    /**
     * RN `snapPagerOffset(offset, width, count, velocity)`:
     * offsets/width/velocity are converted to RN points before snapping so
     * `PAGER_SNAP_VX` keeps its dp-per-second meaning.
     */
    fun pagerTarget(
        offsetX: Float,
        pageWidth: Float,
        pageCount: Int,
        fingerVelocityPxPerSec: Float,
        density: Float,
    ): PagerTarget {
        val target = FloraTabPagerMotion.target(
            offsetX = offsetX,
            pageWidth = pageWidth,
            pageCount = pageCount,
            fingerVelocityPxPerSec = fingerVelocityPxPerSec,
            density = density,
        )
        return PagerTarget(offset = target.offset, index = target.index)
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
    ): Int? = FloraTabPagerMotion.settleDurationMs(
        offsetPx = offsetPx,
        targetPx = targetPx,
        pageWidthPx = pageWidthPx,
        velocityPxPerSec = velocityPxPerSec,
        density = density,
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
    ): Int? = FloraTabPagerMotion.settleDurationMs(
        offsetPx = offsetPx,
        targetPx = targetPx,
        pageWidthPx = max(maxOffsetPx, 1f),
        velocityPxPerSec = 0f,
        density = density,
    )
}
