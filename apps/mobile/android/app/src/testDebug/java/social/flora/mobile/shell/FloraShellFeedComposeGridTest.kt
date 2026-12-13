package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraShellFeedComposeGridTest {

    @Test
    fun `feed compose boxes match the declared mobile layout`() {
        val boxes = FloraShellFeedComposeGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.MODE_TAB_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.MODE_TAB_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.MODE_TAB_TOP, boxes.MODE_TAB_TOP + boxes.MODE_TAB_HEIGHT - 1),
        )

        assertEquals(4, boxes.AUTHOR_GAP)
        assertEquals(190.dp, FloraShellGrid.edge(boxes.AUTHOR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.AUTHOR_TOP, boxes.AUTHOR_TOP + boxes.AUTHOR_HEIGHT - 1),
        )

        assertEquals(4, boxes.BODY_GAP)
        assertEquals(270.dp, FloraShellGrid.edge(boxes.BODY_TOP))
        assertEquals(
            310.dp,
            FloraShellGrid.span(boxes.BODY_TOP, boxes.BODY_TOP + boxes.BODY_HEIGHT - 1),
        )

        assertEquals(4, boxes.TOOLBAR_GAP)
        assertEquals(600.dp, FloraShellGrid.edge(boxes.TOOLBAR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(
                boxes.TOOLBAR_TOP,
                boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT - 1,
            ),
        )

        assertEquals(4, boxes.ERROR_GAP)
        assertEquals(680.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )
        assertEquals(730.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))
    }

    @Test
    fun `feed compose stack stays inside the declared frame`() {
        val boxes = FloraShellFeedComposeGrid

        assertTrue(boxes.ERROR_TOP + boxes.ERROR_HEIGHT <= 156)
        assertTrue(boxes.MODE_TAB_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.AUTHOR_TOP >= boxes.MODE_TAB_TOP + boxes.MODE_TAB_HEIGHT)
        assertTrue(boxes.BODY_TOP >= boxes.AUTHOR_TOP + boxes.AUTHOR_HEIGHT)
        assertTrue(boxes.TOOLBAR_TOP >= boxes.BODY_TOP + boxes.BODY_HEIGHT)
        assertTrue(boxes.ERROR_TOP >= boxes.TOOLBAR_TOP + boxes.TOOLBAR_HEIGHT)
    }

    @Test
    fun `feed compose body holds the multiline source editor`() {
        // The source input min height is 1.7 line heights over four lines; the
        // trellis body box is the tallest element of the stack and stays above
        // the 48dp navigation-bar inset of the 780dp debug frame.
        assertTrue(
            FloraShellGrid.cells(FloraShellFeedComposeGrid.BODY_HEIGHT) >= 300.dp,
        )
    }
}
