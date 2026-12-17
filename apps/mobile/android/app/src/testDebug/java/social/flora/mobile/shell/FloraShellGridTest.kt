package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import java.io.File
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

        assertEquals(20.dp, FloraShellGrid.cells(boxes.FIELD_LEFT))
        assertEquals(20.dp, FloraShellGrid.cells(boxes.FIELD_RIGHT_INSET))
        assertEquals(320.dp, FloraShellGrid.span(boxes.FIELD_LEFT, 72 - 1 - boxes.FIELD_RIGHT_INSET))

        assertEquals(190.dp, FloraShellGrid.edge(boxes.LOGO_TOP))
        assertEquals(
            65.dp,
            FloraShellGrid.span(boxes.LOGO_TOP, boxes.LOGO_TOP + boxes.LOGO_HEIGHT - 1),
        )

        assertEquals(270.dp, FloraShellGrid.edge(boxes.EMAIL_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.EMAIL_TOP, boxes.EMAIL_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(330.dp, FloraShellGrid.edge(boxes.PASSWORD_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.PASSWORD_TOP, boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(410.dp, FloraShellGrid.edge(boxes.SUBMIT_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.SUBMIT_TOP, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1),
        )

        assertEquals(480.dp, FloraShellGrid.edge(boxes.FOOTER_TOP))
        assertEquals(
            35.dp,
            FloraShellGrid.span(boxes.FOOTER_TOP, boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT - 1),
        )

        assertEquals(650.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )
        assertEquals(710.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))
        assertTrue(boxes.ERROR_TOP + boxes.ERROR_HEIGHT <= 156)
    }

    @Test
    fun `gaps between declared boxes are whole cells`() {
        val boxes = FloraShellGrid.SignIn

        assertEquals(21, boxes.LOGO_GAP)
        assertEquals(3, boxes.EMAIL_GAP)
        assertEquals(3, boxes.PASSWORD_GAP)
        assertEquals(7, boxes.SUBMIT_GAP)
        assertEquals(7, boxes.PRE_SUBMIT_HEIGHT)
        assertEquals(4, boxes.FOOTER_GAP)
        assertEquals(27, boxes.ERROR_GAP)
        assertEquals(15.dp, FloraShellGrid.cells(boxes.PASSWORD_GAP))

        assertEquals(boxes.CONTENT_TOP + boxes.LOGO_GAP, boxes.LOGO_TOP)
        assertEquals(boxes.LOGO_TOP + boxes.LOGO_HEIGHT + boxes.EMAIL_GAP, boxes.EMAIL_TOP)
        assertEquals(boxes.EMAIL_TOP + boxes.FIELD_HEIGHT + boxes.PASSWORD_GAP, boxes.PASSWORD_TOP)
        assertEquals(boxes.PASSWORD_TOP + boxes.FIELD_HEIGHT, boxes.PRE_SUBMIT_TOP)
        assertEquals(boxes.PRE_SUBMIT_TOP + boxes.PRE_SUBMIT_HEIGHT, boxes.SUBMIT_TOP)
        assertEquals(boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT + boxes.FOOTER_GAP, boxes.FOOTER_TOP)
        assertEquals(boxes.FOOTER_TOP + boxes.FOOTER_HEIGHT + boxes.ERROR_GAP, boxes.ERROR_TOP)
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

        assertEquals(0, boxes.TOP_BAR_TOP)
        assertEquals(16, boxes.TOP_BAR_TOP + boxes.TOP_BAR_HEIGHT - 1)
        assertEquals(0.dp, FloraShellGrid.edge(boxes.TOP_BAR_TOP))
        assertEquals(85.dp, FloraShellGrid.span(boxes.TOP_BAR_TOP, boxes.TOP_BAR_HEIGHT - 1))
        assertEquals(85.dp, FloraShellGrid.edge(boxes.CONTENT_TOP))

        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_LEFT))
        assertEquals(20.dp, FloraShellGrid.cells(boxes.INSET_RIGHT))
        assertEquals(320.dp, FloraShellGrid.span(boxes.INSET_LEFT, 71 - boxes.INSET_RIGHT))

        assertEquals(21, boxes.LOGO_GAP)
        assertEquals(38, boxes.LOGO_TOP)
        assertEquals(50, boxes.LOGO_TOP + boxes.LOGO_HEIGHT - 1)
        assertEquals(190.dp, FloraShellGrid.edge(boxes.LOGO_TOP))
        assertEquals(
            65.dp,
            FloraShellGrid.span(boxes.LOGO_TOP, boxes.LOGO_TOP + boxes.LOGO_HEIGHT - 1),
        )

        assertEquals(3, boxes.NAME_GAP)
        assertEquals(54, boxes.NAME_TOP)
        assertEquals(62, boxes.NAME_TOP + boxes.FIELD_HEIGHT - 1)
        assertEquals(270.dp, FloraShellGrid.edge(boxes.NAME_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.NAME_TOP, boxes.NAME_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(3, boxes.USERNAME_GAP)
        assertEquals(66, boxes.USERNAME_TOP)
        assertEquals(74, boxes.USERNAME_TOP + boxes.FIELD_HEIGHT - 1)
        assertEquals(330.dp, FloraShellGrid.edge(boxes.USERNAME_TOP))
        assertEquals(
            45.dp,
            FloraShellGrid.span(boxes.USERNAME_TOP, boxes.USERNAME_TOP + boxes.FIELD_HEIGHT - 1),
        )

        assertEquals(7, boxes.SUBMIT_GAP)
        assertEquals(82, boxes.SUBMIT_TOP)
        assertEquals(91, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1)
        assertEquals(410.dp, FloraShellGrid.edge(boxes.SUBMIT_TOP))
        assertEquals(
            50.dp,
            FloraShellGrid.span(boxes.SUBMIT_TOP, boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT - 1),
        )

        assertEquals(4, boxes.BACK_GAP)
        assertEquals(96, boxes.BACK_TOP)
        assertEquals(103, boxes.BACK_TOP + boxes.BACK_HEIGHT - 1)
        assertEquals(480.dp, FloraShellGrid.edge(boxes.BACK_TOP))
        assertEquals(
            40.dp,
            FloraShellGrid.span(boxes.BACK_TOP, boxes.BACK_TOP + boxes.BACK_HEIGHT - 1),
        )

        assertEquals(26, boxes.ERROR_GAP)
        assertEquals(130, boxes.ERROR_TOP)
        assertEquals(141, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1)
        assertEquals(650.dp, FloraShellGrid.edge(boxes.ERROR_TOP))
        assertEquals(
            60.dp,
            FloraShellGrid.span(boxes.ERROR_TOP, boxes.ERROR_TOP + boxes.ERROR_HEIGHT - 1),
        )
        assertEquals(710.dp, FloraShellGrid.edge(boxes.ERROR_TOP + boxes.ERROR_HEIGHT))
        assertTrue(boxes.ERROR_TOP + boxes.ERROR_HEIGHT <= 156)

        assertEquals(boxes.CONTENT_TOP + boxes.LOGO_GAP, boxes.LOGO_TOP)
        assertEquals(boxes.LOGO_TOP + boxes.LOGO_HEIGHT + boxes.NAME_GAP, boxes.NAME_TOP)
        assertEquals(boxes.NAME_TOP + boxes.FIELD_HEIGHT + boxes.USERNAME_GAP, boxes.USERNAME_TOP)
        assertEquals(
            boxes.USERNAME_TOP + boxes.FIELD_HEIGHT + boxes.SUBMIT_GAP,
            boxes.SUBMIT_TOP,
        )
        assertEquals(boxes.SUBMIT_TOP + boxes.SUBMIT_HEIGHT + boxes.BACK_GAP, boxes.BACK_TOP)
        assertEquals(boxes.BACK_TOP + boxes.BACK_HEIGHT + boxes.ERROR_GAP, boxes.ERROR_TOP)
    }

    @Test
    fun `complete profile error box holds two body lines`() {
        // The longest source error wraps to two lines at the 320dp reference
        // width; Material 3 bodyMedium line height is 20dp, so the 12-cell
        // error toast box is 60dp tall.
        assertEquals(60.dp, FloraShellGrid.cells(FloraShellGrid.CompleteProfile.ERROR_HEIGHT))
        assertTrue(
            FloraShellGrid.cells(FloraShellGrid.CompleteProfile.ERROR_HEIGHT) >= 40.dp,
        )
    }

    @Test
    fun `complete profile boxes carry their layout ids as test tags`() {
        assertEquals("logo", FloraShellCompleteProfileTags.LOGO)
        assertEquals("name_field", FloraShellCompleteProfileTags.NAME_FIELD)
        assertEquals("username_field", FloraShellCompleteProfileTags.USERNAME_FIELD)
        assertEquals("submit", FloraShellCompleteProfileTags.SUBMIT)
        assertEquals("back_link", FloraShellCompleteProfileTags.BACK_LINK)
        assertEquals("error", FloraShellCompleteProfileTags.ERROR)
    }

    @Test
    fun `complete profile layout file mirrors the grid constants in source order`() {
        val file = File("../../../../design/layout/mobile/complete_profile.json")
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()

        assertTrue(text.contains("\"surface\": \"complete_profile\""))
        assertTrue(text.contains("\"platform\": \"mobile\""))
        val frame = Regex("\"frame\": \\{ \"cols\": (\\d+), \"rows\": (\\d+) \\}").find(text)
        assertTrue("frame is missing in the complete_profile layout", frame != null)
        assertEquals(72, frame!!.groupValues[1].toInt())
        assertEquals(156, frame.groupValues[2].toInt())

        val ids = Regex("\"id\": \"([^\"]+)\"").findAll(text)
            .map { it.groupValues[1] }
            .toList()
        assertEquals(
            listOf(
                "top_bar",
                "logo",
                "name_field",
                "username_field",
                "submit",
                "back_link",
                "error",
            ),
            ids,
        )

        fun declaredBox(id: String): List<Int> {
            val match = Regex(
                "\"id\": \"$id\".*?\"left\": (\\d+), \"top\": (\\d+), " +
                    "\"right\": (\\d+).*?\"h\": (\\d+)",
                RegexOption.DOT_MATCHES_ALL,
            ).find(text)
            assertTrue("box $id is missing in the complete_profile layout", match != null)
            return match!!.groupValues.drop(1).map { it.toInt() }
        }

        val boxes = FloraShellGrid.CompleteProfile
        assertEquals(
            listOf(0, boxes.TOP_BAR_TOP, 0, boxes.TOP_BAR_HEIGHT),
            declaredBox("top_bar"),
        )
        assertEquals(
            listOf(boxes.INSET_LEFT, boxes.LOGO_TOP, boxes.INSET_RIGHT, boxes.LOGO_HEIGHT),
            declaredBox("logo"),
        )
        assertEquals(
            listOf(boxes.INSET_LEFT, boxes.NAME_TOP, boxes.INSET_RIGHT, boxes.FIELD_HEIGHT),
            declaredBox("name_field"),
        )
        assertEquals(
            listOf(boxes.INSET_LEFT, boxes.USERNAME_TOP, boxes.INSET_RIGHT, boxes.FIELD_HEIGHT),
            declaredBox("username_field"),
        )
        assertEquals(
            listOf(boxes.INSET_LEFT, boxes.SUBMIT_TOP, boxes.INSET_RIGHT, boxes.SUBMIT_HEIGHT),
            declaredBox("submit"),
        )
        assertEquals(
            listOf(boxes.INSET_LEFT, boxes.BACK_TOP, boxes.INSET_RIGHT, boxes.BACK_HEIGHT),
            declaredBox("back_link"),
        )
        assertEquals(
            listOf(boxes.INSET_LEFT, boxes.ERROR_TOP, boxes.INSET_RIGHT, boxes.ERROR_HEIGHT),
            declaredBox("error"),
        )
    }

    @Test
    fun `span rejects reversed cells`() {
        assertThrows(IllegalArgumentException::class.java) {
            FloraShellGrid.span(10, 9)
        }
    }
}
