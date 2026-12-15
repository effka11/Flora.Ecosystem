package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Pins `design/layout/mobile/communities.json` to the source communities stack:
 * the chrome host, one 35 dp swap row and the list viewport down to the frame
 * end, plus the [FloraShellCommunitiesGrid] constants used by the debug
 * `communities` surface.
 */
class FloraShellCommunitiesGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/communities.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `communities layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"communities\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the communities layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `communities boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "search"), left = 0, top = 18, right = 0, height = 7)
        assertBox(box(text, "empty"), left = 0, top = 25, right = 0, height = 131)
    }

    @Test
    fun `communities layout has one full-width swap row and no tabs box`() {
        val text = layoutText()

        assertFalse(text.contains("\"id\": \"tabs\""))
        // Three boxes: top_bar, the swap row and the list viewport.
        assertEquals(3, Regex("\"id\": \"").findAll(text).count())
        for (id in listOf("search", "empty")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
    }

    @Test
    fun `communities grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellCommunitiesGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val search = box(text, "search")
        assertEquals(search.top, boxes.SEARCH_TOP)
        assertEquals(search.height, boxes.SEARCH_HEIGHT)
        assertEquals(search.top - boxes.CONTENT_TOP, boxes.SEARCH_GAP)

        val empty = box(text, "empty")
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - (search.top + search.height), boxes.EMPTY_GAP)
    }

    @Test
    fun `communities boxes land on whole cells`() {
        val boxes = FloraShellCommunitiesGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(1, boxes.SEARCH_GAP)
        assertEquals(90.dp, FloraShellGrid.edge(boxes.SEARCH_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(boxes.SEARCH_TOP, boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT - 1),
        )

        assertEquals(0, boxes.EMPTY_GAP)
        assertEquals(125.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            655.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(780.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `communities stack stays inside the declared frame`() {
        val boxes = FloraShellCommunitiesGrid

        assertEquals(156, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT)
        assertTrue(boxes.SEARCH_TOP >= boxes.CONTENT_TOP)
        assertEquals(boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT, boxes.EMPTY_TOP)
    }

    @Test
    fun `communities search box is the 35 dp swap row`() {
        assertEquals(
            FloraChrome.Metrics.CHIP_STRIP_DP.dp,
            FloraShellGrid.cells(FloraShellCommunitiesGrid.SEARCH_HEIGHT),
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
        assertTrue("box $id is missing in the communities layout", match != null)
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
