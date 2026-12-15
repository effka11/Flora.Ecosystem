package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraShellCommunitySettingsGridTest {

    private val layoutFile = File("../../../../design/layout/mobile/community_settings.json")

    private data class Box(
        val left: Int,
        val top: Int,
        val right: Int,
        val height: Int,
    )

    @Test
    fun `community settings layout declares the mobile frame and the three boxes`() {
        val text = layoutText()

        assertTrue(text.contains("\"surface\": \"community_settings\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))

        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the community settings layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())
        assertEquals(3, Regex("\"id\": \"").findAll(text).count())

        assertBox(box(text, "top_bar"), left = 0, top = 0, right = 0, height = 17)
        assertBox(box(text, "message"), left = 4, top = 64, right = 4, height = 12)
        assertBox(box(text, "back"), left = 4, top = 80, right = 4, height = 12)
    }

    @Test
    fun `community settings grid constants mirror the declared layout`() {
        val text = layoutText()
        val boxes = FloraShellCommunitySettingsGrid

        val topBar = box(text, "top_bar")
        assertEquals(topBar.top, boxes.TOP_BAR_TOP)
        assertEquals(topBar.height, boxes.TOP_BAR_HEIGHT)
        assertEquals(topBar.top + topBar.height, boxes.CONTENT_TOP)

        val message = box(text, "message")
        assertEquals(message.left, boxes.INSET_LEFT)
        assertEquals(message.right, boxes.INSET_RIGHT)
        assertEquals(message.top, boxes.MESSAGE_TOP)
        assertEquals(message.height, boxes.MESSAGE_HEIGHT)
        assertEquals(message.top - boxes.CONTENT_TOP, boxes.MESSAGE_GAP)

        val back = box(text, "back")
        assertEquals(back.top, boxes.BACK_TOP)
        assertEquals(back.height, boxes.BACK_HEIGHT)
        assertEquals(back.top - (message.top + message.height), boxes.BACK_GAP)
    }

    @Test
    fun `community settings boxes match the declared mobile layout`() {
        val boxes = FloraShellCommunitySettingsGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(47, boxes.MESSAGE_GAP)
        assertEquals(320.dp, FloraShellGrid.edge(boxes.MESSAGE_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.MESSAGE_TOP, boxes.MESSAGE_TOP + boxes.MESSAGE_HEIGHT - 1),
        )

        assertEquals(4, boxes.BACK_GAP)
        assertEquals(400.dp, FloraShellGrid.edge(boxes.BACK_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.BACK_TOP, boxes.BACK_TOP + boxes.BACK_HEIGHT - 1),
        )
        assertEquals(460.dp, FloraShellGrid.edge(boxes.BACK_TOP + boxes.BACK_HEIGHT))
    }

    @Test
    fun `community settings stack stays inside the declared frame`() {
        val boxes = FloraShellCommunitySettingsGrid

        assertTrue(boxes.BACK_TOP + boxes.BACK_HEIGHT <= 156)
        assertTrue(boxes.MESSAGE_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.BACK_TOP >= boxes.MESSAGE_TOP + boxes.MESSAGE_HEIGHT)
    }

    @Test
    fun `access denied group is centred on the frame`() {
        val boxes = FloraShellCommunitySettingsGrid

        assertEquals(
            390.dp,
            (
                FloraShellGrid.edge(boxes.MESSAGE_TOP) +
                    FloraShellGrid.edge(boxes.BACK_TOP + boxes.BACK_HEIGHT)
                ) / 2,
        )
    }

    @Test
    fun `message box holds two body lines`() {
        // «Нет доступа к настройкам этого сообщества.» wraps to two lines at the
        // 320dp reference width; the source error text line height is 20dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellCommunitySettingsGrid.MESSAGE_HEIGHT) >= 40.dp,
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
        assertTrue("box $id is missing in the community settings layout", match != null)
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
