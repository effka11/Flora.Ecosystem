package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/community.json` to the source community stack:
 * the transparent chrome host, the community card header and the post list
 * viewport down to the frame end, plus the [FloraShellCommunityGrid] constants
 * used by the debug `community` surface.
 */
class FloraShellCommunityGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/community.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `community layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"community\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the community layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `community boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "header"), left = 0, top = 18, right = 0, height = 65)
        assertBox(box(text, "empty"), left = 0, top = 83, right = 0, height = 73)
    }

    @Test
    fun `community layout has full-width content and no heading box`() {
        val text = layoutText()

        assertFalse(text.contains("\"id\": \"heading\""))
        // Three boxes: top_bar, the community card and the post viewport.
        assertEquals(3, Regex("\"id\": \"").findAll(text).count())
        for (id in listOf("header", "empty")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
    }

    @Test
    fun `community grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellCommunityGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val header = box(text, "header")
        assertEquals(header.top, boxes.HEADER_TOP)
        assertEquals(header.height, boxes.HEADER_HEIGHT)
        assertEquals(header.top - boxes.CONTENT_TOP, boxes.HEADER_GAP)

        val empty = box(text, "empty")
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - (header.top + header.height), boxes.EMPTY_GAP)
    }

    @Test
    fun `community boxes land on whole cells`() {
        val boxes = FloraShellCommunityGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(1, boxes.HEADER_GAP)
        assertEquals(90.dp, FloraShellGrid.edge(boxes.HEADER_TOP))
        assertEquals(
            325.dp,
            FloraShellGrid.span(boxes.HEADER_TOP, boxes.HEADER_TOP + boxes.HEADER_HEIGHT - 1),
        )
        assertEquals(415.dp, FloraShellGrid.edge(boxes.HEADER_TOP + boxes.HEADER_HEIGHT))

        assertEquals(0, boxes.EMPTY_GAP)
        assertEquals(415.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            365.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(780.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `community stack stays inside the declared frame`() {
        val boxes = FloraShellCommunityGrid

        assertEquals(156, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT)
        assertTrue(boxes.HEADER_TOP >= boxes.CONTENT_TOP)
        assertEquals(boxes.HEADER_TOP + boxes.HEADER_HEIGHT, boxes.EMPTY_TOP)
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
        assertTrue("box $id is missing in the community layout", match != null)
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
