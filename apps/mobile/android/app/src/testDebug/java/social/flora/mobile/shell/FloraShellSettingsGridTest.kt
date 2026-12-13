package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/settings.json` to the mobile frame, the repeat
 * declaration of the `sections` container and the [FloraShellSettingsGrid]
 * constants used by the debug `settings` hub.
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
        assertBox(box(text, "sections"), left = 4, top = 22, right = 4, height = 131)

        assertTrue(
            "the sections container must repeat the section template down the y axis",
            text.contains(
                "\"repeat\": { \"axis\": \"y\", \"item\": \"section\", " +
                    "\"item_h\": 17, \"gap\": 2, \"fill\": false }",
            ),
        )
        assertTrue(
            "the section template must span the sections container",
            text.contains(
                "{ \"id\": \"section\", \"parent\": \"sections\", \"kind\": \"content\", " +
                    "\"anchor\": { \"left\": 0, \"right\": 0 }, \"size\": { \"h\": 17 } }",
            ),
        )
    }

    @Test
    fun `settings grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellSettingsGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val sections = box(text, "sections")
        assertEquals(sections.left, boxes.INSET_LEFT)
        assertEquals(sections.right, boxes.INSET_RIGHT)
        assertEquals(sections.top, boxes.SECTIONS_TOP)
        assertEquals(sections.height, boxes.SECTIONS_HEIGHT)
        assertEquals(sections.top - boxes.CONTENT_TOP, boxes.SECTIONS_GAP)

        assertEquals(17, boxes.SECTION_HEIGHT)
        assertEquals(2, boxes.SECTION_GAP)
        assertEquals(7, boxes.SECTION_COUNT)
        assertEquals(FloraSettingsSection.entries.size, boxes.SECTION_COUNT)
    }

    @Test
    fun `settings rows fill the declared sections box`() {
        val boxes = FloraShellSettingsGrid

        assertEquals(
            boxes.SECTIONS_HEIGHT,
            boxes.SECTION_COUNT * boxes.SECTION_HEIGHT +
                (boxes.SECTION_COUNT - 1) * boxes.SECTION_GAP,
        )
        assertEquals(133, boxes.SECTIONS_HEIGHT + boxes.SECTION_GAP)
        assertEquals(
            (boxes.SECTIONS_HEIGHT + boxes.SECTION_GAP) / (boxes.SECTION_HEIGHT + boxes.SECTION_GAP),
            boxes.SECTION_COUNT,
        )
    }

    @Test
    fun `settings boxes land on whole cells`() {
        val boxes = FloraShellSettingsGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.SECTIONS_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.SECTIONS_TOP))
        assertEquals(
            655.dp,
            FloraShellGrid.span(boxes.SECTIONS_TOP, boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT - 1),
        )
        assertEquals(765.dp, FloraShellGrid.edge(boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT))

        assertEquals(10.dp, FloraShellGrid.cells(boxes.SECTION_GAP))
        assertEquals(
            680.dp,
            FloraShellGrid.edge(
                boxes.SECTIONS_TOP +
                    (boxes.SECTION_COUNT - 1) * (boxes.SECTION_HEIGHT + boxes.SECTION_GAP),
            ),
        )
        assertEquals(
            765.dp,
            FloraShellGrid.edge(
                boxes.SECTIONS_TOP +
                    (boxes.SECTION_COUNT - 1) * (boxes.SECTION_HEIGHT + boxes.SECTION_GAP) +
                    boxes.SECTION_HEIGHT,
            ),
        )
    }

    @Test
    fun `settings stack stays inside the declared frame`() {
        val boxes = FloraShellSettingsGrid

        assertTrue(boxes.SECTIONS_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.SECTIONS_TOP + boxes.SECTIONS_HEIGHT <= 156)
    }

    @Test
    fun `settings boxes carry their layout ids as test tags`() {
        assertEquals("sections", FloraShellSettingsTags.SECTIONS)
        assertEquals("section", FloraShellSettingsTags.SECTION)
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
