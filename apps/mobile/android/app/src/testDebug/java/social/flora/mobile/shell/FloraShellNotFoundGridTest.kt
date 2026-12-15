package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the frozen `design/layout/mobile/not_found.json` layout to the source
 * auxiliary stack of `apps/mobile/app/+not-found.tsx`: the chrome host, the
 * title box and the link box, plus the [FloraShellGrid.NotFound] constants and
 * the [FloraShellNotFoundSpec] content fit. The layout file is not changed by
 * the parity wave.
 */
class FloraShellNotFoundGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/not_found.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `not found layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"not_found\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the not_found layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `not found boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "title"), left = 4, top = 68, right = 4, height = 6)
        assertBox(box(text, "link"), left = 4, top = 78, right = 4, height = 10)
    }

    @Test
    fun `not found layout has exactly the three declared boxes in order`() {
        val text = layoutText()

        val ids = Regex("\"id\": \"([^\"]+)\"").findAll(text)
            .map { it.groupValues[1] }
            .toList()
        assertEquals(listOf("top_bar", "title", "link"), ids)
        assertEquals(3, Regex("\"id\": \"").findAll(text).count())
    }

    @Test
    fun `not found grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellGrid.NotFound

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val title = box(text, "title")
        assertEquals(title.left, boxes.INSET_LEFT)
        assertEquals(title.right, boxes.INSET_RIGHT)
        assertEquals(title.top, boxes.TITLE_TOP)
        assertEquals(title.height, boxes.TITLE_HEIGHT)
        assertEquals(title.top - boxes.CONTENT_TOP, boxes.TITLE_GAP)

        val link = box(text, "link")
        assertEquals(link.left, boxes.INSET_LEFT)
        assertEquals(link.right, boxes.INSET_RIGHT)
        assertEquals(link.top, boxes.LINK_TOP)
        assertEquals(link.height, boxes.LINK_HEIGHT)
        assertEquals(link.top - (title.top + title.height), boxes.LINK_GAP)
    }

    @Test
    fun `not found boxes land on whole cells and stay centred`() {
        val boxes = FloraShellGrid.NotFound

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_RIGHT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(51, boxes.TITLE_GAP)
        assertEquals(340.dp, FloraShellGrid.edge(boxes.TITLE_TOP))
        assertEquals(
            30.dp,
            FloraShellGrid.span(boxes.TITLE_TOP, boxes.TITLE_TOP + boxes.TITLE_HEIGHT - 1),
        )

        assertEquals(4, boxes.LINK_GAP)
        assertEquals(390.dp, FloraShellGrid.edge(boxes.LINK_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.LINK_TOP, boxes.LINK_TOP + boxes.LINK_HEIGHT - 1),
        )
        assertEquals(440.dp, FloraShellGrid.edge(boxes.LINK_TOP + boxes.LINK_HEIGHT))

        assertEquals(
            390.dp,
            (
                FloraShellGrid.edge(boxes.TITLE_TOP) +
                    FloraShellGrid.edge(boxes.LINK_TOP + boxes.LINK_HEIGHT)
                ) / 2,
        )
    }

    @Test
    fun `not found source typography and padding fit the frozen boxes`() {
        val boxes = FloraShellGrid.NotFound

        // The 20 sp / 24 sp title line fits the 30 dp title box.
        assertTrue(
            FloraShellGrid.cells(boxes.TITLE_HEIGHT) >=
                FloraShellNotFoundSpec.TITLE_LINE_HEIGHT_SP.dp,
        )

        // The 14 sp / 17 sp link line plus 15 dp vertical padding fits 50 dp.
        val linkContent =
            FloraShellNotFoundSpec.LINK_LINE_HEIGHT_SP.dp +
                FloraShellNotFoundSpec.LINK_PADDING_VERTICAL * 2
        assertTrue(linkContent <= FloraShellGrid.cells(boxes.LINK_HEIGHT))
        assertEquals(47.dp, linkContent)

        // The source container padding is the declared 4-cell side inset.
        assertEquals(FloraShellNotFoundSpec.CONTAINER_PADDING, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(FloraShellNotFoundSpec.LINK_MARGIN_TOP, 15.dp)
        // The frozen layout gap is 20 dp; the 15 dp marginTop is absorbed by it.
        assertTrue(FloraShellGrid.cells(boxes.LINK_GAP) >= FloraShellNotFoundSpec.LINK_MARGIN_TOP)
    }

    @Test
    fun `not found boxes carry their layout ids as test tags`() {
        assertEquals("title", FloraShellNotFoundTags.TITLE)
        assertEquals("link", FloraShellNotFoundTags.LINK)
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
        assertTrue("box $id is missing in the not_found layout", match != null)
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
