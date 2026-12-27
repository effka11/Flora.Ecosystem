package social.flora.design

import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.round

object FloraSettle {
    fun durationMs(
        distance: Float,
        fullSpan: Float,
        pxPerUnit: Float,
        velocityPxPerSec: Float,
        fullSpanMs: Int,
        minMs: Int,
        maxMs: Int,
        minVelocity: Float,
    ): Int? {
        val remainingPx = abs(distance) * pxPerUnit
        if (remainingPx < 0.5f || fullSpan <= 0f) return null

        val speedPx = max(minVelocity, abs(velocityPxPerSec))
        val fromVelocityMs = round(remainingPx / speedPx * 1000f).toInt()
        val fromDistanceMs = round(fullSpanMs * (abs(distance) / fullSpan)).toInt()
        return max(minMs, min(maxMs, max(fromVelocityMs, fromDistanceMs)))
    }
}

object FloraPagerSnap {
    private const val EPSILON = 1e-3f

    fun snapPagerOffset(
        offsetX: Float,
        pageWidth: Float,
        pageCount: Int,
        fingerVelocityX: Float,
    ): Float {
        if (pageWidth <= 0f || pageCount <= 0) return 0f

        val page = offsetX / pageWidth
        val scrollVelocity = -fingerVelocityX
        val index = when {
            scrollVelocity > FloraMotion.PAGER_SNAP_VX -> ceil(page - EPSILON)
            scrollVelocity < -FloraMotion.PAGER_SNAP_VX -> floor(page + EPSILON)
            else -> round(page)
        }.toInt().coerceIn(0, pageCount - 1)
        return index * pageWidth
    }
}

object FloraDrawerTiming {
    fun openMs(distance: Float): Int = max(FloraMotion.BASE_MS, round(FloraMotion.OPEN_MS * distance).toInt())

    fun closeMs(distance: Float): Int = max(FloraMotion.BASE_MS, round(FloraMotion.CLOSE_MS * distance).toInt())
}

object FloraSheetMotion {
    fun firstPaintProgress(skip: Boolean): Float = if (skip) 1f else 0f

    fun shouldPresent(open: Boolean, presented: Boolean): Boolean = open || presented

    fun openRising(wasOpen: Boolean?, open: Boolean): Boolean = open && wasOpen != true

    fun closeFalling(wasOpen: Boolean?, open: Boolean): Boolean = !open && wasOpen == true

    fun shouldCommitClose(stillOpen: Boolean): Boolean = !stillOpen
}
