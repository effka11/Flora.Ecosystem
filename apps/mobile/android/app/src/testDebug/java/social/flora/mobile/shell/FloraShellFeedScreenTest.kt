package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `feed` surface start state and the pure tab/search logic of
 * `apps/mobile/app/(tabs)/feed/index.tsx` and
 * `apps/mobile/components/feed/feed_post_list.tsx`: the debug extra, the two
 * `FeedKind` tabs, tab switching and the `emptyHint` precedence.
 */
class FloraShellFeedScreenTest {

    @Test
    fun `feed extra maps to the feed screen`() {
        assertEquals(
            FloraShellScreen.Feed,
            floraShellScreenFromExtra("feed"),
        )
    }

    @Test
    fun `feed extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Feed"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("feeds"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("feed-compose"))
        assertEquals(
            FloraShellScreen.FeedCompose,
            floraShellScreenFromExtra("feed_compose"),
        )
        assertEquals(
            FloraShellScreen.People,
            floraShellScreenFromExtra("people"),
        )
    }

    @Test
    fun `feed tabs keep the source FeedKind order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_feed_tab_recommendations,
                R.string.flora_shell_feed_tab_subscriptions,
            ),
            FloraFeedTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `switching the tab selects the pane in FeedKind order`() {
        assertEquals(FloraFeedTab.Recommendations, feedTabForIndex(0))
        assertEquals(FloraFeedTab.Subscriptions, feedTabForIndex(1))

        // Switching the pane without a search swaps the source empty hint.
        assertEquals(
            R.string.flora_shell_feed_empty_recommendations,
            feedEmptyMessageRes(feedTabForIndex(0), hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_feed_empty_subscriptions,
            feedEmptyMessageRes(feedTabForIndex(1), hasSearch = false),
        )
    }

    @Test
    fun `each tab shows its own empty message`() {
        assertEquals(
            R.string.flora_shell_feed_empty_recommendations,
            feedEmptyMessageRes(FloraFeedTab.Recommendations, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_feed_empty_subscriptions,
            feedEmptyMessageRes(FloraFeedTab.Subscriptions, hasSearch = false),
        )
    }

    @Test
    fun `non empty search wins over every tab`() {
        for (tab in FloraFeedTab.entries) {
            assertEquals(
                "$tab must fall back to the search empty text",
                R.string.flora_shell_feed_empty_search,
                feedEmptyMessageRes(tab, hasSearch = true),
            )
        }
    }

    @Test
    fun `blank search keeps the tab message`() {
        assertFalse(feedHasSearch(""))
        assertFalse(feedHasSearch("   "))
        assertTrue(feedHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_feed_empty_subscriptions,
            feedEmptyMessageRes(
                FloraFeedTab.Subscriptions,
                hasSearch = feedHasSearch("   "),
            ),
        )
    }

    @Test
    fun `feed boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellFeedTags.SEARCH)
        assertEquals("tabs", FloraShellFeedTags.TABS)
        assertEquals("empty", FloraShellFeedTags.EMPTY)
    }
}
