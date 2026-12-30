package social.flora.design

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.ceil
import kotlin.math.roundToInt
import social.flora.tokens.FloraDesignTokens
import social.flora.tokens.FloraGridTemplate
import social.flora.tokens.FloraTrellis

/** Authored mobile layouts use the reference frame of 72 x 156 fine cells. */
const val FLORA_REFERENCE_COLS: Int = 72
const val FLORA_REFERENCE_ROWS: Int = 156

/** Inclusive fine-cell rectangle relative to the frame origin. */
@Immutable
data class CellsRect(
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
) {
    val width: Int get() = right - left + 1
    val height: Int get() = bottom - top + 1

    fun contains(other: CellsRect): Boolean =
        other.left >= left &&
            other.top >= top &&
            other.right <= right &&
            other.bottom <= bottom
}

/**
 * Resolved box edges in dp (sPx) relative to the frame origin.
 *
 * [right] and [bottom] are exclusive far edges, matching the Trellis resolver:
 * `near = nearCell * k + nudgeNear`, `far = (farCell + 1) * k + nudgeFar`.
 * [cells] keeps the inclusive fine-cell bounds the edges were derived from,
 * so children can anchor relative to a nudged parent without losing the cell grid.
 */
@Immutable
data class BoxRect(
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
    val cells: CellsRect,
) {
    val width: Int get() = right - left
    val height: Int get() = bottom - top
}

/**
 * Runtime grid state of a mobile surface (ADR-28, `documents/design/client_trellis.md`).
 *
 * The fine step is `k = GRID_FINE_PX * s` dp and stays an integer for every
 * mobile template in [FloraDesignTokens.GRID_MOBILE_TEMPLATES]. Cell edges and
 * spans are integer arithmetic; conversion to [Dp] happens only at the edges
 * of the API.
 */
