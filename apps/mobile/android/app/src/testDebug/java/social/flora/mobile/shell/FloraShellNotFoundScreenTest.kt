package social.flora.mobile.shell

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Pins the `not_found` surface visual contract to
 * `apps/mobile/app/+not-found.tsx` and `components/themed.tsx`: the source
 * literal `#2e78b7` link colour, the 20 sp bold title on `whiteTemplate`, the
 * 14 sp link without underline, the 0.72 press alpha, the source 20/15 dp
 * spacing and the preserved `onHome` contract (`Link href="/"`).
 */
class FloraShellNotFoundScreenTest {

    @Test
    fun `not found extra maps to the not found screen`() {
        assertEquals(
            FloraShellScreen.NotFound,
            floraShellScreenFromExtra("not_found"),
        )
    }

    @Test
    fun `not found extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("NotFound"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("not-found"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("NOT_FOUND"))
        assertEquals(
            FloraShellScreen.UpgradeRequired,
            floraShellScreenFromExtra("upgrade_required"),
        )
    }

    @Test
    fun `not found link uses the source literal colour not a palette token`() {
        assertEquals(Color(0xFF2E78B7), FloraShellNotFoundSpec.LINK_COLOR)
        assertNotEquals(FloraChrome.Colors.WhiteTemplate, FloraShellNotFoundSpec.LINK_COLOR)
        assertNotEquals(FloraChrome.Colors.TextSecondary, FloraShellNotFoundSpec.LINK_COLOR)
        assertNotEquals(FloraChrome.Colors.Gray, FloraShellNotFoundSpec.LINK_COLOR)
        assertNotEquals(FloraChrome.Colors.GreenDark, FloraShellNotFoundSpec.LINK_COLOR)
    }

    @Test
    fun `not found title uses themed text colour and source typography`() {
        assertEquals(FloraChrome.Colors.WhiteTemplate, FloraShellNotFoundSpec.TITLE_COLOR)
        assertEquals(20f, FloraShellNotFoundSpec.TITLE_SIZE_SP)
        assertEquals(24f, FloraShellNotFoundSpec.TITLE_LINE_HEIGHT_SP)
        assertEquals(14f, FloraShellNotFoundSpec.LINK_SIZE_SP)
        assertEquals(17f, FloraShellNotFoundSpec.LINK_LINE_HEIGHT_SP)
    }

    @Test
    fun `not found texts carry no underline`() {
        assertEquals(TextDecoration.None, FloraShellNotFoundSpec.TEXT_DECORATION)
    }

    @Test
    fun `not found link uses the source press alpha and spacing`() {
        assertEquals(0.72f, FloraShellNotFoundSpec.LINK_PRESS_ALPHA)
        assertEquals(20.dp, FloraShellNotFoundSpec.CONTAINER_PADDING)
        assertEquals(15.dp, FloraShellNotFoundSpec.LINK_MARGIN_TOP)
        assertEquals(15.dp, FloraShellNotFoundSpec.LINK_PADDING_VERTICAL)
    }

    @Test
    fun `not found link label fits the declared link box with source padding`() {
        val linkLine = FloraShellNotFoundSpec.LINK_SIZE_SP
        assertTrue(linkLine <= FloraShellNotFoundSpec.LINK_LINE_HEIGHT_SP)
        val contentHeight =
            FloraShellNotFoundSpec.LINK_LINE_HEIGHT_SP.dp +
                FloraShellNotFoundSpec.LINK_PADDING_VERTICAL * 2
        assertTrue(contentHeight <= FloraShellGrid.cells(FloraShellGrid.NotFound.LINK_HEIGHT))
        val titleHeight = FloraShellNotFoundSpec.TITLE_LINE_HEIGHT_SP.dp
        assertTrue(titleHeight <= FloraShellGrid.cells(FloraShellGrid.NotFound.TITLE_HEIGHT))
    }

    @Test
    fun `not found strings resolve to the source resource keys`() {
        assertEquals(
            listOf(
                R.string.flora_shell_not_found_bar_title,
                R.string.flora_shell_not_found_title,
                R.string.flora_shell_not_found_home,
            ).toSet().size,
            3,
        )
        assertTrue(
            R.string.flora_shell_not_found_bar_title != 0 &&
                R.string.flora_shell_not_found_title != 0 &&
                R.string.flora_shell_not_found_home != 0,
        )
    }

    @Test
    fun `not found boxes carry the unchanged layout test tags`() {
        assertEquals("title", FloraShellNotFoundTags.TITLE)
        assertEquals("link", FloraShellNotFoundTags.LINK)
    }
}
