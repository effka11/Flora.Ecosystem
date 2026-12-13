package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * Pins the `profile_username` (another user's profile) surface start state: the
 * debug extra, the `header`/`heading`/`empty` boxes and the disabled follow
 * control of `apps/mobile/app/(tabs)/profile/[username].tsx` and
 * `components/profile/profile_card_actions.tsx`.
 */
class FloraShellProfileUsernameScreenTest {

    @Test
    fun `profile username extra maps to the profile username screen`() {
        assertEquals(
            FloraShellScreen.ProfileUsername,
            floraShellScreenFromExtra("profile_username"),
        )
    }

    @Test
    fun `profile username extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Profile_Username"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profile-username"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profile_usernames"))
        assertEquals(FloraShellScreen.Profile, floraShellScreenFromExtra("profile"))
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
    }

    @Test
    fun `profile username boxes carry their layout ids as test tags`() {
        assertEquals("header", FloraShellProfileUsernameTags.HEADER)
        assertEquals("heading", FloraShellProfileUsernameTags.HEADING)
        assertEquals("empty", FloraShellProfileUsernameTags.EMPTY)
    }

    @Test
    fun `profile username follow control stays disabled without a profile plane`() {
        assertFalse(PROFILE_USERNAME_FOLLOW_ENABLED)
    }
}
