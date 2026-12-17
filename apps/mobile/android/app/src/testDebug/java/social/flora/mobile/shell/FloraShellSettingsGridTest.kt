package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Pins `design/layout/mobile/settings.json` to the source settings hub stack:
 * the chrome host, the 35 dp chip strip and the 620 dp section viewport, plus
 * the [FloraShellSettingsGrid] constants used by the debug `settings` hub.
 */
class FloraShellSettingsGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/settings.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `settings layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"settings\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the settings layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `settings boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "search"), left = 0, top = 18, right = 0, height = 7)
        assertBox(box(text, "sections"), left = 0, top = 25, right = 0, height = 124)
    }

    @Test
    fun `settings layout has three full-width content boxes in source order`() {
        val text = layoutText()

        val ids = Regex("\"id\": \"([^\"]+)\"").findAll(text)
            .map { it.groupValues[1] }
            .toList()
        assertEquals(listOf("top_bar", "search", "sections"), ids)
        for (id in listOf("search", "sections")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
    }

    @Test
    fun `settings boxes do not overlap and stay inside the frame`() {
        val text = layoutText()
        val topBar = box(text, "top_bar")
        val search = box(text, "search")
        val sections = box(text, "sections")

        assertTrue(topBar.top + topBar.height <= search.top)
        assertTrue(search.top + search.height <= sections.top)
        assertTrue(sections.top + sections.height <= 156)
        assertEquals(17, topBar.top + topBar.height)
        assertEquals(25, search.top + search.height)
        assertEquals(149, sections.top + sections.height)
        assertEquals(7, 156 - (sections.top + sections.height))
    }

    @Test
    fun `settings grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellSettingsGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val search = box(text, "search")
        assertEquals(search.top, boxes.SEARCH_TOP)
        assertEquals(search.height, boxes.SEARCH_HEIGHT)
        assertEquals(search.top - boxes.CONTENT_TOP, boxes.SEARCH_GAP)

        val sections = box(text, "sections")
        assertEquals(sections.top, boxes.SECTIONS_TOP)
        assertEquals(sections.height, boxes.SECTIONS_HEIGHT)
        assertEquals(sections.top - (search.top + search.height), boxes.SECTIONS_GAP)

        assertEquals(7, boxes.SECTION_COUNT)
        assertEquals(FloraSettingsSection.entries.size, boxes.SECTION_COUNT)
    }

    @Test
    fun `settings boxes land on whole cells`() {
        val boxes = FloraShellSettingsGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(1, boxes.SEARCH_GAP)
        assertEquals(5.dp, FloraShellGrid.cells(boxes.SEARCH_GAP))
        assertEquals(90.dp, FloraShellGrid.edge(boxes.SEARCH_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(boxes.SEARCH_TOP, boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT - 1),
        )
        assertEquals(125.dp, FloraShellGrid.edge(boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT))

        assertEquals(0, boxes.SECTIONS_GAP)
        assertEquals(125.dp, FloraShellGrid.edge(boxes.SECTIONS_TOP))
        assertEquals(
            620.dp,
            FloraShellGrid.span(boxes.SECTIONS_TOP, boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT - 1),
        )
        assertEquals(745.dp, FloraShellGrid.edge(boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT))

        // Every box spans the full 72-cell frame width.
        assertEquals(360.dp, FloraShellGrid.span(0, 71))
    }

    @Test
    fun `settings search box is the 35 dp chip strip`() {
        assertEquals(
            FloraChrome.Metrics.CHIP_STRIP_DP.dp,
            FloraShellGrid.cells(FloraShellSettingsGrid.SEARCH_HEIGHT),
        )
    }

    @Test
    fun `settings stack stays inside the declared frame`() {
        val boxes = FloraShellSettingsGrid

        assertTrue(boxes.SEARCH_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.SECTIONS_TOP >= boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT)
        assertTrue(boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT <= 156)
        assertEquals(149, boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT)
    }

    @Test
    fun `settings boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellSettingsTags.SEARCH)
        assertEquals("sections", FloraShellSettingsTags.SECTIONS)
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
        assertTrue("box $id is missing in the settings layout", match != null)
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
