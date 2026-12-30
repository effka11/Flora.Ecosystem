package social.flora.ui

import androidx.compose.runtime.Immutable
import kotlin.math.abs
import kotlin.math.floor
import social.flora.design.FloraMotion
import social.flora.design.FloraSettle

/**
 * RN `FLORA_TAB_INDICATOR_BASE_W`: the active chip capsule is laid out at
 * this width and moved/resized through `translateX` + `scaleX`
 * (`floraTabIndicatorTransform`), so the resting visual width stays the
 * measured tab width without animating `width`.
 */
const val FLORA_CHIP_INDICATOR_BASE_W: Float = 120f

/** Measured tab bounds in content pixels (RN `TabIndicatorLayout`). */
@Immutable
data class FloraChipTabBounds(
    val left: Float,
    val width: Float,
)

/** Interpolated active indicator bounds in content pixels. */
@Immutable
data class FloraChipIndicatorRect(
    val left: Float,
    val width: Float,
)

/** Transform for the fixed-width indicator box ([floraTabIndicatorTransform]). */
@Immutable
data class FloraChipIndicatorTransform(
    val translationX: Float,
    val scaleX: Float,
)

/**
 * RN `FloraTabLabel` active overlay opacity:
 * `distance = abs(progress - index); distance >= 1 ? 0 : 1 - distance`.
 */
fun floraChipLabelActiveAlpha(progress: Float, index: Int): Float {
    val distance = abs(progress - index.toFloat())
    return if (distance >= 1f) 0f else 1f - distance
}

/**
 * RN `SyncIndexTabIndicator`: interpolates the active indicator across tab
 * layouts with the fractional index [progress], clamped to the first/last tab.
 * Returns null until every tab has a measured layout (`ready` gate in RN).
 */
fun floraChipIndicatorRect(
    progress: Float,
    bounds: List<FloraChipTabBounds?>,
): FloraChipIndicatorRect? {
    if (bounds.isEmpty()) return null
    val resolved = ArrayList<FloraChipTabBounds>(bounds.size)
    for (bound in bounds) {
        if (bound == null) return null
        resolved += bound
    }
    if (resolved.size == 1) {
        return FloraChipIndicatorRect(left = resolved[0].left, width = resolved[0].width)
    }
    val clamped = progress.coerceIn(0f, (resolved.size - 1).toFloat())
    val index = floor(clamped).toInt().coerceIn(0, resolved.size - 2)
    val fraction = clamped - index
    val start = resolved[index]
    val end = resolved[index + 1]
    return FloraChipIndicatorRect(
        left = start.left + (end.left - start.left) * fraction,
        width = start.width + (end.width - start.width) * fraction,
    )
}

/**
 * RN `floraTabIndicatorTransform`: `translateX = left - (base - width) / 2`,
 * `scaleX = width / base` (scale around the box center keeps the visual left
 * edge at `left` and the visual width at `width`).
 */
fun floraChipIndicatorTransform(
    left: Float,
    width: Float,
    baseWidth: Float = FLORA_CHIP_INDICATOR_BASE_W,
): FloraChipIndicatorTransform {
    if (baseWidth <= 0f) return FloraChipIndicatorTransform(translationX = left, scaleX = 0f)
    return FloraChipIndicatorTransform(
        translationX = left - (baseWidth - width) / 2f,
        scaleX = width / baseWidth,
    )
}

/**
 * RN chip tab tap transition: `settleEnergetic(progress, target, 1, 1, 0,
 * OPEN_MS, Open)` from `search_suggestion_tags.tsx` / `tab_indicator_bridge.tsx`.
 * [distance] is in tab-index units relative to the current fractional progress.
 * Returns null when the settle snaps immediately (< 0.5 px per `FloraSettle`).
 */
fun floraChipTabTransitionMs(distance: Float): Int? = FloraSettle.durationMs(
    distance = distance,
    fullSpan = 1f,
    pxPerUnit = 1f,
    velocityPxPerSec = 0f,
    fullSpanMs = FloraMotion.OPEN_MS,
    minMs = FloraMotion.SETTLE_MIN_MS,
    maxMs = FloraMotion.SETTLE_MAX_MS,
    minVelocity = FloraMotion.SETTLE_MIN_VELOCITY_PX_PER_SEC,
)
