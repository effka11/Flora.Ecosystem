package social.flora.mobile.shell

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Pins the `upgrade_required` surface visual contract to
 * `apps/mobile/app/upgrade-required.tsx`, `apps/mobile/lib/store_links.ts` and
 * `apps/mobile/lib/flora_theme_runtime.ts`: the source title 22 sp bold on
 * `whiteTemplate`, the 15 sp / 22 sp `gray` body, the `accent` 14 sp link
 * without underline and with the 0.72 press alpha, the preserved debug target
 * `https://flora.social` and the unchanged box test tags.
 */
class FloraShellUpgradeRequiredScreenTest {

    private val screenFile = File(
        "src/debug/java/social/flora/mobile/shell/FloraShellUpgradeRequiredScreen.kt",
    )

    @Test
    fun `upgrade required extra maps to the upgrade required screen`() {
        assertEquals(
            FloraShellScreen.UpgradeRequired,
            floraShellScreenFromExtra("upgrade_required"),
        )
    }

    @Test
    fun `upgrade required extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Upgrade_Required"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("upgrade-required"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("upgrade_requireds"))
        assertEquals(
            FloraShellScreen.NotFound,
            floraShellScreenFromExtra("not_found"),
        )
        assertEquals(
            FloraShellScreen.CommunitySettings,
            floraShellScreenFromExtra("community_settings"),
        )
    }

    @Test
    fun `upgrade required colors match the source dark palette aliases`() {
        assertEquals(FloraChrome.Colors.WhiteTemplate, FloraShellUpgradeRequiredSpec.TITLE_COLOR)
        assertEquals(Color(0xFFDDE2E8), FloraShellUpgradeRequiredSpec.TITLE_COLOR)

        assertEquals(FloraChrome.Colors.Gray, FloraShellUpgradeRequiredSpec.BODY_COLOR)
        assertEquals(Color(0xFF979A9E), FloraShellUpgradeRequiredSpec.BODY_COLOR)
        assertNotEquals(
            FloraShellUpgradeRequiredSpec.TITLE_COLOR,
            FloraShellUpgradeRequiredSpec.BODY_COLOR,
        )

        // source `accent` (`greenLight`) resolves to #dde2e8 in the dark palette.
        assertEquals(FloraChrome.Colors.WhiteTemplate, FloraShellUpgradeRequiredSpec.LINK_COLOR)
        assertEquals(Color(0xFFDDE2E8), FloraShellUpgradeRequiredSpec.LINK_COLOR)
        assertNotEquals(
            FloraChrome.Colors.Gray,
            FloraShellUpgradeRequiredSpec.LINK_COLOR,
        )
    }

    @Test
    fun `upgrade required typography matches the source scale`() {
        assertEquals(22f, FloraShellUpgradeRequiredSpec.TITLE_SIZE_SP)
        assertEquals(26f, FloraShellUpgradeRequiredSpec.TITLE_LINE_HEIGHT_SP)
        assertEquals(15f, FloraShellUpgradeRequiredSpec.BODY_SIZE_SP)
        assertEquals(22f, FloraShellUpgradeRequiredSpec.BODY_LINE_HEIGHT_SP)
        assertEquals(14f, FloraShellUpgradeRequiredSpec.LINK_SIZE_SP)
        assertEquals(17f, FloraShellUpgradeRequiredSpec.LINK_LINE_HEIGHT_SP)
        assertTrue(
            FloraShellUpgradeRequiredSpec.TITLE_SIZE_SP <=
                FloraShellUpgradeRequiredSpec.TITLE_LINE_HEIGHT_SP,
        )
        assertTrue(
            FloraShellUpgradeRequiredSpec.BODY_SIZE_SP <=
                FloraShellUpgradeRequiredSpec.BODY_LINE_HEIGHT_SP,
        )
        assertTrue(
            FloraShellUpgradeRequiredSpec.LINK_SIZE_SP <=
                FloraShellUpgradeRequiredSpec.LINK_LINE_HEIGHT_SP,
        )
    }

    @Test
    fun `upgrade required texts carry no underline`() {
        assertEquals(TextDecoration.None, FloraShellUpgradeRequiredSpec.TEXT_DECORATION)

        val source = screenSource()
        assertFalse(
            "the source link is not underlined",
            source.contains("TextDecoration.Underline"),
        )
    }

    @Test
    fun `upgrade required link uses the source press alpha and spacing`() {
        assertEquals(0.72f, FloraShellUpgradeRequiredSpec.LINK_PRESS_ALPHA, 0f)
        assertEquals(
            FloraChrome.Motion.PRESSED_ALPHA,
            FloraShellUpgradeRequiredSpec.LINK_PRESS_ALPHA,
            0f,
        )
        assertEquals(24.dp, FloraShellUpgradeRequiredSpec.CONTAINER_PADDING)
        assertEquals(12.dp, FloraShellUpgradeRequiredSpec.BLOCK_GAP)
        assertEquals(12.dp, FloraShellUpgradeRequiredSpec.LINK_MARGIN_TOP)
    }

    @Test
    fun `upgrade required content fits the unchanged declared boxes`() {
        val titleHeight = FloraShellUpgradeRequiredSpec.TITLE_LINE_HEIGHT_SP.dp
        assertTrue(titleHeight <= FloraShellGrid.cells(FloraShellGrid.UpgradeRequired.TITLE_HEIGHT))

        val bodyHeight = FloraShellUpgradeRequiredSpec.BODY_LINE_HEIGHT_SP.dp * 4
        assertTrue(bodyHeight <= FloraShellGrid.cells(FloraShellGrid.UpgradeRequired.TEXT_HEIGHT))

        val linkHeight = FloraShellUpgradeRequiredSpec.LINK_LINE_HEIGHT_SP.dp
        assertTrue(linkHeight <= FloraShellGrid.cells(FloraShellGrid.UpgradeRequired.LINK_HEIGHT))
    }

    @Test
    fun `upgrade required link keeps the debug flora social target`() {
        assertEquals("https://flora.social", FLORA_SOCIAL_URL)
    }

    @Test
    fun `upgrade required strings resolve to the source resource keys`() {
        assertEquals(
            listOf(
                R.string.flora_shell_upgrade_bar_title,
                R.string.flora_shell_upgrade_title,
                R.string.flora_shell_upgrade_body,
                R.string.flora_shell_upgrade_link,
            ).toSet().size,
            4,
        )
        assertTrue(
            R.string.flora_shell_upgrade_bar_title != 0 &&
                R.string.flora_shell_upgrade_title != 0 &&
                R.string.flora_shell_upgrade_body != 0 &&
                R.string.flora_shell_upgrade_link != 0,
        )
    }

    @Test
    fun `upgrade required boxes carry the unchanged layout test tags`() {
        assertEquals("title", FloraShellUpgradeRequiredTags.TITLE)
        assertEquals("text", FloraShellUpgradeRequiredTags.TEXT)
        assertEquals("link", FloraShellUpgradeRequiredTags.LINK)
    }

    @Test
    fun `upgrade required screen keeps its source contract without material controls`() {
        val source = screenSource()

        assertTrue(
            "UpgradeRequiredScreen must keep (modifier: Modifier)",
            source.contains("internal fun UpgradeRequiredScreen(modifier: Modifier)"),
        )
        assertFalse("the screen must not use Material TextButton", source.contains("TextButton"))
        assertFalse("the screen must not use Material OutlinedButton", source.contains("OutlinedButton"))
        assertFalse(
            "the screen must not read Material theme styles",
            source.contains("MaterialTheme"),
        )
        assertTrue("the title is bold", source.contains("FontWeight.Bold"))
        assertTrue("the link suppresses the Material ripple", source.contains("indication = null"))
        assertTrue(
            "the link observes the pressed state",
            source.contains("collectIsPressedAsState()"),
        )
        assertTrue(
            "the link uses the pressed interaction source",
            source.contains("MutableInteractionSource()"),
        )
        assertTrue(
            "the link dims with the press alpha token",
            source.contains("FloraShellUpgradeRequiredSpec.LINK_PRESS_ALPHA"),
        )
        assertTrue(
            "the link keeps the existing action callback",
            source.contains("openFloraSocial(context)"),
        )
        assertTrue(
            "the link opens the source site through ACTION_VIEW",
            source.contains("Intent.ACTION_VIEW") && source.contains("FLORA_SOCIAL_URL"),
        )
        assertTrue(
            "the title uses the source string",
            source.contains("R.string.flora_shell_upgrade_title"),
        )
        assertTrue(
            "the body uses the source string",
            source.contains("R.string.flora_shell_upgrade_body"),
        )
        assertTrue(
            "the link uses the source string",
            source.contains("R.string.flora_shell_upgrade_link"),
        )
        for (tag in listOf("TITLE", "TEXT", "LINK")) {
            assertTrue(
                "the $tag box must keep its test tag",
                source.contains("testTag(FloraShellUpgradeRequiredTags.$tag)"),
            )
        }
        assertTrue(
            "the screen must keep the declared grid boxes",
            source.contains("FloraShellGrid.UpgradeRequired") &&
                source.contains("FloraShellGrid.cells(boxes.INSET_LEFT)") &&
                source.contains("FloraShellGrid.cells(boxes.INSET_RIGHT)"),
        )
    }

    private fun screenSource(): String {
        assertTrue(
            "missing ${screenFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            screenFile.isFile,
        )
        return screenFile.readText()
    }
}
