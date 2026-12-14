package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `communities` surface start state and the pure tab/search logic of
 * `apps/mobile/app/(tabs)/communities/index.tsx`: the debug extra, the two
 * source tabs and the `emptyMessage(activeTab, hasSearch)` precedence.
 */
class FloraShellCommunitiesScreenTest {

    @Test
    fun `communities extra maps to the communities screen`() {
        assertEquals(
            FloraShellScreen.Communities,
            floraShellScreenFromExtra("communities"),
        )
    }

    @Test
    fun `communities extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Communities"))
        assertEquals(FloraShellScreen.Community, floraShellScreenFromExtra("community"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("community-settings"))
        assertEquals(
            FloraShellScreen.CommunitySettings,
            floraShellScreenFromExtra("community_settings"),
        )
    }

    @Test
    fun `community tabs keep the source order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_communities_tab_recommended,
                R.string.flora_shell_communities_tab_subscriptions,
            ),
            FloraCommunityTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `each tab shows its own empty message`() {
        assertEquals(
            R.string.flora_shell_communities_empty_recommended,
            communitiesEmptyMessageRes(FloraCommunityTab.Recommended, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_communities_empty_subscriptions,
            communitiesEmptyMessageRes(FloraCommunityTab.Subscriptions, hasSearch = false),
        )
    }

    @Test
    fun `non empty search wins over every tab`() {
        for (tab in FloraCommunityTab.entries) {
            assertEquals(
                "$tab must fall back to the search empty text",
                R.string.flora_shell_communities_empty_search,
                communitiesEmptyMessageRes(tab, hasSearch = true),
            )
        }
    }

    @Test
    fun `blank search keeps the tab message`() {
        assertFalse(communitiesHasSearch(""))
        assertFalse(communitiesHasSearch("   "))
        assertTrue(communitiesHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_communities_empty_subscriptions,
            communitiesEmptyMessageRes(
                FloraCommunityTab.Subscriptions,
                hasSearch = communitiesHasSearch("   "),
            ),
        )
    }
}
