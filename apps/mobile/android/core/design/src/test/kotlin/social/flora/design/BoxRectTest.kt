package social.flora.design

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.tokens.FloraTrellis

class BoxRectTest {

    private val grid = FloraGrid.forWindow(360.dp, 780.dp)

    @Test
    fun `not_found boxes resolve to the generated cell rects and expected edges`() {
        val boxes = FloraTrellis.boxes.filter {
            it.platform == FLORA_MOBILE_PLATFORM && it.surface == "not_found"
        }
        assertEquals(3, boxes.size)

        val topBar = resolve(boxes, "top_bar")
        assertEquals(0, topBar.cells.left)
        assertEquals(0, topBar.cells.top)
        assertEquals(71, topBar.cells.right)
        assertEquals(16, topBar.cells.bottom)
        assertEquals(0, topBar.left)
        assertEquals(0, topBar.top)
        assertEquals(360, topBar.right)
        assertEquals(85, topBar.bottom)

        val title = resolve(boxes, "title")
        assertEquals(4, title.cells.left)
        assertEquals(68, title.cells.top)
        assertEquals(67, title.cells.right)
        assertEquals(73, title.cells.bottom)
        assertEquals(20, title.left)
        assertEquals(340, title.top)
        assertEquals(340, title.right)
        assertEquals(370, title.bottom)

        val link = resolve(boxes, "link")
        assertEquals(4, link.cells.left)
        assertEquals(78, link.cells.top)
        assertEquals(67, link.cells.right)
        assertEquals(87, link.cells.bottom)
        assertEquals(20, link.left)
        assertEquals(390, link.top)
        assertEquals(340, link.right)
        assertEquals(440, link.bottom)
    }

    @Test
    fun `every mobile not_found cell matches the generated trellis row`() {
        val boxes = FloraTrellis.boxes.filter {
            it.platform == FLORA_MOBILE_PLATFORM && it.surface == "not_found"
        }
        boxes.forEach { box ->
            val rect = grid.resolveBox(box)
            assertEquals(box.id, box.cellsLeft, rect.cells.left)
            assertEquals(box.id, box.cellsTop, rect.cells.top)
            assertEquals(box.id, box.cellsRight, rect.cells.right)
            assertEquals(box.id, box.cellsBottom, rect.cells.bottom)
        }
    }

    @Test
    fun `per edge nudges shift the resolved edges`() {
        val box = syntheticBox(
            id = "nudged",
            anchorLeft = 4,
            anchorTop = 8,
            anchorRight = 4,
            sizeHeight = 10,
            nudgeLeft = 2,
            nudgeTop = -1,
            nudgeRight = -2,
            nudgeBottom = 1,
        )

        val rect = grid.resolveBox(box)

        assertEquals(CellsRect(4, 8, 67, 17), rect.cells)
        assertEquals(4 * 5 + 2, rect.left)
        assertEquals(8 * 5 - 1, rect.top)
        assertEquals((67 + 1) * 5 - 2, rect.right)
        assertEquals((17 + 1) * 5 + 1, rect.bottom)
    }

    @Test
    fun `parent relative anchors resolve inside the parent cells`() {
        val parent = grid.resolveBox(
            syntheticBox(
                id = "parent",
                anchorLeft = 8,
                anchorTop = 10,
                anchorRight = 8,
                sizeHeight = 20,
            ),
        )
        assertEquals(CellsRect(8, 10, 63, 29), parent.cells)
        assertEquals(40, parent.left)
        assertEquals(50, parent.top)
        assertEquals(320, parent.right)
        assertEquals(150, parent.bottom)

        val child = grid.resolveBox(
            syntheticBox(
                id = "child",
                anchorLeft = 2,
                anchorTop = 3,
                anchorRight = 1,
                sizeHeight = 4,
            ),
            parent = parent,
        )
        assertEquals(CellsRect(10, 13, 62, 16), child.cells)
        assertEquals(50, child.left)
        assertEquals(65, child.top)
        assertEquals(315, child.right)
        assertEquals(85, child.bottom)
        assertEquals(265, child.width)
        assertEquals(20, child.height)
    }

    @Test
    fun `feed nested boxes resolve inside their parents`() {
        val rects = grid.resolveBoxes(mobileBoxes("feed"))

        val topBar = rects.getValue("top_bar")
        assertEquals(CellsRect(0, 0, 71, 16), topBar.cells)
        assertEquals(0, topBar.left)
        assertEquals(0, topBar.top)
        assertEquals(360, topBar.right)
        assertEquals(85, topBar.bottom)

        val menu = rects.getValue("top_bar_menu")
        assertEquals(CellsRect(3, 8, 11, 16), menu.cells)
        assertEquals(15, menu.left)
        assertEquals(40, menu.top)
        assertEquals(60, menu.right)
        assertEquals(85, menu.bottom)

        assertEquals(CellsRect(3, 8, 68, 16), rects.getValue("search_bar").cells)
        assertEquals(CellsRect(4, 10, 7, 14), rects.getValue("search_icon").cells)
        assertEquals(CellsRect(9, 9, 59, 15), rects.getValue("search_input").cells)
        assertEquals(CellsRect(61, 10, 66, 15), rects.getValue("search_clear_button").cells)
    }

