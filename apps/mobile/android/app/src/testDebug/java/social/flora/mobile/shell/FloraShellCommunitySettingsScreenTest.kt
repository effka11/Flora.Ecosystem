package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Pins the `community_settings` surface start state: the debug extra and the
 * «Назад» action of the source access-denied branch
 * (`apps/mobile/app/community-settings/[slug].tsx`), which returns to Welcome.
 */
class FloraShellCommunitySettingsScreenTest {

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
}
