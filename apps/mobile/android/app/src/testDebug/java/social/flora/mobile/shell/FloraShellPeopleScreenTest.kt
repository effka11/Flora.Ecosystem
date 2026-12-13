package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `people` surface start state and the pure tab/search logic of
 * `apps/mobile/app/(tabs)/people.tsx`: the debug extra, the four source tabs
 * and the `emptyMessage(activeTab, hasSearch)` precedence.
 */
class FloraShellPeopleScreenTest {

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
}
