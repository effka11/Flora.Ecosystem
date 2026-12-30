package social.flora.design

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.tokens.FloraTrellis

class TrellisRepeatTest {

    private val grid = FloraGrid.forWindow(360.dp, 780.dp)

    private fun boxesFor(surface: String): List<FloraTrellis.Box> =
        FloraTrellis.boxes.filter {
            it.platform == FLORA_MOBILE_PLATFORM && it.surface == surface
        }

    private fun specFor(surface: String, containerId: String): TrellisRepeatSpec {
        val boxes = boxesFor(surface)
        val byId = boxes.associateBy { it.id }
        val rects = grid.resolveBoxes(boxes)
        return repeatSpec(grid, byId, rects, containerId)
    }

    @Test
    fun `vertical feed repeat resolves template and row step`() {
        val spec = specFor("feed", "feed_list")

        assertEquals("feed_list", spec.containerId)
        assertEquals("post_card", spec.itemId)
        assertEquals(FloraRepeatAxis.Y, spec.axis)
        assertEquals(56, spec.itemCells)
        assertEquals(0, spec.gapCells)
        assertEquals(56, spec.stepCells)
        assertEquals(280, spec.stepPx)
        assertEquals(5, spec.k)

        assertEquals(0, spec.itemStartX)
        assertEquals(0, spec.itemStartY)
        assertEquals(0, spec.itemOffsetPx(0))
        assertEquals(280, spec.itemOffsetPx(1))
        assertEquals(560, spec.itemOffsetPx(2))
    }

    @Test
    fun `vertical repeat content size and row span follow count`() {
        val spec = specFor("feed", "feed_list")

        assertEquals(360, spec.container.width)
        assertEquals(590, spec.container.height)
        assertEquals(360, spec.contentWidthPx(3))
        assertEquals(840, spec.contentHeightPx(3))
        assertEquals(168, spec.contentExtentCells(3))
        assertEquals(56, spec.rowSpanCells(1))
        assertEquals(168, spec.rowSpanCells(3))
        assertEquals(0, spec.rowSpanCells(0))
        assertEquals(0 to 0, spec.itemOriginPx(0))
        assertEquals(0 to 280, spec.itemOriginPx(1))
        assertEquals(listOf(0 to 0, 0 to 280, 0 to 560), (0..2).map { spec.itemOriginPx(it) })
    }

    @Test
    fun `horizontal repeat shifts along x and keeps container height`() {
        val spec = specFor("settings", "sections_chips")

        assertEquals("section_chip", spec.itemId)
        assertEquals(FloraRepeatAxis.X, spec.axis)
        assertEquals(21, spec.itemCells)
        assertEquals(0, spec.gapCells)
        assertEquals(105, spec.stepPx)
        assertEquals(0, spec.itemStartX)
        assertEquals(0, spec.itemStartY)
        assertEquals(0, spec.itemOffsetPx(0))
        assertEquals(105, spec.itemOffsetPx(1))
        assertEquals(210, spec.itemOffsetPx(2))
        assertEquals(315, spec.contentWidthPx(3))
        assertEquals(35, spec.contentHeightPx(3))
        assertEquals(63, spec.rowSpanCells(3))
        assertEquals(listOf(0 to 0, 105 to 0, 210 to 0), (0..2).map { spec.itemOriginPx(it) })
    }

    @Test
    fun `repeat gap adds to the row step on both axes`() {
        val containerRect = BoxRect(0, 0, 200, 100, CellsRect(0, 0, 39, 19))
        val itemRectY = BoxRect(0, 0, 200, 50, CellsRect(0, 0, 39, 9))
        val vertical = TrellisRepeatSpec(
            containerId = "list",
            itemId = "row",
            axis = FloraRepeatAxis.Y,
            container = containerRect,
            item = itemRectY,
            itemCells = 10,
            gapCells = 2,
            k = 5,
        )
        assertEquals(12, vertical.stepCells)
        assertEquals(60, vertical.stepPx)
        assertEquals(60, vertical.itemOffsetPx(1))
        assertEquals(180, vertical.itemOffsetPx(3))
        assertEquals(240, vertical.contentExtentPx(4))
        assertEquals(240, vertical.contentHeightPx(4))
        assertEquals(200, vertical.contentWidthPx(4))
        assertEquals(46, vertical.rowSpanCells(4))

        val itemRectX = BoxRect(0, 0, 50, 100, CellsRect(0, 0, 9, 19))
        val horizontal = vertical.copy(axis = FloraRepeatAxis.X, item = itemRectX)
        assertEquals(120, horizontal.itemOffsetPx(2))
        assertEquals(240, horizontal.contentWidthPx(4))
        assertEquals(100, horizontal.contentHeightPx(4))
        assertEquals(120 to 0, horizontal.itemOriginPx(2))
    }

