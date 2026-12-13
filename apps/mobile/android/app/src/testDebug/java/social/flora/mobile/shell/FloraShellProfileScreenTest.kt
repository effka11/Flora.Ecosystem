package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * Pins the `profile` (own profile) surface start state: the debug extra, the
 * `header`/`heading`/`empty` boxes and the disabled edit control of
 * `apps/mobile/app/(tabs)/profile/index.tsx` and
 * `components/profile/profile_card_header.tsx`.
 */
class FloraShellProfileScreenTest {

    @Test
    fun `profile extra maps to the profile screen`() {
        assertEquals(FloraShellScreen.Profile, floraShellScreenFromExtra("profile"))
    }

    @Test
    fun `profile extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Profile"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profiles"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("profile_usernames"))
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
        assertEquals(
            FloraShellScreen.MusicArtist,
            floraShellScreenFromExtra("music_artist"),
        )
    }

    @Test
    fun `profile boxes carry their layout ids as test tags`() {
        assertEquals("header", FloraShellProfileTags.HEADER)
        assertEquals("heading", FloraShellProfileTags.HEADING)
        assertEquals("empty", FloraShellProfileTags.EMPTY)
    }

    @Test
    fun `profile edit control stays disabled without a settings target`() {
        assertFalse(PROFILE_EDIT_ENABLED)
    }
}
