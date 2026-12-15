package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Pins `design/layout/mobile/contribute.json` to the source contribute stack:
 * the chrome host, the 35 dp tab strip, the lead/note copy boxes and the 45 dp
 * action pill, plus the [FloraShellContributeGrid] constants used by the debug
 * `contribute` surface.
 */
class FloraShellContributeGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/contribute.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `contribute layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"contribute\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the contribute layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `contribute boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "tabs"), left = 0, top = 18, right = 0, height = 7)
        assertBox(box(text, "lead"), left = 0, top = 30, right = 0, height = 11)
        assertBox(box(text, "note"), left = 0, top = 47, right = 0, height = 11)
        assertBox(box(text, "action"), left = 0, top = 64, right = 0, height = 9)
    }

    @Test
    fun `contribute layout has five full-width content boxes in source order`() {
        val text = layoutText()

        val ids = Regex("\"id\": \"([^\"]+)\"").findAll(text)
            .map { it.groupValues[1] }
            .toList()
        assertEquals(listOf("top_bar", "tabs", "lead", "note", "action"), ids)
        for (id in listOf("tabs", "lead", "note", "action")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
    }

    @Test
    fun `contribute grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellContributeGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val tabs = box(text, "tabs")
        assertEquals(tabs.top, boxes.TABS_TOP)
        assertEquals(tabs.height, boxes.TABS_HEIGHT)
        assertEquals(tabs.top - boxes.CONTENT_TOP, boxes.TABS_GAP)

        val lead = box(text, "lead")
        assertEquals(lead.top, boxes.LEAD_TOP)
        assertEquals(lead.height, boxes.LEAD_HEIGHT)
        assertEquals(lead.top - (tabs.top + tabs.height), boxes.LEAD_GAP)

        val note = box(text, "note")
        assertEquals(note.top, boxes.NOTE_TOP)
        assertEquals(note.height, boxes.NOTE_HEIGHT)
        assertEquals(note.top - (lead.top + lead.height), boxes.NOTE_GAP)

        val action = box(text, "action")
        assertEquals(action.top, boxes.ACTION_TOP)
        assertEquals(action.height, boxes.ACTION_HEIGHT)
        assertEquals(action.top - (note.top + note.height), boxes.ACTION_GAP)
    }

    @Test
    fun `contribute boxes land on whole cells`() {
        val boxes = FloraShellContributeGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(1, boxes.TABS_GAP)
        assertEquals(90.dp, FloraShellGrid.edge(boxes.TABS_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(boxes.TABS_TOP, boxes.TABS_TOP + boxes.TABS_HEIGHT - 1),
        )

        assertEquals(5, boxes.LEAD_GAP)
        assertEquals(150.dp, FloraShellGrid.edge(boxes.LEAD_TOP))
        assertEquals(
            55.dp,
            FloraShellGrid.span(boxes.LEAD_TOP, boxes.LEAD_TOP + boxes.LEAD_HEIGHT - 1),
        )

        assertEquals(6, boxes.NOTE_GAP)
        assertEquals(235.dp, FloraShellGrid.edge(boxes.NOTE_TOP))
        assertEquals(
            55.dp,
            FloraShellGrid.span(boxes.NOTE_TOP, boxes.NOTE_TOP + boxes.NOTE_HEIGHT - 1),
        )

        assertEquals(6, boxes.ACTION_GAP)
        assertEquals(320.dp, FloraShellGrid.edge(boxes.ACTION_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.ACTION_TOP, boxes.ACTION_TOP + boxes.ACTION_HEIGHT - 1),
        )
        assertEquals(365.dp, FloraShellGrid.edge(boxes.ACTION_TOP + boxes.ACTION_HEIGHT))
    }

    @Test
    fun `contribute stack stays inside the declared frame`() {
        val boxes = FloraShellContributeGrid

        assertEquals(73, boxes.ACTION_TOP + boxes.ACTION_HEIGHT)
        assertTrue(boxes.ACTION_TOP + boxes.ACTION_HEIGHT <= 156)
        assertTrue(boxes.TABS_TOP >= boxes.CONTENT_TOP)
        assertEquals(boxes.TABS_TOP + boxes.TABS_HEIGHT + boxes.LEAD_GAP, boxes.LEAD_TOP)
        assertEquals(boxes.LEAD_TOP + boxes.LEAD_HEIGHT + boxes.NOTE_GAP, boxes.NOTE_TOP)
        assertEquals(boxes.NOTE_TOP + boxes.NOTE_HEIGHT + boxes.ACTION_GAP, boxes.ACTION_TOP)
    }

    @Test
    fun `contribute tabs box is the 35 dp chip strip`() {
        assertEquals(
            FloraChrome.Metrics.CHIP_STRIP_DP.dp,
            FloraShellGrid.cells(FloraShellContributeGrid.TABS_HEIGHT),
        )
    }

    @Test
    fun `contribute text boxes hold two body lines and action is 45 dp`() {
        // Source description: 15 sp / 22 sp line; both panes wrap to two lines
        // on the 360 dp reference device.
        val twoBodyLines = 44.dp
        assertTrue(
            FloraShellGrid.cells(FloraShellContributeGrid.LEAD_HEIGHT) >= twoBodyLines,
        )
        assertTrue(
            FloraShellGrid.cells(FloraShellContributeGrid.NOTE_HEIGHT) >= twoBodyLines,
        )
        assertEquals(
            45.dp,
            FloraShellGrid.cells(FloraShellContributeGrid.ACTION_HEIGHT),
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
        assertTrue("box $id is missing in the contribute layout", match != null)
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
