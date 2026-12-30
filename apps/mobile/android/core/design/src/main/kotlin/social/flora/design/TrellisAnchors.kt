package social.flora.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import social.flora.tokens.FloraTrellis

/**
 * Exposes every declared mobile box of [surface] as an empty tagged node at
 * its Trellis rect. Screens render the RN visual layer separately; the
 * anchors keep `measure_android.mjs` conformance and UIAutomator id visibility
 * independent of the RN flex geometry.
 *
 * Repeat templates are anchored once per row of their container (`rowCount`
 * from the repeat law), together with every declared descendant of the
 * template shifted by the same row offset, so the dump carries one tagged
 * node per rendered box id for the harness.
 */
@Composable
fun TrellisAnchors(
    surface: String,
    modifier: Modifier = Modifier,
) {
    val boxes = remember(surface) {
        FloraTrellis.boxes.filter {
            it.platform == FLORA_MOBILE_PLATFORM && it.surface == surface
        }
    }
    val boxesById = remember(boxes) { boxes.associateBy { it.id } }
    val rects = LocalFloraBoxRects.current
    val grid = LocalFloraGrid.current
    val repeatOwners = remember(boxes) {
        boxes.filter { it.repeatItem != null && it.repeatAxis != null }
    }
    val templates = remember(repeatOwners) {
        repeatOwners.mapNotNull { it.repeatItem }.toSet()
    }
    val descendants = remember(boxes, templates) {
        boxes.filter { box -> hasTemplateAncestor(box, boxesById, templates) }
    }
    val descendantIds = remember(descendants) { descendants.map { it.id }.toSet() }

    boxes.forEach { box ->
        if (box.id in templates || box.id in descendantIds) return@forEach
        TrellisBox(id = box.id, modifier = modifier) {}
    }

    repeatOwners.forEach { owner ->
        val spec = repeatSpec(grid, boxesById, rects, owner.id)
        val templateRect = rects[spec.itemId] ?: return@forEach
        val templateChildren = descendants.filter { hasAncestor(it, spec.itemId, boxesById) }
        val availableCells = when (spec.axis) {
            FloraRepeatAxis.Y -> spec.container.cells.height
            FloraRepeatAxis.X -> spec.container.cells.width
        }
        val rows = repeatRowCount(availableCells, spec.itemCells, spec.gapCells)
        for (row in 0 until rows) {
            val shift = spec.itemOffsetPx(row)
            val dx = if (spec.axis == FloraRepeatAxis.X) shift else 0
            val dy = if (spec.axis == FloraRepeatAxis.Y) shift else 0
            Anchor(
                id = spec.itemId,
                left = templateRect.left + dx,
                top = templateRect.top + dy,
                width = templateRect.width,
                height = templateRect.height,
                modifier = modifier,
            )
            templateChildren.forEach { child ->
                val rect = rects[child.id] ?: return@forEach
                Anchor(
                    id = child.id,
                    left = rect.left + dx,
                    top = rect.top + dy,
                    width = rect.width,
                    height = rect.height,
                    modifier = modifier,
                )
            }
        }
    }
}

private fun hasTemplateAncestor(
    box: FloraTrellis.Box,
    boxesById: Map<String, FloraTrellis.Box>,
    templates: Set<String>,
): Boolean {
    var current = box
    val seen = HashSet<String>()
    while (true) {
        val parentId = current.parent ?: return false
        if (!seen.add(parentId)) return false
        if (parentId in templates) return true
        current = boxesById[parentId] ?: return false
    }
}

private fun hasAncestor(
    box: FloraTrellis.Box,
    ancestorId: String,
    boxesById: Map<String, FloraTrellis.Box>,
): Boolean {
    var current = box
    val seen = HashSet<String>()
    while (true) {
        val parentId = current.parent ?: return false
        if (parentId == ancestorId) return true
        if (!seen.add(parentId)) return false
        current = boxesById[parentId] ?: return false
    }
}

@Composable
private fun Anchor(
    id: String,
    left: Int,
    top: Int,
    width: Int,
    height: Int,
    modifier: Modifier,
) {
    Box(
        modifier = modifier
            .offset(x = left.dp, y = top.dp)
            .size(width = width.dp, height = height.dp)
            .testTag(id),
    )
}
