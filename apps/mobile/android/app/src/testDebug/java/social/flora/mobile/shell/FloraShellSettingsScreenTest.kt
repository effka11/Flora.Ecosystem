package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `settings` hub start state and the source section list of
 * `apps/mobile/app/(tabs)/settings/index.tsx`: the debug extra and the seven
 * `SETTINGS_SECTIONS` label/description pairs in source order.
 */
class FloraShellSettingsScreenTest {

    @Test
    fun `settings extra maps to the settings screen`() {
        assertEquals(
            FloraShellScreen.Settings,
            floraShellScreenFromExtra("settings"),
        )
    }

    @Test
    fun `settings extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Settings"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("setting"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("settings/account"))
        assertEquals(
            FloraShellScreen.ProfileUsername,
            floraShellScreenFromExtra("profile_username"),
        )
        assertEquals(
            FloraShellScreen.Notifications,
            floraShellScreenFromExtra("notifications"),
        )
    }

    @Test
    fun `settings sections keep the source SETTINGS_SECTIONS order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_settings_account_label,
                R.string.flora_shell_settings_privacy_label,
                R.string.flora_shell_settings_security_label,
                R.string.flora_shell_settings_notifications_label,
                R.string.flora_shell_settings_updates_label,
                R.string.flora_shell_settings_feed_label,
                R.string.flora_shell_settings_customization_label,
            ),
            FloraSettingsSection.entries.map { it.labelRes },
        )
    }

    @Test
    fun `settings sections keep the source SETTINGS_SECTIONS descriptions`() {
        assertEquals(
            listOf(
                R.string.flora_shell_settings_account_description,
                R.string.flora_shell_settings_privacy_description,
                R.string.flora_shell_settings_security_description,
                R.string.flora_shell_settings_notifications_description,
                R.string.flora_shell_settings_updates_description,
                R.string.flora_shell_settings_feed_description,
                R.string.flora_shell_settings_customization_description,
            ),
            FloraSettingsSection.entries.map { it.descriptionRes },
        )
    }

    @Test
    fun `settings sections render the source row count`() {
        assertEquals(7, FloraSettingsSection.entries.size)
        assertEquals(
            FloraShellSettingsGrid.SECTION_COUNT,
            FloraSettingsSection.entries.size,
        )
    }

    @Test
    fun `settings boxes carry their layout ids as test tags`() {
        assertEquals("sections", FloraShellSettingsTags.SECTIONS)
        assertEquals("section", FloraShellSettingsTags.SECTION)
    }
}
