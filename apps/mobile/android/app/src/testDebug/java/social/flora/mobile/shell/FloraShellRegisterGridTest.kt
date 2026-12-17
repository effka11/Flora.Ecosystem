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
        assertEquals(
            85.dp,
            FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_TOP + boxes.TOP_BAR_HEIGHT - 1),
        )
        assertEquals(17, boxes.TOP_BAR_HEIGHT)
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(4, boxes.INSET_LEFT)
        assertEquals(4, boxes.INSET_RIGHT)
        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_RIGHT))
        assertEquals(
            320.dp,
            FloraShellGrid.span(boxes.INSET_LEFT, 72 - 1 - boxes.INSET_RIGHT),
        )

        assertEquals(11, boxes.LOGO_GAP)
        assertEquals(28, boxes.LOGO_TOP)
        assertEquals(13, boxes.LOGO_HEIGHT)
        assertEquals(140.dp, FloraShellGrid.edge(boxes.LOGO_TOP))
        assertEquals(
            65.dp,
            FloraShellGrid.span(boxes.LOGO_TOP, boxes.LOGO_TOP + boxes.LOGO_HEIGHT - 1),
        )
        assertEquals(40, boxes.LOGO_TOP + boxes.LOGO_HEIGHT - 1)

        assertEquals(3, boxes.EMAIL_GAP)
        assertEquals(44, boxes.EMAIL_TOP)
        assertEquals(9, boxes.FIELD_HEIGHT)
        assertEquals(220.dp, FloraShellGrid.edge(boxes.EMAIL_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.EMAIL_TOP, boxes.EMAIL_TOP + boxes.FIELD_HEIGHT - 1),
        )
        assertEquals(52, boxes.EMAIL_TOP + boxes.FIELD_HEIGHT - 1)

        assertEquals(3, boxes.PASSWORD_GAP)
        assertEquals(56, boxes.PASSWORD_TOP)
        assertEquals(280.dp, FloraShellGrid.edge(boxes.PASSWORD_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.PASSWORD_TOP, boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT - 1),
        )
        assertEquals(64, boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT - 1)

        assertEquals(3, boxes.CONFIRM_PASSWORD_GAP)
        assertEquals(68, boxes.CONFIRM_PASSWORD_TOP)
        assertEquals(340.dp, FloraShellGrid.edge(boxes.CONFIRM_PASSWORD_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(
                boxes.CONFIRM_PASSWORD_TOP,
                boxes.CONFIRM_PASSWORD_TOP + boxes.FIELD_HEIGHT - 1,
            ),
        )
        assertEquals(76, boxes.CONFIRM_PASSWORD_TOP + boxes.FIELD_HEIGHT - 1)

        assertEquals(77, boxes.PRE_SUBMIT_TOP)
        assertEquals(7, boxes.SUBMIT_GAP)
        assertEquals(7, boxes.PRE_SUBMIT_HEIGHT)
        assertEquals(84, boxes.SUBMIT_TOP)
        assertEquals(10, boxes.SUBMIT_HEIGHT)
        assertEquals(420.dp, FloraShellGrid.edge(boxes.SUBMIT_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.SUBMIT_TOP, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1),
        )
        assertEquals(93, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1)

        assertEquals(4, boxes.FOOTER_GAP)
        assertEquals(98, boxes.FOOTER_TOP)
        assertEquals(7, boxes.FOOTER_HEIGHT)
        assertEquals(490.dp, FloraShellGrid.edge(boxes.FOOTER_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(boxes.FOOTER_TOP, boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT - 1),
        )
        assertEquals(104, boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT - 1)

        assertEquals(25, boxes.ERROR_GAP)
        assertEquals(130, boxes.ERROR_TOP)
        assertEquals(12, boxes.ERROR_HEIGHT)
        assertEquals(650.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )
        assertEquals(141, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1)
        assertEquals(710.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))
    }

    @Test
    fun `register stack stays inside the declared frame without overlap`() {
        val boxes = FloraShellRegisterGrid

        assertTrue(boxes.LOGO_TOP >= boxes.CONTENT_TOP)
        assertTrue(boxes.LOGO_TOP + boxes.LOGO_HEIGHT <= boxes.EMAIL_TOP)
        assertTrue(boxes.EMAIL_TOP + boxes.FIELD_HEIGHT <= boxes.PASSWORD_TOP)
        assertTrue(boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT <= boxes.CONFIRM_PASSWORD_TOP)
        assertTrue(boxes.CONFIRM_PASSWORD_TOP + boxes.FIELD_HEIGHT <= boxes.SUBMIT_TOP)
        assertTrue(boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT <= boxes.FOOTER_TOP)
        assertTrue(boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT <= boxes.ERROR_TOP)
        assertTrue(boxes.ERROR_TOP + boxes.ERROR_HEIGHT <= 156)

        assertTrue(boxes.INSET_LEFT >= 0)
        assertTrue(boxes.INSET_RIGHT >= 0)
        assertTrue(boxes.INSET_LEFT + boxes.INSET_RIGHT < 72)
    }

    @Test
    fun `register error box holds two body lines`() {
        // The unavailable message wraps to two lines at the 320dp reference
        // width; Material 3 bodyMedium line height is 20dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellRegisterGrid.ERROR_HEIGHT) >= 40.dp,
        )
    }

    @Test
    fun `register boxes carry their layout ids as test tags`() {
        assertEquals("logo", FloraShellRegisterTags.LOGO)
        assertEquals("email_field", FloraShellRegisterTags.EMAIL_FIELD)
        assertEquals("password_field", FloraShellRegisterTags.PASSWORD_FIELD)
        assertEquals("confirm_password_field", FloraShellRegisterTags.CONFIRM_PASSWORD_FIELD)
        assertEquals("submit", FloraShellRegisterTags.SUBMIT)
        assertEquals("footer", FloraShellRegisterTags.FOOTER)
        assertEquals("error", FloraShellRegisterTags.ERROR)
        assertEquals(
            7,
            setOf(
                FloraShellRegisterTags.LOGO,
                FloraShellRegisterTags.EMAIL_FIELD,
                FloraShellRegisterTags.PASSWORD_FIELD,
                FloraShellRegisterTags.CONFIRM_PASSWORD_FIELD,
                FloraShellRegisterTags.SUBMIT,
                FloraShellRegisterTags.FOOTER,
                FloraShellRegisterTags.ERROR,
            ).size,
        )
    }
}
