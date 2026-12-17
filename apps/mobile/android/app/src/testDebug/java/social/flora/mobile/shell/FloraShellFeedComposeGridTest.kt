package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/feed_compose.json` to the reworked `feed_compose`
 * trellis geometry and the [FloraShellFeedComposeGrid] constants used by the
 * debug `feed_compose` surface.
 */
class FloraShellFeedComposeGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/feed_compose.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `feed compose layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"feed_compose\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the feed_compose layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `feed compose boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "mode_tab"), left = 0, top = 18, right = 0, height = 7)
        assertBox(box(text, "author"), left = 0, top = 28, right = 0, height = 9)
        assertBox(box(text, "body"), left = 0, top = 37, right = 0, height = 60)
        assertBox(box(text, "error"), left = 0, top = 122, right = 0, height = 10)
        assertBox(box(text, "toolbar"), left = 0, top = 132, right = 0, height = 12)
    }

    @Test
    fun `feed compose layout has six full-width boxes`() {
        val text = layoutText()

        // Six boxes: chrome host, mode tab, author, body, error row and toolbar.
        assertEquals(6, Regex("\"id\": \"").findAll(text).count())
        for (id in listOf("top_bar", "mode_tab", "author", "body", "error", "toolbar")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
        assertFalse(text.contains("\"left\": 4"))
        assertFalse(text.contains("\"right\": 4"))
    }

    @Test
    fun `feed compose grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellFeedComposeGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val modeTab = box(text, "mode_tab")
        assertEquals(modeTab.top, boxes.MODE_TAB_TOP)
        assertEquals(modeTab.height, boxes.MODE_TAB_HEIGHT)
        assertEquals(modeTab.top - boxes.CONTENT_TOP, boxes.MODE_TAB_GAP)
        assertEquals(1, boxes.MODE_TAB_GAP)

        val author = box(text, "author")
        assertEquals(author.top, boxes.AUTHOR_TOP)
        assertEquals(author.height, boxes.AUTHOR_HEIGHT)
        assertEquals(author.top - (modeTab.top + modeTab.height), boxes.AUTHOR_GAP)
        assertEquals(3, boxes.AUTHOR_GAP)

        val body = box(text, "body")
        assertEquals(body.top, boxes.BODY_TOP)
        assertEquals(body.height, boxes.BODY_HEIGHT)
        assertEquals(body.top - (author.top + author.height), boxes.BODY_GAP)
        assertEquals(0, boxes.BODY_GAP)

        val error = box(text, "error")
        assertEquals(error.top, boxes.ERROR_TOP)
        assertEquals(error.height, boxes.ERROR_HEIGHT)
        assertEquals(error.top - (body.top + body.height), boxes.ERROR_GAP)
        assertEquals(25, boxes.ERROR_GAP)

        val toolbar = box(text, "toolbar")
        assertEquals(toolbar.top, boxes.TOOLBAR_TOP)
        assertEquals(toolbar.height, boxes.TOOLBAR_HEIGHT)
        assertEquals(toolbar.top - (error.top + error.height), boxes.TOOLBAR_GAP)
        assertEquals(0, boxes.TOOLBAR_GAP)
    }

    @Test
    fun `feed compose boxes land on whole cells`() {
        val boxes = FloraShellFeedComposeGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(1, boxes.MODE_TAB_GAP)
        assertEquals(90.dp, FloraShellGrid.edge(boxes.MODE_TAB_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(
                boxes.MODE_TAB_TOP,
                boxes.MODE_TAB_TOP + boxes.MODE_TAB_HEIGHT - 1,
            ),
        )
        assertEquals(125.dp, FloraShellGrid.edge(boxes.MODE_TAB_TOP + boxes.MODE_TAB_HEIGHT))

        assertEquals(3, boxes.AUTHOR_GAP)
        assertEquals(140.dp, FloraShellGrid.edge(boxes.AUTHOR_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.AUTHOR_TOP, boxes.AUTHOR_TOP + boxes.AUTHOR_HEIGHT - 1),
        )
        assertEquals(185.dp, FloraShellGrid.edge(boxes.AUTHOR_TOP + boxes.AUTHOR_HEIGHT))

        assertEquals(0, boxes.BODY_GAP)
        assertEquals(185.dp, FloraShellGrid.edge(boxes.BODY_TOP))
        assertEquals(
            300.dp,
            FloraShellGrid.span(boxes.BODY_TOP, boxes.BODY_TOP + boxes.BODY_HEIGHT - 1),
        )
        assertEquals(485.dp, FloraShellGrid.edge(boxes.BODY_TOP + boxes.BODY_HEIGHT))

        assertEquals(25, boxes.ERROR_GAP)
        assertEquals(610.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )
        assertEquals(660.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))

        assertEquals(0, boxes.TOOLBAR_GAP)
        assertEquals(660.dp, FloraShellGrid.edge(boxes.TOOLBAR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(
                boxes.TOOLBAR_TOP,
                boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT - 1,
            ),
        )
        assertEquals(720.dp, FloraShellGrid.edge(boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT))

        // Every box spans the full 72-cell frame width.
        assertEquals(360.dp, FloraShellGrid.span(0, 71))
    }

    @Test
    fun `feed compose stack stays inside the declared frame`() {
        val boxes = FloraShellFeedComposeGrid

        assertTrue(boxes.MODE_TAB_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.AUTHOR_TOP >= boxes.MODE_TAB_TOP + boxes.MODE_TAB_HEIGHT)
        assertTrue(boxes.BODY_TOP >= boxes.AUTHOR_TOP + boxes.AUTHOR_HEIGHT)
        assertTrue(boxes.ERROR_TOP >= boxes.BODY_TOP + boxes.BODY_HEIGHT)
        assertTrue(boxes.TOOLBAR_TOP >= boxes.ERROR_TOP + boxes.ERROR_HEIGHT)
        assertTrue(boxes.ERROR_TOP + boxes.ERROR_HEIGHT <= 156)
        assertTrue(boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT <= 156)
        assertEquals(144, boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT)
    }

    @Test
    fun `feed compose body holds the multiline source editor`() {
        // The source input min height is 1.7 line heights over four lines; the
        // trellis body box is the 60-cell card body and holds the source editor.
        assertEquals(300.dp, FloraShellGrid.cells(FloraShellFeedComposeGrid.BODY_HEIGHT))
        assertTrue(
            FloraShellGrid.cells(FloraShellFeedComposeGrid.BODY_HEIGHT) >= 300.dp,
        )
    }

    @Test
    fun `feed compose error and toolbar end inside the frame`() {
        val boxes = FloraShellFeedComposeGrid

        assertTrue(boxes.ERROR_TOP + boxes.ERROR_HEIGHT <= 156)
        assertTrue(boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT <= 156)
        assertEquals(660.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))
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
        assertTrue("box $id is missing in the feed_compose layout", match != null)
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
