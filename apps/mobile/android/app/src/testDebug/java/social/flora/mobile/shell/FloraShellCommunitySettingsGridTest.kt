package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraShellCommunitySettingsGridTest {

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
        // 320dp reference width; Material 3 bodyMedium line height is 20dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellCommunitySettingsGrid.MESSAGE_HEIGHT) >= 40.dp,
        )
    }
}
