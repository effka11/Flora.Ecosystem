package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins `design/layout/mobile/music_playlist.json` to the `music_playlist` detail
 * grid geometry and the [FloraShellMusicPlaylistGrid] constants used by the
 * debug `music_playlist` surface.
 */
class FloraShellMusicPlaylistGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/music_playlist.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `music playlist layout declares the mobile frame and the fine-cell step`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"music_playlist\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the music_playlist layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        // k = 5 dp is the SM-S931B fine-cell step used by every shell surface.
        assertEquals(5, FloraShellGrid.FINE_DP)
    }

    @Test
    fun `music playlist boxes match the declared mobile layout`() {
        val text = layoutText()

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "hero"), left = 0, top = 22, right = 0, height = 24)
        assertBox(box(text, "heading"), left = 0, top = 48, right = 0, height = 7)
        assertBox(box(text, "empty"), left = 0, top = 55, right = 0, height = 101)
    }

    @Test
    fun `music playlist content boxes span the full frame width`() {
        val text = layoutText()

        // Four boxes: chrome host, hero card, tracks heading and track viewport.
        assertEquals(4, Regex("\"id\": \"").findAll(text).count())
        for (id in listOf("top_bar", "hero", "heading", "empty")) {
            val declared = box(text, id)
            assertEquals(id, 0, declared.left)
            assertEquals(id, 0, declared.right)
        }
        assertTrue(text.contains("\"parent\": null"))
    }

    @Test
    fun `music playlist grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellMusicPlaylistGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val hero = box(text, "hero")
        assertEquals(hero.left, 0)
        assertEquals(hero.right, 0)
        assertEquals(hero.top, boxes.HERO_TOP)
        assertEquals(hero.height, boxes.HERO_HEIGHT)
        assertEquals(hero.top - boxes.CONTENT_TOP, boxes.HERO_GAP)
        assertEquals(5, boxes.HERO_GAP)

        val heading = box(text, "heading")
        assertEquals(heading.left, 0)
        assertEquals(heading.right, 0)
        assertEquals(heading.top, boxes.HEADING_TOP)
        assertEquals(heading.height, boxes.HEADING_HEIGHT)
        assertEquals(heading.top - (hero.top + hero.height), boxes.HEADING_GAP)
        assertEquals(2, boxes.HEADING_GAP)

        val empty = box(text, "empty")
        assertEquals(empty.left, 0)
        assertEquals(empty.right, 0)
        assertEquals(empty.top, boxes.EMPTY_TOP)
        assertEquals(empty.height, boxes.EMPTY_HEIGHT)
        assertEquals(empty.top - (heading.top + heading.height), boxes.EMPTY_GAP)
        assertEquals(0, boxes.EMPTY_GAP)
    }

    @Test
    fun `music playlist boxes land on whole cells`() {
        val boxes = FloraShellMusicPlaylistGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(5, boxes.HERO_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.HERO_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.HERO_TOP, boxes.HERO_TOP + boxes.HERO_HEIGHT - 1),
        )
        assertEquals(230.dp, FloraShellGrid.edge(boxes.HERO_TOP + boxes.HERO_HEIGHT))

        assertEquals(2, boxes.HEADING_GAP)
        assertEquals(240.dp, FloraShellGrid.edge(boxes.HEADING_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(
                boxes.HEADING_TOP,
                boxes.HEADING_TOP + boxes.HEADING_HEIGHT - 1,
            ),
        )
        assertEquals(
            275.dp,
            FloraShellGrid.edge(boxes.HEADING_TOP + boxes.HEADING_HEIGHT),
        )

        assertEquals(0, boxes.EMPTY_GAP)
        assertEquals(275.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            505.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(780.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `music playlist stack stays inside the declared frame`() {
        val boxes = FloraShellMusicPlaylistGrid

        assertEquals(156, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT)
        assertTrue(boxes.HERO_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.HEADING_TOP >= boxes.HERO_TOP + boxes.HERO_HEIGHT)
        assertTrue(boxes.EMPTY_TOP >= boxes.HEADING_TOP + boxes.HEADING_HEIGHT)
    }

    @Test
    fun `music playlist empty box holds the track list viewport down to the frame end`() {
        val boxes = FloraShellMusicPlaylistGrid

        // The track list viewport starts at cell 55 and reaches the frame end;
        // one 64 dp fixture row and the source empty hint fit inside it.
        assertEquals(156, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT)
        assertTrue(FloraShellGrid.cells(boxes.EMPTY_HEIGHT) >= 96.dp)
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
        assertTrue("box $id is missing in the music_playlist layout", match != null)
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