    @Test
    fun `placement shifts only top-level repeat boxes and nests descendants relative to the item`() {
        val boxes = boxesFor("feed")
        val rects = grid.resolveBoxes(boxes)
        val item = rects.getValue("post_card")
        val body = rects.getValue("post_body")
        val repeat = RepeatContext(
            container = rects.getValue("feed_list"),
            axis = FloraRepeatAxis.Y,
            index = 2,
            shiftPx = 2 * 280,
        )

        val itemPlacement = placementFor(item, parentOrigin = null, repeat = repeat)
        assertEquals(0, itemPlacement.x)
        assertEquals(560, itemPlacement.y)

        val bodyPlacement = placementFor(
            body,
            parentOrigin = BoxOrigin(item.left, item.top),
            repeat = repeat,
        )
        assertEquals(75, bodyPlacement.x)
        assertEquals(30, bodyPlacement.y)

        val rootPlacement = placementFor(rects.getValue("top_bar"), parentOrigin = null, repeat = null)
        assertEquals(0, rootPlacement.x)
        assertEquals(0, rootPlacement.y)
    }

    @Test
    fun `horizontal repeat placement shifts top-level boxes along x only`() {
        val boxes = boxesFor("settings")
        val rects = grid.resolveBoxes(boxes)
        val item = rects.getValue("section_chip")
        val repeat = RepeatContext(
            container = rects.getValue("sections_chips"),
            axis = FloraRepeatAxis.X,
            index = 2,
            shiftPx = 2 * 105,
        )

        val placement = placementFor(item, parentOrigin = null, repeat = repeat)
        assertEquals(210, placement.x)
        assertEquals(0, placement.y)
    }

    @Test
    fun `row count follows the floored repeat rule`() {
        assertEquals(0, repeatRowCount(0, 56, 0))
        assertEquals(0, repeatRowCount(-5, 56, 0))
        assertEquals(1, repeatRowCount(56, 56, 0))
        assertEquals(1, repeatRowCount(111, 56, 0))
        assertEquals(2, repeatRowCount(112, 56, 0))
        assertEquals(3, repeatRowCount(168, 56, 0))

        assertEquals(3, repeatRowCount(34, 10, 2))
        assertEquals(2, repeatRowCount(33, 10, 2))
        assertEquals(1, repeatRowCount(11, 10, 2))
        assertEquals(1, repeatRowCount(10, 10, 2))
        assertEquals(0, repeatRowCount(9, 10, 2))
    }

    @Test
    fun `invalid repeat inputs are rejected`() {
        val spec = specFor("feed", "feed_list")
        assertThrows(IllegalArgumentException::class.java) { spec.itemOffsetPx(-1) }
        assertThrows(IllegalArgumentException::class.java) { spec.contentExtentCells(-1) }
        assertThrows(IllegalArgumentException::class.java) { spec.rowSpanCells(-1) }

        assertThrows(IllegalArgumentException::class.java) { repeatRowCount(100, 0, 0) }
        assertThrows(IllegalArgumentException::class.java) { repeatRowCount(100, 10, -1) }

        val boxes = boxesFor("feed").associateBy { it.id }
        val rects = grid.resolveBoxes(boxesFor("feed"))
        assertTrue(boxes.containsKey("top_bar"))
        assertThrows(IllegalStateException::class.java) {
            repeatSpec(grid, boxes, rects, "top_bar")
        }
        assertThrows(IllegalStateException::class.java) {
            repeatSpec(grid, boxes, rects, "missing")
        }
    }
}
