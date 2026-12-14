package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `community` surface start state: the debug extra, the
 * `header`/`heading`/`empty` boxes and the disabled subscribe control of
 * `apps/mobile/app/(tabs)/communities/[slug].tsx` and
 * `components/communities/community_card_header.tsx`.
 */
class FloraShellCommunityScreenTest {

    @Test
    fun `community extra maps to the community screen`() {
        assertEquals(
            FloraShellScreen.Community,
            floraShellScreenFromExtra("community"),
        )
    }

    @Test
    fun `community extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Community"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("community-"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("communitys"))
        assertEquals(FloraShellScreen.Communities, floraShellScreenFromExtra("communities"))
        assertEquals(
            FloraShellScreen.CommunitySettings,
            floraShellScreenFromExtra("community_settings"),
        )
    }

    @Test
    fun `community boxes carry their layout ids as test tags`() {
        assertEquals("header", FloraShellCommunityTags.HEADER)
        assertEquals("heading", FloraShellCommunityTags.HEADING)
        assertEquals("empty", FloraShellCommunityTags.EMPTY)
    }

    @Test
    fun `community surface renders the source header and empty strings`() {
        assertEquals(
            listOf(
                R.string.flora_shell_community_name,
                R.string.flora_shell_community_members,
                R.string.flora_shell_community_subscribe,
                R.string.flora_shell_community_posts,
                R.string.flora_shell_community_empty,
            ),
            FloraShellCommunityStrings.ALL,
        )
    }

    @Test
    fun `community subscribe control stays disabled without a community plane`() {
        assertFalse(COMMUNITY_SUBSCRIBE_ENABLED)
    }
}
