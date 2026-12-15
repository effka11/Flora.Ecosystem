package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the frozen `design/layout/mobile/upgrade_required.json` layout to the
 * source auxiliary stack of `apps/mobile/app/upgrade-required.tsx`: the chrome
 * host, the title, body and link boxes, plus the
 * [FloraShellGrid.UpgradeRequired] constants and the
 * [FloraShellUpgradeRequiredSpec] content fit. The layout file is not changed by
 * the parity wave.
 */
class FloraShellUpgradeRequiredGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/upgrade_required.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `upgrade required layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"upgrade_required\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the upgrade_required layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `upgrade required boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "title"), left = 5, top = 57, right = 5, height = 6)
        assertBox(box(text, "text"), left = 5, top = 66, right = 5, height = 20)
        assertBox(box(text, "link"), left = 5, top = 89, right = 5, height = 10)
    }

    @Test
    fun `upgrade required layout has exactly the four declared boxes in order`() {
        val text = layoutText()

        val ids = Regex("\"id\": \"([^\"]+)\"").findAll(text)
            .map { it.groupValues[1] }
            .toList()
        assertEquals(listOf("top_bar", "title", "text", "link"), ids)
        assertEquals(4, Regex("\"id\": \"").findAll(text).count())
    }

    @Test
    fun `upgrade required grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellGrid.UpgradeRequired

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

        val body = box(text, "text")
        assertEquals(body.left, boxes.INSET_LEFT)
        assertEquals(body.right, boxes.INSET_RIGHT)
        assertEquals(body.top, boxes.TEXT_TOP)
        assertEquals(body.height, boxes.TEXT_HEIGHT)
        assertEquals(body.top - (title.top + title.height), boxes.TEXT_GAP)

        val link = box(text, "link")
        assertEquals(link.left, boxes.INSET_LEFT)
        assertEquals(link.right, boxes.INSET_RIGHT)
        assertEquals(link.top, boxes.LINK_TOP)
        assertEquals(link.height, boxes.LINK_HEIGHT)
        assertEquals(link.top - (body.top + body.height), boxes.LINK_GAP)
    }

    @Test
    fun `upgrade required boxes land on whole cells and stay centred`() {
        val boxes = FloraShellGrid.UpgradeRequired

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(25.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(25.dp, FloraShellGrid.cells(boxes.INSET_RIGHT))
        assertEquals(310.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(40, boxes.TITLE_GAP)
        assertEquals(285.dp, FloraShellGrid.edge(boxes.TITLE_TOP))
        assertEquals(
            30.dp,
            FloraShellGrid.span(boxes.TITLE_TOP, boxes.TITLE_TOP + boxes.TITLE_HEIGHT - 1),
        )

        assertEquals(3, boxes.TEXT_GAP)
        assertEquals(330.dp, FloraShellGrid.edge(boxes.TEXT_TOP))
        assertEquals(
            100.dp,
            FloraShellGrid.span(boxes.TEXT_TOP, boxes.TEXT_TOP + boxes.TEXT_HEIGHT - 1),
        )

        assertEquals(3, boxes.LINK_GAP)
        assertEquals(445.dp, FloraShellGrid.edge(boxes.LINK_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.LINK_TOP, boxes.LINK_TOP + boxes.LINK_HEIGHT - 1),
        )
        assertEquals(495.dp, FloraShellGrid.edge(boxes.LINK_TOP + boxes.LINK_HEIGHT))

        assertEquals(
            390.dp,
            (
                FloraShellGrid.edge(boxes.TITLE_TOP) +
                    FloraShellGrid.edge(boxes.LINK_TOP + boxes.LINK_HEIGHT)
                ) / 2,
        )
    }

    @Test
    fun `upgrade required source typography and padding fit the frozen boxes`() {
        val boxes = FloraShellGrid.UpgradeRequired

        // The 22 sp / 26 sp title line fits the 30 dp title box.
        assertTrue(
            FloraShellUpgradeRequiredSpec.TITLE_LINE_HEIGHT_SP.dp <=
                FloraShellGrid.cells(boxes.TITLE_HEIGHT),
        )

        // The 15 sp / 22 sp body fits four lines in the 100 dp text box.
        assertTrue(
            FloraShellUpgradeRequiredSpec.BODY_SIZE_SP <=
                FloraShellUpgradeRequiredSpec.BODY_LINE_HEIGHT_SP,
        )
        val fourBodyLines = FloraShellUpgradeRequiredSpec.BODY_LINE_HEIGHT_SP.dp * 4
        assertEquals(88.dp, fourBodyLines)
        assertTrue(fourBodyLines <= FloraShellGrid.cells(boxes.TEXT_HEIGHT))

        // The 14 sp / 17 sp link line fits the 50 dp link box.
        assertTrue(
            FloraShellUpgradeRequiredSpec.LINK_LINE_HEIGHT_SP.dp <=
                FloraShellGrid.cells(boxes.LINK_HEIGHT),
        )

        // The frozen 5-cell side inset (25 dp) stands in for the 24 dp padding;
        // the declared 3-cell gaps (15 dp) absorb the 12 dp source gaps/margin.
        assertEquals(24.dp, FloraShellUpgradeRequiredSpec.CONTAINER_PADDING)
        assertEquals(25.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertTrue(
            FloraShellGrid.cells(boxes.INSET_LEFT) >=
                FloraShellUpgradeRequiredSpec.CONTAINER_PADDING,
        )
        assertEquals(12.dp, FloraShellUpgradeRequiredSpec.BLOCK_GAP)
        assertEquals(12.dp, FloraShellUpgradeRequiredSpec.LINK_MARGIN_TOP)
        assertTrue(
            FloraShellGrid.cells(boxes.TEXT_GAP) >= FloraShellUpgradeRequiredSpec.BLOCK_GAP,
        )
        assertTrue(
            FloraShellGrid.cells(boxes.LINK_GAP) >=
                FloraShellUpgradeRequiredSpec.LINK_MARGIN_TOP,
        )
    }

    @Test
    fun `upgrade required boxes carry their layout ids as test tags`() {
        assertEquals("title", FloraShellUpgradeRequiredTags.TITLE)
        assertEquals("text", FloraShellUpgradeRequiredTags.TEXT)
        assertEquals("link", FloraShellUpgradeRequiredTags.LINK)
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
        assertTrue("box $id is missing in the upgrade_required layout", match != null)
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
