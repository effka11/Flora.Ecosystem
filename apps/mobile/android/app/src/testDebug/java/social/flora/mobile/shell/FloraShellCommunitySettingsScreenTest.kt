package social.flora.mobile.shell

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.shell.chrome.FloraChrome

/**
 * Pins the `community_settings` surface start state: the debug extra, the
 * source access-denied styling and the «Назад» action of
 * `apps/mobile/app/community-settings/[slug].tsx`, which returns to Welcome.
 */
class FloraShellCommunitySettingsScreenTest {

    private val screenFile = File(
        "src/debug/java/social/flora/mobile/shell/FloraShellCommunitySettingsScreen.kt",
    )

    @Test
    fun `community settings extra maps to the community settings screen`() {
        assertEquals(
            FloraShellScreen.CommunitySettings,
            floraShellScreenFromExtra("community_settings"),
        )
    }

    @Test
    fun `community settings extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Community_Settings"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("community-settings"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("communitysettings"))
        assertEquals(
            FloraShellScreen.Notifications,
            floraShellScreenFromExtra("notifications"),
        )
    }

    @Test
    fun `access denied back action returns to welcome`() {
        assertEquals(FloraShellScreen.Welcome, COMMUNITY_SETTINGS_BACK_TARGET)
    }

    @Test
    fun `community settings boxes carry their layout ids as test tags`() {
        assertEquals("message", FloraShellCommunitySettingsTags.MESSAGE)
        assertEquals("back", FloraShellCommunitySettingsTags.BACK)
    }

    @Test
    fun `access denied styling matches the source tokens`() {
        val style = FloraShellCommunitySettingsStyle

        assertEquals(FloraChrome.Colors.Signal, style.ErrorColor)
        assertEquals(Color(0xFFFF9688), style.ErrorColor)
        assertEquals(15f, style.ErrorFontSize.value, 0f)
        assertEquals(20f, style.ErrorLineHeight.value, 0f)

        assertEquals(1.dp, style.BackBorderWidth)
        assertEquals(FloraChrome.Colors.Border, style.BackBorderColor)
        assertEquals(Color(0xFF1E1E1F), style.BackBorderColor)
        assertEquals(8.dp, style.BackRadius)
        assertEquals(30.dp, style.BackPaddingHorizontal)
        assertEquals(15.dp, style.BackPaddingVertical)
        assertEquals(FloraChrome.Colors.WhiteTemplate, style.BackTextColor)
        assertEquals(Color(0xFFDDE2E8), style.BackTextColor)
        assertEquals(15f, style.BackFontSize.value, 0f)
        assertEquals(20f, style.BackLineHeight.value, 0f)
        assertEquals(0.72f, style.BackPressedAlpha, 0f)
        assertEquals(FloraChrome.Motion.PRESSED_ALPHA, style.BackPressedAlpha, 0f)
    }

    @Test
    fun `access denied button is a source pressable without material ripple`() {
        val source = screenSource()

        val signature = Regex(
            """internal\s+fun\s+CommunitySettingsScreen\s*\(\s*""" +
                """modifier:\s*Modifier,\s*onBack:\s*\(\)\s*->\s*Unit\s*\)""",
        ).find(source)
        assertTrue(
            "CommunitySettingsScreen must keep (modifier, onBack)",
            signature != null,
        )
        assertFalse(
            "the source access-denied button must not use Material OutlinedButton",
            source.contains("OutlinedButton"),
        )
        assertFalse(
            "the screen must not read Material colorScheme styles",
            source.contains("MaterialTheme"),
        )
        assertFalse(
            "the message must not use the Material error color",
            source.contains("colorScheme.error"),
        )
        assertTrue("the button must suppress the ripple", source.contains("indication = null"))
        assertTrue("the button must expose the button role", source.contains("Role.Button"))
        assertTrue("the button must invoke onBack", source.contains("onClick = onBack"))
        assertTrue("the button must keep the rounded border", source.contains("RoundedCornerShape("))
        assertTrue(
            "the message box must keep its test tag",
            source.contains("testTag(FloraShellCommunitySettingsTags.MESSAGE)"),
        )
        assertTrue(
            "the back box must keep its test tag",
            source.contains("testTag(FloraShellCommunitySettingsTags.BACK)"),
        )
        assertTrue(
            "the message must use the source access-denied string",
            source.contains("R.string.flora_shell_community_settings_access_denied"),
        )
        assertTrue(
            "the button must use the source back string",
            source.contains("R.string.flora_shell_community_settings_back"),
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
