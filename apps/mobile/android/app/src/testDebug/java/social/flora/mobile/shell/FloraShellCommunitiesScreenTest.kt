package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `communities` surface fixture, the pure tab/search/plural logic of
 * `apps/mobile/app/(tabs)/communities/index.tsx` (the two source tabs, the
 * `emptyMessage(activeTab, hasSearch)` precedence, local name filtering over
 * the fixture union and the Russian member-count forms) and the box tags.
 */
class FloraShellCommunitiesScreenTest {

    private val fixtureNames = mapOf(
        R.string.flora_shell_communities_fixture_tishina to "Тишина",
        R.string.flora_shell_communities_fixture_voskhod to "Восход",
        R.string.flora_shell_communities_fixture_sad to "Сад",
    )

    private fun nameOf(nameRes: Int): String = fixtureNames.getValue(nameRes)

    private fun visible(
        tab: FloraCommunityTab,
        query: String,
    ): List<FloraCommunityRow> =
        communitiesVisibleRows(tab, allCommunityFixtureRows, query, ::nameOf)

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
    fun `recommended fixture keeps the owner row and two join rows`() {
        assertEquals(
            listOf(
                R.string.flora_shell_communities_fixture_tishina,
                R.string.flora_shell_communities_fixture_voskhod,
                R.string.flora_shell_communities_fixture_sad,
            ),
            communitiesRecommendedFixture.map { it.nameRes },
        )
        assertEquals(
            listOf(12, 100, 7),
            communitiesRecommendedFixture.map { it.memberCount },
        )
        assertEquals(
            listOf(
                FloraCommunityRowAction.None,
                FloraCommunityRowAction.Join,
                FloraCommunityRowAction.Join,
            ),
            communitiesRecommendedFixture.map { it.action },
        )
    }

    @Test
    fun `subscriptions fixture keeps the member rows with leave actions`() {
        assertEquals(
            listOf(
                R.string.flora_shell_communities_fixture_voskhod,
                R.string.flora_shell_communities_fixture_sad,
            ),
            communitiesSubscriptionsFixture.map { it.nameRes },
        )
        assertEquals(
            listOf(100, 7),
            communitiesSubscriptionsFixture.map { it.memberCount },
        )
        assertEquals(
            listOf(FloraCommunityRowAction.Leave, FloraCommunityRowAction.Leave),
            communitiesSubscriptionsFixture.map { it.action },
        )
    }

    @Test
    fun `fixture union holds three unique communities`() {
        assertEquals(
            communitiesRecommendedFixture + communitiesSubscriptionsFixture,
            allCommunityFixtureRows,
        )
        assertEquals(5, allCommunityFixtureRows.size)
        assertEquals(3, allCommunityFixtureRows.map { it.nameRes }.distinct().size)
        assertEquals(
            listOf(
                R.string.flora_shell_communities_fixture_tishina,
                R.string.flora_shell_communities_fixture_voskhod,
                R.string.flora_shell_communities_fixture_sad,
            ),
            allCommunityFixtureRows.map { it.nameRes }.distinct(),
        )
    }

    @Test
    fun `blank search lists the selected tab fixture`() {
        assertEquals(
            communitiesRecommendedFixture,
            visible(FloraCommunityTab.Recommended, ""),
        )
        assertEquals(
            communitiesSubscriptionsFixture,
            visible(FloraCommunityTab.Subscriptions, "   "),
        )
        // The union is only the search corpus; the idle pane keeps its fixture.
        assertEquals(
            communitiesSubscriptionsFixture,
            communitiesVisibleRows(
                FloraCommunityTab.Subscriptions,
                emptyList(),
                "",
                ::nameOf,
            ),
        )
    }

    @Test
    fun `search filters the fixture union by name case-insensitively`() {
        assertEquals(
            listOf(R.string.flora_shell_communities_fixture_voskhod),
            visible(FloraCommunityTab.Recommended, "вОсХоД").map { it.nameRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_communities_fixture_sad),
            visible(FloraCommunityTab.Recommended, "САД").map { it.nameRes },
        )
        // A non-empty query searches both panes, including the owner row.
        assertEquals(
            listOf(R.string.flora_shell_communities_fixture_tishina),
            visible(FloraCommunityTab.Subscriptions, "тиш").map { it.nameRes },
        )
        // The match is by community name only, not by member count.
        assertTrue(visible(FloraCommunityTab.Recommended, "участник").isEmpty())
    }

    @Test
    fun `search dedupes identical communities across the panes`() {
        assertEquals(
            listOf(R.string.flora_shell_communities_fixture_voskhod),
            visible(FloraCommunityTab.Subscriptions, "восход").map { it.nameRes },
        )
        assertEquals(
            listOf(
                R.string.flora_shell_communities_fixture_voskhod,
                R.string.flora_shell_communities_fixture_sad,
            ),
            visible(FloraCommunityTab.Recommended, "с").map { it.nameRes },
        )
    }

    @Test
    fun `search without matches yields the search empty text`() {
        assertTrue(visible(FloraCommunityTab.Recommended, "затмение").isEmpty())
        assertEquals(
            R.string.flora_shell_communities_empty_search,
            communitiesEmptyMessageRes(FloraCommunityTab.Recommended, hasSearch = true),
        )
    }

    @Test
    fun `member count picks the russian plural form`() {
        assertEquals(
            R.string.flora_shell_communities_members_one,
            communitiesMembersWordRes(1),
        )
        assertEquals(
            R.string.flora_shell_communities_members_one,
            communitiesMembersWordRes(21),
        )
        assertEquals(
            R.string.flora_shell_communities_members_one,
            communitiesMembersWordRes(101),
        )
        for (count in listOf(2, 3, 4, 22, 102)) {
            assertEquals(
                "count $count must use the few form",
                R.string.flora_shell_communities_members_few,
                communitiesMembersWordRes(count),
            )
        }
        for (count in listOf(0, 5, 7, 12, 25, 100, 111, 112)) {
            assertEquals(
                "count $count must use the many form",
                R.string.flora_shell_communities_members_many,
                communitiesMembersWordRes(count),
            )
        }
        for (count in listOf(11, 12, 13, 14, 111)) {
            assertEquals(
                "count $count must use the many form",
                R.string.flora_shell_communities_members_many,
                communitiesMembersWordRes(count),
            )
        }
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

    @Test
    fun `communities boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellCommunitiesTags.SEARCH)
        assertEquals("empty", FloraShellCommunitiesTags.EMPTY)
    }
}
