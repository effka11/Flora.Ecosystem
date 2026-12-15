package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/messages_thread.json` to the `messages_thread` grid
 * geometry and the [FloraShellMessagesThreadGrid] constants used by the debug
 * `messages_thread` surface: the chrome host, the full-width message list
 * viewport and the composer strip above the navigation inset.
 */
class FloraShellMessagesThreadGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/messages_thread.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `messages thread layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"messages_thread\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the messages_thread layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `messages thread boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "empty"), left = 0, top = 18, right = 0, height = 113)
        assertBox(box(text, "composer"), left = 0, top = 131, right = 0, height = 15)
    }

    @Test
    fun `messages thread layout has three full-width boxes`() {
        val text = layoutText()

        assertFalse(text.contains("\"id\": \"search\""))
        assertFalse(text.contains("\"id\": \"tabs\""))
        // Three boxes: top_bar, the list viewport and the composer strip.
        assertEquals(3, Regex("\"id\": \"").findAll(text).count())
        for (id in listOf("empty", "composer")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
    }

    @Test
    fun `messages thread grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellMessagesThreadGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val empty = box(text, "empty")
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - boxes.CONTENT_TOP, boxes.EMPTY_GAP)

        val composer = box(text, "composer")
        assertEquals(composer.top, boxes.COMPOSER_TOP)
        assertEquals(composer.height, boxes.COMPOSER_HEIGHT)
        assertEquals(composer.top - (empty.top + empty.height), boxes.COMPOSER_GAP)
    }

    @Test
    fun `messages thread boxes land on whole cells`() {
        val boxes = FloraShellMessagesThreadGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(1, boxes.EMPTY_GAP)
        assertEquals(90.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            565.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(655.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))

        assertEquals(0, boxes.COMPOSER_GAP)
        assertEquals(655.dp, FloraShellGrid.edge(boxes.COMPOSER_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(
                boxes.COMPOSER_TOP,
                boxes.COMPOSER_TOP + boxes.COMPOSER_HEIGHT - 1,
            ),
        )
        assertEquals(730.dp, FloraShellGrid.edge(boxes.COMPOSER_TOP + boxes.COMPOSER_HEIGHT))
        assertEquals(0.dp, FloraShellGrid.cells(boxes.COMPOSER_GAP))
    }

    @Test
    fun `messages thread list viewport fills the space above the composer`() {
        val boxes = FloraShellMessagesThreadGrid

        assertEquals(boxes.COMPOSER_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT)
        assertTrue(boxes.EMPTY_TOP >= boxes.CONTENT_TOP)
        assertTrue(FloraShellGrid.cells(boxes.EMPTY_HEIGHT) >= 96.dp)
    }

    @Test
    fun `messages thread composer anchors above the navigation inset`() {
        val boxes = FloraShellMessagesThreadGrid

        // SM-S931B: 780 dp frame, 48 dp 3-button navigation inset; the composer
        // bottom edge stays on the 730 dp cell line, two dp above the inset.
        assertTrue(FloraShellGrid.edge(boxes.COMPOSER_TOP + boxes.COMPOSER_HEIGHT) <= 732.dp)
        assertTrue(boxes.EMPTY_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.COMPOSER_TOP >= boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT)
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
        assertTrue("box $id is missing in the messages_thread layout", match != null)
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
