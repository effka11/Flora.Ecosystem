package social.flora.design

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import social.flora.tokens.FloraTrellis

/** Axis of a Trellis repeat container (`repeat.axis`). */
enum class FloraRepeatAxis(val key: String) {
    X("x"),
    Y("y");

    companion object {
        fun fromKey(key: String?): FloraRepeatAxis? = entries.firstOrNull { it.key == key }
    }
}

/**
 * Repeat geometry rule from plan §4.2 / `client_trellis.md` §3:
 * `rows = max(0, floor((available + gap) / (item_h + gap)))`.
 */
fun repeatRowCount(availableCells: Int, itemCells: Int, gapCells: Int): Int {
    require(itemCells >= 1) { "repeat item span must be positive: $itemCells" }
    require(gapCells >= 0) { "repeat gap must be non-negative: $gapCells" }
    if (availableCells <= 0) return 0
    return (availableCells + gapCells) / (itemCells + gapCells)
}

/**
 * Resolved repeat container geometry: template rects, axis and row step in
 * cells and at the live grid step [k].
 */
@Immutable
data class TrellisRepeatSpec(
    val containerId: String,
    val itemId: String,
    val axis: FloraRepeatAxis,
    val container: BoxRect,
    val item: BoxRect,
    val itemCells: Int,
    val gapCells: Int,
    val k: Int,
) {
    /** Distance between consecutive row origins in fine cells (`item_h + gap`). */
    val stepCells: Int get() = itemCells + gapCells

    /** Distance between consecutive row origins in dp (`(item_h + gap) * k`). */
    val stepPx: Int get() = stepCells * k

    /** Template offset inside the repeat container (frame-relative rects differ). */
    val itemStartX: Int get() = item.left - container.left
    val itemStartY: Int get() = item.top - container.top

    /** Shift of row [index] along the repeat axis, in dp. */
    fun itemOffsetPx(index: Int): Int {
        require(index >= 0) { "repeat index must be non-negative: $index" }
        return index * stepPx
    }

    /** Frame-relative origin of row [index] relative to the repeat container. */
    fun itemOriginPx(index: Int): Pair<Int, Int> {
        val shift = itemOffsetPx(index)
        return when (axis) {
            FloraRepeatAxis.X -> itemStartX + shift to itemStartY
            FloraRepeatAxis.Y -> itemStartX to itemStartY + shift
        }
    }

    /** Content extent along the axis: `count * itemSpan`, matching TrellisRepeat scroll content. */
    fun contentExtentCells(count: Int): Int {
        require(count >= 0) { "repeat count must be non-negative: $count" }
        return count * stepCells
    }

    fun contentExtentPx(count: Int): Int = contentExtentCells(count) * k

    fun contentWidthPx(count: Int): Int =
        if (axis == FloraRepeatAxis.X) contentExtentPx(count) else container.width

    fun contentHeightPx(count: Int): Int =
        if (axis == FloraRepeatAxis.Y) contentExtentPx(count) else container.height

    /** Occupied span of [count] rows without the trailing gap. */
    fun rowSpanCells(count: Int): Int {
        require(count >= 0) { "repeat count must be non-negative: $count" }
        if (count == 0) return 0
        return (count - 1) * stepCells + itemCells
    }
}