    @Test
    fun `repeat template and its subtree resolve inside the template rect`() {
        val rects = grid.resolveBoxes(mobileBoxes("feed"))

        assertEquals(CellsRect(0, 25, 71, 142), rects.getValue("feed_list").cells)

        val template = rects.getValue("post_card")
        assertEquals(CellsRect(0, 25, 71, 80), template.cells)
        assertEquals(0, template.left)
        assertEquals(125, template.top)
        assertEquals(360, template.right)
        assertEquals(405, template.bottom)

        val body = rects.getValue("post_body")
        assertEquals(CellsRect(15, 31, 66, 74), body.cells)
        assertEquals(75, body.left)
        assertEquals(155, body.top)
        assertEquals(335, body.right)
        assertEquals(375, body.bottom)

        assertEquals(CellsRect(15, 31, 66, 39), rects.getValue("post_header").cells)
        assertEquals(CellsRect(15, 32, 34, 35), rects.getValue("post_author").cells)
        assertEquals(CellsRect(58, 31, 66, 39), rects.getValue("post_more_button").cells)
        assertEquals(CellsRect(15, 41, 62, 49), rects.getValue("post_text").cells)
        assertEquals(CellsRect(15, 51, 62, 65), rects.getValue("post_media").cells)
        assertEquals(CellsRect(15, 67, 66, 71), rects.getValue("post_actions").cells)
        assertEquals(CellsRect(15, 67, 25, 71), rects.getValue("post_like").cells)
        assertEquals(CellsRect(55, 67, 66, 71), rects.getValue("post_time").cells)
    }

    @Test
    fun `horizontal repeat template resolves its subtree along the row`() {
        val rects = grid.resolveBoxes(mobileBoxes("settings_security"))

        val strip = rects.getValue("sections_strip")
        val chips = rects.getValue("sections_chips")
        assertEquals(
            CellsRect(strip.cells.left + 3, strip.cells.top, strip.cells.right - 3, strip.cells.top + 6),
            chips.cells,
        )

        val chip = rects.getValue("section_chip")
        assertEquals(
            CellsRect(chips.cells.left, chips.cells.top, chips.cells.left + 20, chips.cells.bottom),
            chip.cells,
        )
        assertEquals(
            CellsRect(chip.cells.left + 4, chip.cells.top + 2, chip.cells.right - 4, chip.cells.top + 4),
            rects.getValue("section_chip_label").cells,
        )
    }

    @Test
    fun `every mobile static cell matches the generated trellis row`() {
        val mobile = FloraTrellis.boxes.filter { it.platform == FLORA_MOBILE_PLATFORM }
        mobile.groupBy { it.surface }.forEach { (surface, boxes) ->
            val rects = grid.resolveBoxes(boxes)
            boxes.forEach { box ->
                val rect = rects.getValue(box.id)
                if (box.cellsLeft != null) {
                    assertEquals("$surface.${box.id}", box.cellsLeft, rect.cells.left)
                    assertEquals("$surface.${box.id}", box.cellsTop, rect.cells.top)
                    assertEquals("$surface.${box.id}", box.cellsRight, rect.cells.right)
                    assertEquals("$surface.${box.id}", box.cellsBottom, rect.cells.bottom)
                }
            }
        }
    }

    @Test
    fun `typed accessors expose the generated boxes`() {
        val menu = FloraTrellis.Mobile.Feed.topBarMenu
        assertEquals("top_bar_menu", menu.id)
        assertEquals("top_bar", menu.parent)
        assertEquals(3, menu.anchorLeft)
        assertEquals(9, menu.sizeWidth)
        assertEquals(menu, FloraTrellis.box(FLORA_MOBILE_PLATFORM, "feed", "top_bar_menu"))

        val notFoundTopBar = FloraTrellis.Mobile.NotFound.topBar
        assertEquals("top_bar", notFoundTopBar.id)
        assertEquals(notFoundTopBar, FloraTrellis.box(FLORA_MOBILE_PLATFORM, "not_found", "top_bar"))
    }

    private fun mobileBoxes(surface: String): List<FloraTrellis.Box> =
        FloraTrellis.boxes.filter { it.platform == FLORA_MOBILE_PLATFORM && it.surface == surface }

    private fun resolve(boxes: List<FloraTrellis.Box>, id: String): BoxRect {
        val box = boxes.firstOrNull { it.id == id }
            ?: error("Missing not_found box: $id")
        return grid.resolveBox(box)
    }

    private fun syntheticBox(
        id: String,
        parent: String? = null,
        anchorLeft: Int? = null,
        anchorTop: Int? = null,
        anchorRight: Int? = null,
        anchorBottom: Int? = null,
        sizeWidth: Int? = null,
        sizeHeight: Int? = null,
        nudgeLeft: Int = 0,
        nudgeTop: Int = 0,
        nudgeRight: Int = 0,
        nudgeBottom: Int = 0,
    ): FloraTrellis.Box = FloraTrellis.Box(
        platform = FLORA_MOBILE_PLATFORM,
        surface = "test",
        id = id,
        parent = parent,
        kind = "content",
        anchorLeft = anchorLeft,
        anchorTop = anchorTop,
        anchorRight = anchorRight,
        anchorBottom = anchorBottom,
        sizeWidth = sizeWidth,
        sizeHeight = sizeHeight,
        gap = 0,
        repeatAxis = null,
        repeatItem = null,
        repeatItemH = null,
        repeatGap = null,
        repeatFill = null,
        nudgeLeft = nudgeLeft,
        nudgeTop = nudgeTop,
        nudgeRight = nudgeRight,
        nudgeBottom = nudgeBottom,
        cellsLeft = null,
        cellsTop = null,
        cellsRight = null,
        cellsBottom = null,
    )
}
