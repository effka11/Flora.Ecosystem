package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/profile_username.json` to the `profile_username`
 * grid geometry and the [FloraShellProfileUsernameGrid] constants used by the
 * debug `profile_username` surface.
 */
class FloraShellProfileUsernameGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/profile_username.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `profile username layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"profile_username\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the profile_username layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `profile username boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "header"), left = 4, top = 22, right = 4, height = 28)
        assertBox(box(text, "heading"), left = 4, top = 53, right = 4, height = 12)
        assertBox(box(text, "empty"), left = 4, top = 68, right = 4, height = 24)
    }

    @Test
    fun `profile username grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellProfileUsernameGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val header = box(text, "header")
        assertEquals(header.left, boxes.INSET_LEFT)
        assertEquals(header.right, boxes.INSET_RIGHT)
        assertEquals(header.top, boxes.HEADER_TOP)
        assertEquals(header.height, boxes.HEADER_HEIGHT)
        assertEquals(header.top - boxes.CONTENT_TOP, boxes.HEADER_GAP)

        val heading = box(text, "heading")
        assertEquals(heading.top, boxes.HEADING_TOP)
        assertEquals(heading.height, boxes.HEADING_HEIGHT)
        assertEquals(heading.top - (header.top + header.height), boxes.HEADING_GAP)

        val empty = box(text, "empty")
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - (heading.top + heading.height), boxes.EMPTY_GAP)
    }

    @Test
    fun `profile username boxes land on whole cells`() {
        val boxes = FloraShellProfileUsernameGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.HEADER_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.HEADER_TOP))
        assertEquals(
            140.dp,
            FloraShellGrid.span(boxes.HEADER_TOP, boxes.HEADER_TOP + boxes.HEADER_HEIGHT - 1),
        )
        assertEquals(250.dp, FloraShellGrid.edge(boxes.HEADER_TOP + boxes.HEADER_HEIGHT))

        assertEquals(3, boxes.HEADING_GAP)
        assertEquals(265.dp, FloraShellGrid.edge(boxes.HEADING_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(
                boxes.HEADING_TOP,
                boxes.HEADING_TOP + boxes.HEADING_HEIGHT - 1,
            ),
        )
        assertEquals(
            325.dp,
            FloraShellGrid.edge(boxes.HEADING_TOP + boxes.HEADING_HEIGHT),
        )

        assertEquals(3, boxes.EMPTY_GAP)
        assertEquals(340.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(460.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `profile username stack stays inside the declared frame`() {
        val boxes = FloraShellProfileUsernameGrid

        assertTrue(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT <= 156)
        assertTrue(boxes.HEADER_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.HEADING_TOP >= boxes.HEADER_TOP + boxes.HEADER_HEIGHT)
        assertTrue(boxes.EMPTY_TOP >= boxes.HEADING_TOP + boxes.HEADING_HEIGHT)
    }

    @Test
    fun `profile username empty box holds four body lines`() {
        // The source posts empty text fits one line, and the same 24-cell box
        // keeps room for the residual post list; Material 3 bodyLarge line
        // height is 24dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellProfileUsernameGrid.EMPTY_HEIGHT) >= 96.dp,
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
        assertTrue("box $id is missing in the profile_username layout", match != null)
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
