package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraShellGridTest {

    @Test
    fun `fine cell step is the generated token`() {
        assertEquals(5, FloraShellGrid.FINE_DP)
        assertEquals(5.dp, FloraShellGrid.cells(1))
    }

    @Test
    fun `cell edges land on whole cell multiples`() {
        assertEquals(0.dp, FloraShellGrid.edge(0))
        assertEquals(85.dp, FloraShellGrid.edge(17))
        assertEquals(110.dp, FloraShellGrid.edge(22))
        assertEquals(185.dp, FloraShellGrid.edge(37))
        assertEquals(200.dp, FloraShellGrid.edge(40))
        assertEquals(275.dp, FloraShellGrid.edge(55))
        assertEquals(290.dp, FloraShellGrid.edge(58))
        assertEquals(350.dp, FloraShellGrid.edge(70))
        assertEquals(365.dp, FloraShellGrid.edge(73))
        assertEquals(425.dp, FloraShellGrid.edge(85))
    }

    @Test
    fun `inclusive span counts both near and far cells`() {
        assertEquals(320.dp, FloraShellGrid.span(4, 67))
        assertEquals(360.dp, FloraShellGrid.span(0, 71))
        assertEquals(780.dp, FloraShellGrid.span(0, 155))
        assertEquals(75.dp, FloraShellGrid.span(22, 36))
    }

    @Test
    fun `sign in boxes match the declared mobile layout`() {
        val boxes = FloraShellGrid.SignIn

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(110.dp, FloraShellGrid.edge(boxes.EMAIL_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.EMAIL_TOP, boxes.EMAIL_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(200.dp, FloraShellGrid.edge(boxes.PASSWORD_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.PASSWORD_TOP, boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(290.dp, FloraShellGrid.edge(boxes.SUBMIT_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.SUBMIT_TOP, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1),
        )

        assertEquals(365.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )
        assertEquals(425.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))
    }

    @Test
    fun `gaps between declared boxes are whole cells`() {
        val boxes = FloraShellGrid.SignIn

        assertEquals(5, boxes.EMAIL_GAP)
        assertEquals(3, boxes.PASSWORD_GAP)
        assertEquals(3, boxes.SUBMIT_GAP)
        assertEquals(3, boxes.ERROR_GAP)
        assertEquals(15.dp, FloraShellGrid.cells(boxes.PASSWORD_GAP))
    }

    @Test
    fun `not found boxes match the declared mobile layout`() {
        val boxes = FloraShellGrid.NotFound

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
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
    }

    @Test
    fun `upgrade required boxes match the declared mobile layout`() {
        val boxes = FloraShellGrid.UpgradeRequired

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(25.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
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
    }

    @Test
    fun `contribute boxes match the declared mobile layout`() {
        val boxes = FloraShellGrid.Contribute

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(15.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(330.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.TABS_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.TABS_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.TABS_TOP, boxes.TABS_TOP + boxes.TABS_HEIGHT - 1),
        )

        assertEquals(6, boxes.LEAD_GAP)
        assertEquals(200.dp, FloraShellGrid.edge(boxes.LEAD_TOP))
        assertEquals(
            100.dp,
            FloraShellGrid.span(boxes.LEAD_TOP, boxes.LEAD_TOP + boxes.LEAD_HEIGHT - 1),
        )

        assertEquals(3, boxes.NOTE_GAP)
        assertEquals(315.dp, FloraShellGrid.edge(boxes.NOTE_TOP))
        assertEquals(
            120.dp,
            FloraShellGrid.span(boxes.NOTE_TOP, boxes.NOTE_TOP + boxes.NOTE_HEIGHT - 1),
        )

        assertEquals(6, boxes.ACTION_GAP)
        assertEquals(465.dp, FloraShellGrid.edge(boxes.ACTION_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ACTION_TOP, boxes.ACTION_TOP + boxes.ACTION_HEIGHT - 1),
        )
        assertEquals(525.dp, FloraShellGrid.edge(boxes.ACTION_TOP + boxes.ACTION_HEIGHT))
    }

    @Test
    fun `contribute text boxes hold four body lines in both panes`() {
        // Material 3 bodyLarge line height is 24dp; both panes need at most
        // three lines on the 360dp reference device and four on a 320dp one.
        val fourBodyLines = 96.dp
        assertTrue(
            FloraShellGrid.cells(FloraShellGrid.Contribute.LEAD_HEIGHT) >= fourBodyLines,
        )
        assertTrue(
            FloraShellGrid.cells(FloraShellGrid.Contribute.NOTE_HEIGHT) >= fourBodyLines,
        )
    }

    @Test
    fun `auxiliary surface groups are centred on the frame`() {
        val notFound = FloraShellGrid.NotFound
        assertEquals(
            390.dp,
            (
                FloraShellGrid.edge(notFound.TITLE_TOP) +
                    FloraShellGrid.edge(notFound.LINK_TOP + notFound.LINK_HEIGHT)
                ) / 2,
        )

        val upgrade = FloraShellGrid.UpgradeRequired
        assertEquals(
            390.dp,
            (
                FloraShellGrid.edge(upgrade.TITLE_TOP) +
                    FloraShellGrid.edge(upgrade.LINK_TOP + upgrade.LINK_HEIGHT)
                ) / 2,
        )
    }

    @Test
    fun `complete profile boxes match the declared mobile layout`() {
        val boxes = FloraShellGrid.CompleteProfile

        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(5, boxes.NAME_GAP)
        assertEquals(110.dp, FloraShellGrid.edge(boxes.NAME_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.NAME_TOP, boxes.NAME_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(3, boxes.USERNAME_GAP)
        assertEquals(200.dp, FloraShellGrid.edge(boxes.USERNAME_TOP))
        assertEquals(
            75.dp,
            FloraShellGrid.span(boxes.USERNAME_TOP, boxes.USERNAME_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(3, boxes.SUBMIT_GAP)
        assertEquals(290.dp, FloraShellGrid.edge(boxes.SUBMIT_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.SUBMIT_TOP, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1),
        )

        assertEquals(3, boxes.ERROR_GAP)
        assertEquals(365.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )

        assertEquals(5, boxes.BACK_GAP)
        assertEquals(450.dp, FloraShellGrid.edge(boxes.BACK_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.BACK_TOP, boxes.BACK_TOP + boxes.BACK_HEIGHT - 1),
        )
        assertEquals(510.dp, FloraShellGrid.edge(boxes.BACK_TOP + boxes.BACK_HEIGHT))
    }

    @Test
    fun `complete profile error box holds two body lines`() {
        // The longest source error wraps to two lines at the 320dp reference
        // width; Material 3 bodyMedium line height is 20dp.
        assertTrue(
            FloraShellGrid.cells(FloraShellGrid.CompleteProfile.ERROR_HEIGHT) >= 40.dp,
        )
    }

    @Test
    fun `span rejects reversed cells`() {
        assertThrows(IllegalArgumentException::class.java) {
            FloraShellGrid.span(10, 9)
        }
    }
}
