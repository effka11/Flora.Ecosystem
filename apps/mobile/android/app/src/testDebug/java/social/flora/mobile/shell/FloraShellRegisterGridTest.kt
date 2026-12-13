package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraShellRegisterGridTest {

    @Test
    fun `register boxes match the declared mobile layout`() {
        val boxes = FloraShellRegisterGrid

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.EMAIL_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.EMAIL_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.EMAIL_TOP, boxes.EMAIL_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(3, boxes.PASSWORD_GAP)
        assertEquals(200.dp, FloraShellGrid.edge(boxes.PASSWORD_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.PASSWORD_TOP, boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(3, boxes.CONFIRM_PASSWORD_GAP)
        assertEquals(290.dp, FloraShellGrid.edge(boxes.CONFIRM_PASSWORD_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(
                boxes.CONFIRM_PASSWORD_TOP,
                boxes.CONFIRM_PASSWORD_TOP + boxes.FIELD_HEIGHT - 1,
            ),
        )

        assertEquals(3, boxes.SUBMIT_GAP)
        assertEquals(380.dp, FloraShellGrid.edge(boxes.SUBMIT_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.SUBMIT_TOP, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1),
        )

        assertEquals(3, boxes.ERROR_GAP)
        assertEquals(455.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )

        assertEquals(5, boxes.FOOTER_GAP)
        assertEquals(540.dp, FloraShellGrid.edge(boxes.FOOTER_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.FOOTER_TOP, boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT - 1),
        )
        assertEquals(600.dp, FloraShellGrid.edge(boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT))
    }

    @Test
    fun `register stack stays inside the declared frame`() {
        val boxes = FloraShellRegisterGrid

        assertTrue(boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT <= 156)
        assertTrue(boxes.EMAIL_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.PASSWORD_TOP >= boxes.EMAIL_TOP + boxes.FIELD_HEIGHT)
        assertTrue(
            boxes.CONFIRM_PASSWORD_TOP >= boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT,
        )
        assertTrue(boxes.SUBMIT_TOP >= boxes.CONFIRM_PASSWORD_TOP + boxes.FIELD_HEIGHT)
        assertTrue(boxes.ERROR_TOP >= boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT)
        assertTrue(boxes.FOOTER_TOP >= boxes.ERROR_TOP + boxes.ERROR_HEIGHT)
    }

    @Test
    fun `register error box holds two body lines`() {
        // The unavailable message wraps to two lines at the 320dp reference
        // width; Material 3 bodyMedium line height is 20dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellRegisterGrid.ERROR_HEIGHT) >= 40.dp,
        )
    }
}
