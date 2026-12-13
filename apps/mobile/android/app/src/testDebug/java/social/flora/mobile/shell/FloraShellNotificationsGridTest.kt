package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraShellNotificationsGridTest {

    @Test
    fun `notifications boxes match the declared mobile layout`() {
        val boxes = FloraShellNotificationsGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.SEARCH_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.SEARCH_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.SEARCH_TOP, boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT - 1),
        )

        assertEquals(3, boxes.TABS_GAP)
        assertEquals(200.dp, FloraShellGrid.edge(boxes.TABS_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.TABS_TOP, boxes.TABS_TOP + boxes.TABS_HEIGHT - 1),
        )

        assertEquals(3, boxes.EMPTY_GAP)
        assertEquals(275.dp, FloraShellGrid.edge(boxes.EMPTY_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.EMPTY_TOP, boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT - 1),
        )
        assertEquals(395.dp, FloraShellGrid.edge(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT))
    }

    @Test
    fun `notifications stack stays inside the declared frame`() {
        val boxes = FloraShellNotificationsGrid

        assertTrue(boxes.EMPTY_TOP + boxes.EMPTY_HEIGHT <= 156)
        assertTrue(boxes.SEARCH_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.TABS_TOP >= boxes.SEARCH_TOP + boxes.SEARCH_HEIGHT)
        assertTrue(boxes.EMPTY_TOP >= boxes.TABS_TOP + boxes.TABS_HEIGHT)
    }

    @Test
    fun `notifications empty box holds four body lines`() {
        // The longest source empty state wraps to three lines at the 320dp
        // reference width; Material 3 bodyLarge line height is 24dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellNotificationsGrid.EMPTY_HEIGHT) >= 96.dp,
        )
    }
}
