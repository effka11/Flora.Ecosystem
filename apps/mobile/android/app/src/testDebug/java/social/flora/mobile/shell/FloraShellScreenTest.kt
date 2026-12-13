package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

class FloraShellScreenTest {

    @Test
    fun `debug start extra maps to its screen`() {
        assertEquals(FloraShellScreen.NotFound, floraShellScreenFromExtra("not_found"))
        assertEquals(
            FloraShellScreen.UpgradeRequired,
            floraShellScreenFromExtra("upgrade_required"),
        )
        assertEquals(FloraShellScreen.SignIn, floraShellScreenFromExtra("signin"))
        assertEquals(FloraShellScreen.Contribute, floraShellScreenFromExtra("contribute"))
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
    }

    @Test
    fun `missing and unknown extras open the welcome screen`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra(null))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra(""))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("not-found"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("NOT_FOUND"))
    }

    @Test
    fun `upgrade link targets the site, not an app store`() {
        assertEquals("https://flora.social", FLORA_SOCIAL_URL)
        assertEquals("flora_shell_screen", FLORA_SHELL_SCREEN_EXTRA)
    }

    @Test
    fun `contribute links target the GitHub repository and Boosty`() {
        assertEquals("https://github.com/effka11/Flora.Ecosystem", FLORA_CONTRIBUTE_GITHUB_URL)
        assertEquals("https://boosty.to/flora_studio/donate", FLORA_CONTRIBUTE_BOOSTY_URL)
    }
}
