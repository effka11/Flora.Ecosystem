package social.flora.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import social.flora.tokens.FloraTrellis

const val FLORA_MOBILE_PLATFORM: String = "mobile"

internal val LocalFloraSurface = staticCompositionLocalOf<String?> { null }
internal val LocalFloraBoxes = staticCompositionLocalOf<Map<String, FloraTrellis.Box>> { emptyMap() }
internal val LocalFloraBoxRects = staticCompositionLocalOf<Map<String, BoxRect>> { emptyMap() }

/** Frame-relative origin of the enclosing [TrellisBox]. */
@Immutable
internal data class BoxOrigin(val left: Int, val top: Int)

/** Layout placement of a box relative to its Compose parent. */
@Immutable
internal data class BoxPlacement(val x: Int, val y: Int)

/** Active row of a [TrellisRepeat] content lambda. */
@Immutable
internal data class RepeatContext(
    val container: BoxRect,
    val axis: FloraRepeatAxis,
    val index: Int,
    val shiftPx: Int,
)

internal val LocalFloraBoxOrigin = staticCompositionLocalOf<BoxOrigin?> { null }
internal val LocalFloraRepeat = staticCompositionLocalOf<RepeatContext?> { null }

/**
 * Computes the Compose offset of [rect] inside its parent:
 * - nested in a [TrellisBox]: relative to the enclosing box origin;
 * - top level inside [TrellisRepeat] content: relative to the repeat container
 *   plus the row shift along the repeat axis;
 * - top level of the frame: frame-relative.
 */
internal fun placementFor(
    rect: BoxRect,
    parentOrigin: BoxOrigin?,
    repeat: RepeatContext?,
): BoxPlacement {
    val baseX: Int
    val baseY: Int
    when {
        parentOrigin != null -> {
            baseX = rect.left - parentOrigin.left
            baseY = rect.top - parentOrigin.top
        }

        repeat != null -> {
            baseX = rect.left - repeat.container.left
            baseY = rect.top - repeat.container.top
        }

        else -> {
            baseX = rect.left
            baseY = rect.top
        }
    }
    val shiftX: Int
    val shiftY: Int
    if (parentOrigin == null && repeat != null) {
        shiftX = if (repeat.axis == FloraRepeatAxis.X) repeat.shiftPx else 0
        shiftY = if (repeat.axis == FloraRepeatAxis.Y) repeat.shiftPx else 0
    } else {
        shiftX = 0
        shiftY = 0
    }
    return BoxPlacement(baseX + shiftX, baseY + shiftY)
}

/**
 * Root container of a mobile surface: provides the active [FloraGrid], the
 * declared boxes of [FloraTrellis] for [surface] and their resolved rects.
 * Placement math stays inside [FloraGrid] and [TrellisBox]; screens only
 * compose declared box ids.
 */
@Composable
fun TrellisFrame(
    surface: String,
    modifier: Modifier = Modifier,
    grid: FloraGrid = LocalFloraGrid.current,
    content: @Composable BoxScope.() -> Unit,
) {
    val boxes = remember(surface) {
        FloraTrellis.boxes.filter { it.platform == FLORA_MOBILE_PLATFORM && it.surface == surface }
    }
    require(boxes.isNotEmpty()) { "No mobile boxes declared for surface \"$surface\"" }
    val boxesById = remember(boxes) { boxes.associateBy { it.id } }
    val rects = remember(grid, boxes) { grid.resolveBoxes(boxes) }
    CompositionLocalProvider(
        LocalFloraGrid provides grid,
        LocalFloraSurface provides surface,
        LocalFloraBoxes provides boxesById,
        LocalFloraBoxRects provides rects,
        LocalFloraBoxOrigin provides null,
        LocalFloraRepeat provides null,
    ) {
        Box(
            modifier = modifier.size(width = grid.frameWidth, height = grid.frameHeight),
            content = content,
        )
    }
}

/**
 * Declared box [id] of the current [TrellisFrame] surface placed at its
 * resolved Trellis rect. Root and nested boxes both resolve through their
 * parent chain; nested composition offsets are converted to the enclosing
 * [TrellisBox] origin, while root boxes stay frame-relative. Inside
 * [TrellisRepeat] content, top-level boxes also receive the row shift. Every
 * box carries `testTag(id)` for UIAutomator.
 */
@Composable
fun TrellisBox(
    id: String,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit = {},
) {
    val surface = LocalFloraSurface.current
        ?: error("TrellisBox(\"$id\") must be placed inside TrellisFrame")
    val rect = LocalFloraBoxRects.current[id]
        ?: error("Box \"$id\" is not declared for mobile surface \"$surface\"")
    val placement = placementFor(
        rect = rect,
        parentOrigin = LocalFloraBoxOrigin.current,
        repeat = LocalFloraRepeat.current,
    )
    Box(
        modifier = modifier
            .offset(x = placement.x.dp, y = placement.y.dp)
            .size(width = rect.width.dp, height = rect.height.dp)
            .testTag(id),
    ) {
        CompositionLocalProvider(LocalFloraBoxOrigin provides BoxOrigin(rect.left, rect.top)) {
            content()
        }
    }
}

/**
 * Declared `overlay`/`decor` box. Overlap is only allowed for declared layers,
 * so the box kind is checked before delegating to [TrellisBox].
 */
@Composable
fun TrellisOverlay(
    id: String,
    modifier: Modifier = Modifier,
    content: @Composable BoxScope.() -> Unit = {},
) {
    val surface = LocalFloraSurface.current
        ?: error("TrellisOverlay(\"$id\") must be placed inside TrellisFrame")
    val box = LocalFloraBoxes.current[id]
        ?: error("Box \"$id\" is not declared for mobile surface \"$surface\"")
    require(box.kind == "overlay" || box.kind == "decor") {
        "Box \"$id\" is declared as \"${box.kind}\", not overlay/decor"
    }
    TrellisBox(id = id, modifier = modifier, content = content)
}

/** Renders [content] only when [visible], for conditional overlays/states. */
@Composable
fun TrellisVisible(visible: Boolean, content: @Composable () -> Unit) {
    if (visible) content()
}