/** Builds a [TrellisRepeatSpec] from the declared boxes and resolved rects. */
fun repeatSpec(
    grid: FloraGrid,
    boxes: Map<String, FloraTrellis.Box>,
    rects: Map<String, BoxRect>,
    containerId: String,
): TrellisRepeatSpec {
    val containerBox = boxes[containerId]
        ?: error("Box \"$containerId\" is not declared for the current surface")
    val itemId = containerBox.repeatItem
        ?: error("Box \"$containerId\" is not a repeat container (repeat.item is missing)")
    val axis = FloraRepeatAxis.fromKey(containerBox.repeatAxis)
        ?: error("Box \"$containerId\" has invalid repeat axis \"${containerBox.repeatAxis}\"")
    val itemCells = containerBox.repeatItemH
        ?: error("Box \"$containerId\" has no repeat.item_h")
    require(itemCells >= 1) { "Box \"$containerId\" repeat.item_h must be positive: $itemCells" }
    val gapCells = containerBox.repeatGap ?: 0
    require(gapCells >= 0) { "Box \"$containerId\" repeat.gap must be non-negative: $gapCells" }
    boxes[itemId]
        ?: error("Box \"$containerId\" repeats undeclared template \"$itemId\"")
    val container = rects[containerId]
        ?: error("Box \"$containerId\" has no resolved rect")
    val item = rects[itemId]
        ?: error("Repeat template \"$itemId\" has no resolved rect")
    return TrellisRepeatSpec(
        containerId = containerId,
        itemId = itemId,
        axis = axis,
        container = container,
        item = item,
        itemCells = itemCells,
        gapCells = gapCells,
        k = grid.k,
    )
}

/**
 * Renders repeat container [containerId] at its resolved rect with clipped
 * scrolling along the repeat axis. The content area is `count * itemSpan`
 * long; for every [index] the [content] lambda is invoked inside a repeat
 * context that shifts top-level [TrellisBox] composers by
 * `index * ((item_h + gap) * k)` dp along the axis.
 *
 * Screens put `TrellisBox(itemId)` and its children inside [content]:
 *
 * ```
 * TrellisRepeat("feed_list", posts.size) { index ->
 *     TrellisBox("post_card") {
 *         TrellisBox("post_avatar")
 *         TrellisBox("post_body") { ... }
 *     }
 * }
 * ```
 */
@Composable
fun TrellisRepeat(
    containerId: String,
    count: Int,
    modifier: Modifier = Modifier,
    content: @Composable (index: Int) -> Unit,
) {
    val surface = LocalFloraSurface.current
        ?: error("TrellisRepeat(\"$containerId\") must be placed inside TrellisFrame")
    require(count >= 0) { "TrellisRepeat(\"$containerId\") count must be non-negative: $count" }
    val grid = LocalFloraGrid.current
    val boxes = LocalFloraBoxes.current
    val rects = LocalFloraBoxRects.current
    val parentOrigin = LocalFloraBoxOrigin.current
    val parentRepeat = LocalFloraRepeat.current
    val spec = remember(grid, boxes, rects, containerId) {
        repeatSpec(grid, boxes, rects, containerId)
    }
    if (rects[containerId] == null) {
        error("Box \"$containerId\" is not declared for mobile surface \"$surface\"")
    }
    val placement = placementFor(
        rect = spec.container,
        parentOrigin = parentOrigin,
        repeat = parentRepeat,
    )
    val scrollState = rememberScrollState()
    val scrollModifier = when (spec.axis) {
        FloraRepeatAxis.Y -> Modifier.verticalScroll(scrollState)
        FloraRepeatAxis.X -> Modifier.horizontalScroll(scrollState)
    }
    Box(
        modifier = modifier
            .offset(x = placement.x.dp, y = placement.y.dp)
            .size(width = spec.container.width.dp, height = spec.container.height.dp)
            .clipToBounds()
            .testTag(containerId),
    ) {
        Box(modifier = Modifier.fillMaxSize().then(scrollModifier)) {
            Box(
                modifier = Modifier.size(
                    width = spec.contentWidthPx(count).dp,
                    height = spec.contentHeightPx(count).dp,
                ),
            ) {
                for (index in 0 until count) {
                    val shift = spec.itemOffsetPx(index)
                    CompositionLocalProvider(
                        LocalFloraBoxOrigin provides null,
                        LocalFloraRepeat provides RepeatContext(
                            container = spec.container,
                            axis = spec.axis,
                            index = index,
                            shiftPx = shift,
                        ),
                    ) {
                        content(index)
                    }
                }
            }
        }
    }
}
