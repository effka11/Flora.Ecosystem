package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `people` surface fixture, the pure tab/search/followers logic of
 * `apps/mobile/app/(tabs)/people.tsx` (the four source tabs, the
 * `emptyMessage(activeTab, hasSearch)` precedence, local filtering over the
 * fixture union and the follower-count format) and the box tags.
 */
class FloraShellPeopleScreenTest {

    private val fixtureDisplayNames = mapOf(
        R.string.flora_shell_people_fixture_aurora to "Аврора",
        R.string.flora_shell_people_fixture_vetrov to "Илья Ветров",
        R.string.flora_shell_people_fixture_mira to "Мира",
        R.string.flora_shell_people_fixture_lev to "Лев",
    )

    private val fixtureUsernames = mapOf(
        R.string.flora_shell_people_username_aurora to "aurora",
        R.string.flora_shell_people_username_vetrov to "vetrov",
        R.string.flora_shell_people_username_mira to "mira",
        R.string.flora_shell_people_username_lev to "lev",
    )

    private fun displayNameOf(nameRes: Int): String = fixtureDisplayNames.getValue(nameRes)

    private fun usernameOf(usernameRes: Int): String = fixtureUsernames.getValue(usernameRes)

    private fun visible(
        tab: FloraPeopleTab,
        query: String,
        users: List<FloraPerson> = allPeopleFixture,
    ): List<FloraPerson> = peopleVisibleUsers(
        tab = tab,
        allUsers = users,
        searchQuery = query,
        displayNameOf = ::displayNameOf,
        usernameOf = ::usernameOf,
    )

    @Test
    fun `people extra maps to the people screen`() {
        assertEquals(
            FloraShellScreen.People,
            floraShellScreenFromExtra("people"),
        )
    }