@Immutable
data class FloraGrid(
    val template: FloraGridTemplate,
    val cols: Int = FLORA_REFERENCE_COLS,
    val rows: Int = FLORA_REFERENCE_ROWS,
) {
    val k: Int = (FloraDesignTokens.GRID_FINE_PX * template.scale).roundToInt()

    init {
        require(cols > 0) { "grid cols must be positive: $cols" }
        require(rows > 0) { "grid rows must be positive: $rows" }
        require(k > 0) { "fine cell step must be positive: $k" }
    }

    /** Template scale `s` (`k = 5 * s`). */
    val s: Double get() = template.scale

    /** Fine-cell step in dp. */
    val kDp: Dp get() = k.dp

    val frameWidthPx: Int get() = cols * k
    val frameHeightPx: Int get() = rows * k
    val frameWidth: Dp get() = frameWidthPx.dp
    val frameHeight: Dp get() = frameHeightPx.dp

    /** Length of [count] fine cells. */
    fun cells(count: Int): Dp {
        require(count >= 0) { "cell count must be non-negative: $count" }
        return (count * k).dp
    }

    /** Near edge of the cell range that starts at [cell]. */
    fun edge(cell: Int): Dp = cells(cell)

    /** Extent of the inclusive cell range [near]..[far]: `far - near + 1` cells. */
    fun span(near: Int, far: Int): Dp {
        require(far >= near) { "far cell $far precedes near cell $near" }
        return cells(far - near + 1)
    }

    /**
     * Resolves a declared [FloraTrellis.Box] against the frame (when [parent]
     * is null) or against the parent's resolved rect.
     */
    fun resolveBox(box: FloraTrellis.Box, parent: BoxRect? = null): BoxRect {
        val parentCells = parent?.cells ?: CellsRect(0, 0, cols - 1, rows - 1)
        val horizontal = resolveAxis(
            box = box,
            axis = "horizontal",
            nearAnchor = box.anchorLeft,
            farAnchor = box.anchorRight,
            size = box.sizeWidth,
            nudgeNear = box.nudgeLeft,
            nudgeFar = box.nudgeRight,
            parentNear = parentCells.left,
            parentFar = parentCells.right,
        )
        val vertical = resolveAxis(
            box = box,
            axis = "vertical",
            nearAnchor = box.anchorTop,
            farAnchor = box.anchorBottom,
            size = box.sizeHeight,
            nudgeNear = box.nudgeTop,
            nudgeFar = box.nudgeBottom,
            parentNear = parentCells.top,
            parentFar = parentCells.bottom,
        )
        return BoxRect(
            left = horizontal.near,
            top = vertical.near,
            right = horizontal.far,
            bottom = vertical.far,
            cells = CellsRect(
                left = horizontal.nearCell,
                top = vertical.nearCell,
                right = horizontal.farCell,
                bottom = vertical.farCell,
            ),
        )
    }

    /**
     * Resolves every declared box of one surface, parents before children.
     *
     * A nested box anchors inside its parent's resolved cells. A repeat
     * template is placed at the first row of the repeating box: its repeat
     * axis starts at the parent's near edge with `item_h` cells, because live
     * row offsets belong to the repeating container.
     */
    fun resolveBoxes(boxes: List<FloraTrellis.Box>): Map<String, BoxRect> {
        val byId = LinkedHashMap<String, FloraTrellis.Box>(boxes.size)
        boxes.forEach { box ->
            require(byId.put(box.id, box) == null) { "Duplicate box \"${box.id}\"" }
        }
        val repeatByTemplate = HashMap<String, FloraTrellis.Box>()
        boxes.forEach { box ->
            val item = box.repeatItem
            if (item != null && box.repeatAxis != null) {
                repeatByTemplate[item] = box
            }
        }
        val resolved = LinkedHashMap<String, BoxRect>(boxes.size)
        val resolving = HashSet<String>()
        fun resolve(id: String): BoxRect {
            val cached = resolved[id]
            if (cached != null) return cached
            val box = byId[id] ?: error("Box \"$id\" is not declared")
            require(resolving.add(id)) { "Box \"$id\" participates in a parent cycle" }
            val parent = box.parent
            val parentRect = if (parent != null) resolve(parent) else null
            val owner = repeatByTemplate[box.id]
            val effective = if (owner != null) repeatTemplateBox(box, owner) else box
            val rect = resolveBox(effective, parentRect)
            resolving.remove(id)
            resolved[id] = rect
            return rect
        }
        boxes.forEach { box -> resolve(box.id) }
        return resolved
    }

    private fun repeatTemplateBox(
        template: FloraTrellis.Box,
        owner: FloraTrellis.Box,
    ): FloraTrellis.Box {
        val itemH = owner.repeatItemH
            ?: error("Repeat owner \"${owner.id}\" has no item height")
        return when (owner.repeatAxis) {
            "x" -> template.copy(anchorLeft = 0, anchorRight = null, sizeWidth = itemH)
            "y" -> template.copy(anchorTop = 0, anchorBottom = null, sizeHeight = itemH)
            else -> throw IllegalArgumentException(
                "Box \"${owner.id}\" repeat axis must be \"x\" or \"y\": ${owner.repeatAxis}",
            )
        }
    }

    private fun resolveAxis(
        box: FloraTrellis.Box,
        axis: String,
        nearAnchor: Int?,
        farAnchor: Int?,
        size: Int?,
        nudgeNear: Int,
        nudgeFar: Int,
        parentNear: Int,
        parentFar: Int,
    ): AxisEdges {
        val nearCell: Int
        val farCell: Int
        when {
            nearAnchor != null && farAnchor != null && size == null -> {
                nearCell = parentNear + nearAnchor
                farCell = parentFar - farAnchor
            }
            nearAnchor != null && farAnchor == null && size != null -> {
                require(size >= 1) { "Box \"${box.id}\" $axis size must be positive: $size" }
                nearCell = parentNear + nearAnchor
                farCell = nearCell + size - 1
            }
            else -> throw IllegalArgumentException(
                "Box \"${box.id}\" $axis needs near+far anchors or a near anchor with size",
            )
        }
        require(farCell >= nearCell) {
            "Box \"${box.id}\" $axis resolves to inverted cells $nearCell..$farCell"
        }
        return AxisEdges(
            nearCell = nearCell,
            farCell = farCell,
            near = nearCell * k + nudgeNear,
            far = (farCell + 1) * k + nudgeFar,
        )
    }

    private data class AxisEdges(
        val nearCell: Int,
        val farCell: Int,
        val near: Int,
        val far: Int,
    )

    companion object {
        /** Selects the mobile template by short side from the generated token list. */
        fun forShortSide(shortSide: Int): FloraGrid = FloraGrid(selectTemplate(shortSide))

        /**
         * Builds the live grid for a window: template from the short side,
         * frame `ceil(span / k)` in fine cells so the frame always covers the window.
         */
        fun forWindow(width: Dp, height: Dp): FloraGrid {
            val template = selectTemplate(minOf(width.value, height.value).roundToInt())
            val step = (FloraDesignTokens.GRID_FINE_PX * template.scale).roundToInt()
            val cols = maxOf(1, ceil(width.value / step).toInt())
            val rows = maxOf(1, ceil(height.value / step).toInt())
            return FloraGrid(template = template, cols = cols, rows = rows)
        }

        private fun selectTemplate(shortSide: Int): FloraGridTemplate {
            val templates = FloraDesignTokens.GRID_MOBILE_TEMPLATES
            return templates
                .filter { shortSide >= it.minShortSide }
                .maxByOrNull { it.minShortSide }
                ?: templates.first()
        }
    }
}

/** Default grid for standalone previews; the shell provides the live one. */
val LocalFloraGrid = staticCompositionLocalOf { FloraGrid.forShortSide(0) }
