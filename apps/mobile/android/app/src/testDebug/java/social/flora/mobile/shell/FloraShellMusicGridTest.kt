package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/music.json` to the `feed`/`people` grid geometry
 * and the [FloraShellMusicGrid] constants used by the debug `music` surface.
 */
class FloraShellMusicGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/music.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `music layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"music\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the music layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `music boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "search"), left = 4, top = 22, right = 4, height = 15)
        assertBox(box(text, "tabs"), left = 4, top = 40, right = 4, height = 12)
        assertBox(box(text, "empty"), left = 4, top = 55, right = 4, height = 24)
    }

    @Test
    fun `music grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellMusicGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val search = box(text, "search")
        assertEquals(search.left, boxes.INSET_LEFT)
        assertEquals(search.right, boxes.INSET_RIGHT)
        assertEquals(search.top, boxes.SEARCH_TOP)
        assertEquals(search.height, boxes.SEARCH_HEIGHT)
        assertEquals(search.top - boxes.CONTENT_TOP, boxes.SEARCH_GAP)

        val tabs = box(text, "tabs")
        assertEquals(tabs.top, boxes.TABS_TOP)
        assertEquals(tabs.height, boxes.TABS_HEIGHT)
        assertEquals(tabs.top - (search.top + search.height), boxes.TABS_GAP)

        val empty = box(text, "empty")
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - (tabs.top + tabs.height), boxes.EMPTY_GAP)
    }

    @Test
    fun `music boxes land on whole cells`() {
        val boxes = FloraShellMusicGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.SEARCH_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.SEARCH_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.SEARCH_TOP, boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT - 1),
        )

        assertEquals(3, boxes.TABS_GAP)
        assertEquals(200.dp, FloraShellGrid.edge(boxes.TABS_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.TABS_TOP, boxes.TABS_TOP + boxes.TABS_HEIGHT - 1),
        )

        assertEquals(3, boxes.EMPTY_GAP)
        assertEquals(275.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(395.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `music stack stays inside the declared frame`() {
        val boxes = FloraShellMusicGrid

        assertTrue(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT <= 156)
        assertTrue(boxes.SEARCH_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.TABS_TOP >= boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT)
        assertTrue(boxes.EMPTY_TOP >= boxes.TABS_TOP + boxes.TABS_HEIGHT)
    }

    @Test
    fun `music empty box holds four body lines`() {
        // The longest source empty state wraps to three lines at the 320dp
        // reference width; Material 3 bodyLarge line height is 24dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellMusicGrid.EMPTY_HEIGHT) >= 96.dp,
        )
    }

    private fun layoutText(): String {
        assertTrue(
            "missing ${layoutFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            layoutFile.isFile,
        )
        return layoutFile.readText()
    }

    private fun box(text: String, id: String): Box {
        val match = Regex(
            "\"id\": \"$id\".*?\"left\": (\\d+), \"top\": (\\d+), \"right\": (\\d+).*?\"h\": (\\d+)",
            RegexOption.DOT_MATCHES_ALL,
        ).find(text)
        assertTrue("box $id is missing in the music layout", match != null)
        val (left, top, right, height) = match!!.destructured
        return Box(left.toInt(), top.toInt(), right.toInt(), height.toInt())
    }

    private fun assertBox(expected: Box, left: Int, top: Int, right: Int, height: Int) {
        assertEquals(left, expected.left)
        assertEquals(top, expected.top)
        assertEquals(right, expected.right)
        assertEquals(height, expected.height)
    }
}
