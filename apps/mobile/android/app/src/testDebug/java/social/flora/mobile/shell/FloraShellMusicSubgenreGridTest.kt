package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/music_subgenre.json` to the `music_subgenre`
 * detail grid geometry and the [FloraShellMusicSubgenreGrid] constants used by
 * the debug `music_subgenre` surface.
 */
class FloraShellMusicSubgenreGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/music_subgenre.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `music subgenre layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"music_subgenre\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the music_subgenre layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `music subgenre boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "flow"), left = 4, top = 22, right = 4, height = 24)
        assertBox(box(text, "empty"), left = 4, top = 49, right = 4, height = 24)
    }

    @Test
    fun `music subgenre grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellMusicSubgenreGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val flow = box(text, "flow")
        assertEquals(flow.left, boxes.INSET_LEFT)
        assertEquals(flow.right, boxes.INSET_RIGHT)
        assertEquals(flow.top, boxes.FLOW_TOP)
        assertEquals(flow.height, boxes.FLOW_HEIGHT)
        assertEquals(flow.top - boxes.CONTENT_TOP, boxes.FLOW_GAP)

        val empty = box(text, "empty")
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - (flow.top + flow.height), boxes.EMPTY_GAP)
    }

    @Test
    fun `music subgenre boxes land on whole cells`() {
        val boxes = FloraShellMusicSubgenreGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.FLOW_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.FLOW_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.FLOW_TOP, boxes.FLOW_TOP + boxes.FLOW_HEIGHT - 1),
        )
        assertEquals(230.dp, FloraShellGrid.edge(boxes.FLOW_TOP + boxes.FLOW_HEIGHT))

        assertEquals(3, boxes.EMPTY_GAP)
        assertEquals(245.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(365.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `music subgenre stack stays inside the declared frame`() {
        val boxes = FloraShellMusicSubgenreGrid

        assertTrue(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT <= 156)
        assertTrue(boxes.FLOW_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.EMPTY_TOP >= boxes.FLOW_TOP + boxes.FLOW_HEIGHT)
    }

    @Test
    fun `music subgenre empty box holds four body lines`() {
        // The source tracks empty text fits one line; Material 3 bodyLarge line
        // height is 24dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellMusicSubgenreGrid.EMPTY_HEIGHT) >= 96.dp,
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
        assertTrue("box $id is missing in the music_subgenre layout", match != null)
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