    @Test
    fun `people extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("People"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("person"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("peoples"))
        assertEquals(
            FloraShellScreen.Communities,
            floraShellScreenFromExtra("communities"),
        )
    }

    @Test
    fun `people tabs keep the source order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_people_tab_recommended,
                R.string.flora_shell_people_tab_friends,
                R.string.flora_shell_people_tab_followers,
                R.string.flora_shell_people_tab_following,
            ),
            FloraPeopleTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `recommended fixture keeps four source-like people`() {
        assertEquals(
            listOf(
                R.string.flora_shell_people_fixture_aurora,
                R.string.flora_shell_people_fixture_vetrov,
                R.string.flora_shell_people_fixture_mira,
                R.string.flora_shell_people_fixture_lev,
            ),
            peopleRecommendedFixture.map { it.displayNameRes },
        )
        assertEquals(
            listOf(
                R.string.flora_shell_people_username_aurora,
                R.string.flora_shell_people_username_vetrov,
                R.string.flora_shell_people_username_mira,
                R.string.flora_shell_people_username_lev,
            ),
            peopleRecommendedFixture.map { it.usernameRes },
        )
        assertEquals(listOf(1234, 348, 87, 12), peopleRecommendedFixture.map { it.followerCount })
        assertEquals(listOf(false, true, false, true), peopleRecommendedFixture.map { it.following })
        assertEquals(listOf(true, false, false, true), peopleRecommendedFixture.map { it.online })
    }

    @Test
    fun `friends followers and following fixtures keep the source-like membership`() {
        assertEquals(
            listOf(
                R.string.flora_shell_people_fixture_vetrov,
                R.string.flora_shell_people_fixture_lev,
            ),
            peopleFriendsFixture.map { it.displayNameRes },
        )
        assertTrue(peopleFriendsFixture.all { it.following })

        assertEquals(
            listOf(
                R.string.flora_shell_people_fixture_aurora,
                R.string.flora_shell_people_fixture_mira,
            ),
            peopleFollowersFixture.map { it.displayNameRes },
        )
        assertTrue(peopleFollowersFixture.none { it.following })

        assertEquals(
            listOf(
                R.string.flora_shell_people_fixture_vetrov,
                R.string.flora_shell_people_fixture_lev,
            ),
            peopleFollowingFixture.map { it.displayNameRes },
        )
        assertTrue(peopleFollowingFixture.all { it.following })
    }

    @Test
    fun `fixture union concatenates every pane in source order`() {
        assertEquals(
            peopleRecommendedFixture + peopleFriendsFixture +
                peopleFollowersFixture + peopleFollowingFixture,
            allPeopleFixture,
        )
        assertEquals(10, allPeopleFixture.size)
        assertEquals(4, allPeopleFixture.map { it.usernameRes }.distinct().size)
        assertEquals(
            listOf(
                R.string.flora_shell_people_fixture_aurora,
                R.string.flora_shell_people_fixture_vetrov,
                R.string.flora_shell_people_fixture_mira,
                R.string.flora_shell_people_fixture_lev,
            ),
            allPeopleFixture.map { it.displayNameRes }.distinct(),
        )
    }

    @Test
    fun `blank search lists the selected tab fixture`() {
        assertEquals(peopleRecommendedFixture, visible(FloraPeopleTab.Recommended, ""))
        assertEquals(peopleFriendsFixture, visible(FloraPeopleTab.Friends, "   "))
        assertEquals(peopleFollowersFixture, visible(FloraPeopleTab.Followers, ""))
        assertEquals(peopleFollowingFixture, visible(FloraPeopleTab.Following, " \t "))
        // The union is only the search corpus; the idle pane keeps its fixture.
        assertEquals(
            peopleFollowingFixture,
            visible(FloraPeopleTab.Following, "", users = emptyList()),
        )
    }

    @Test
    fun `search filters the fixture union by name and handle case-insensitively`() {
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_aurora),
            visible(FloraPeopleTab.Recommended, "аВрОрА").map { it.displayNameRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_vetrov),
            visible(FloraPeopleTab.Recommended, "VETROV").map { it.displayNameRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_vetrov),
            visible(FloraPeopleTab.Friends, "@VETROV").map { it.displayNameRes },
        )
        // A non-empty query drops the pane filter and searches every tab fixture.
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_aurora),
            visible(FloraPeopleTab.Following, "aurora").map { it.displayNameRes },
        )
        // The match is by name and handle only, not by follower count.
        assertTrue(visible(FloraPeopleTab.Recommended, "1234").isEmpty())
    }

    @Test
    fun `search matches usernames stored with the at prefix`() {
        val users = listOf(
            FloraPerson(
                displayNameRes = R.string.flora_shell_people_fixture_aurora,
                usernameRes = R.string.flora_shell_people_username_aurora,
                followerCount = 1234,
                following = false,
                online = true,
            ),
        )
        val atPrefixVisible = peopleVisibleUsers(
            tab = FloraPeopleTab.Recommended,
            allUsers = users,
            searchQuery = "aurora",
            displayNameOf = { "Аврора" },
            usernameOf = { "@aurora" },
        )
        assertEquals(users, atPrefixVisible)
    }

    @Test
    fun `search dedupes people repeated across the panes`() {
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_vetrov),
            visible(FloraPeopleTab.Recommended, "илья").map { it.displayNameRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_vetrov),
            visible(FloraPeopleTab.Friends, "ветров").map { it.displayNameRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_people_fixture_lev),
            visible(FloraPeopleTab.Following, "@lev").map { it.displayNameRes },
        )
        // Both "Аврора" and "Мира" match "а", each once despite repeated fixture rows.
        assertEquals(
            listOf(
                R.string.flora_shell_people_fixture_aurora,
                R.string.flora_shell_people_fixture_mira,
            ),
            visible(FloraPeopleTab.Recommended, "а").map { it.displayNameRes },
        )
    }

    @Test
    fun `search without matches yields the search empty text`() {
        assertTrue(visible(FloraPeopleTab.Recommended, "затмение").isEmpty())
        assertEquals(
            R.string.flora_shell_people_empty_search,
            peopleEmptyMessageRes(FloraPeopleTab.Recommended, hasSearch = true),
        )
    }

    @Test
    fun `follower count formats with russian grouping and the many word`() {
        assertEquals(
            "1\u00A0234 подписчиков",
            peopleFollowersText(1234, "подписчиков"),
        )
        assertEquals(
            "87 подписчиков",
            peopleFollowersText(87, "подписчиков"),
        )
        assertEquals(
            "12 подписчиков",
            peopleFollowersText(12, "подписчиков"),
        )
        assertEquals(
            "0 подписчиков",
            peopleFollowersText(0, "подписчиков"),
        )
    }

    @Test
    fun `handle text adds the source at prefix once`() {
        assertEquals("@aurora", peopleHandleText("aurora"))
        assertEquals("@vetrov", peopleHandleText("@vetrov"))
    }

    @Test
    fun `each tab shows its own empty message`() {
        assertEquals(
            R.string.flora_shell_people_empty_recommended,
            peopleEmptyMessageRes(FloraPeopleTab.Recommended, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_people_empty_friends,
            peopleEmptyMessageRes(FloraPeopleTab.Friends, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_people_empty_followers,
            peopleEmptyMessageRes(FloraPeopleTab.Followers, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_people_empty_following,
            peopleEmptyMessageRes(FloraPeopleTab.Following, hasSearch = false),
        )
    }

    @Test
    fun `non empty search wins over every tab`() {
        for (tab in FloraPeopleTab.entries) {
            assertEquals(
                "$tab must fall back to the search empty text",
                R.string.flora_shell_people_empty_search,
                peopleEmptyMessageRes(tab, hasSearch = true),
            )
        }
    }

    @Test
    fun `blank search keeps the tab message`() {
        assertFalse(peopleHasSearch(""))
        assertFalse(peopleHasSearch("   "))
        assertTrue(peopleHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_people_empty_following,
            peopleEmptyMessageRes(
                FloraPeopleTab.Following,
                hasSearch = peopleHasSearch("   "),
            ),
        )
    }

    @Test
    fun `people boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellPeopleTags.SEARCH)
        assertEquals("empty", FloraShellPeopleTags.EMPTY)
    }
}
