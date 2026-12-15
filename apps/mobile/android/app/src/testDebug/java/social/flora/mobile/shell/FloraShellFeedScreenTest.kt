package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `feed` surface fixture, the pure tab/search logic of
 * `apps/mobile/app/(tabs)/feed/index.tsx` and
 * `apps/mobile/components/feed/feed_post_list.tsx` (the two `FeedKind` tabs,
 * tab switching, the `emptyHint` precedence and local filtering), and the box
 * test tags.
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
    fun `recommendation fixture keeps the source-like rows`() {
        assertEquals(
            listOf(
                Triple("Аврора", "@aurora", "5 мин"),
                Triple("Илья Ветров", "@vetrov", "2 ч"),
                Triple("Мира", "@mira", "3 д"),
            ),
            feedRecommendationFixturePosts.map {
                Triple(it.displayName, it.username, it.time)
            },
        )
        assertEquals(
            listOf(
                "Flora — это спокойная социальная сеть без шума.",
                "Собрал плейлист для вечерней прогулки.",
                "Новый пост в сообществе «Тишина».",
            ),
            feedRecommendationFixturePosts.map { it.text },
        )
    }

    @Test
    fun `subscription fixture keeps the source-like rows`() {
        assertEquals(
            listOf(
                Triple("Илья Ветров", "@vetrov", "2 ч"),
                Triple("Лев", "@lev", "1 д"),
            ),
            feedSubscriptionFixturePosts.map {
                Triple(it.displayName, it.username, it.time)
            },
        )
        assertEquals(
            listOf(
                "Собрал плейлист для вечерней прогулки.",
                "Проверяю новую ленту на нативном shell.",
            ),
            feedSubscriptionFixturePosts.map { it.text },
        )
    }

    @Test
    fun `fixture union starts with both panes and every count is zero`() {
        assertEquals(5, allFeedFixturePosts.size)
        assertEquals(feedRecommendationFixturePosts + feedSubscriptionFixturePosts, allFeedFixturePosts)
        assertEquals(2, allFeedFixturePosts.count { it.username == "@vetrov" })
        assertTrue(
            allFeedFixturePosts.all {
                it.likesCount == 0 && it.commentsCount == 0 && it.repostsCount == 0
            },
        )
    }

    @Test
    fun `blank search lists the selected pane fixture`() {
        assertEquals(
            feedRecommendationFixturePosts,
            feedVisiblePosts(FloraFeedTab.Recommendations, allFeedFixturePosts, ""),
        )
        assertEquals(
            feedSubscriptionFixturePosts,
            feedVisiblePosts(FloraFeedTab.Subscriptions, allFeedFixturePosts, "   "),
        )
        // The union is only the search corpus; the idle pane keeps its fixture.
        assertEquals(
            feedSubscriptionFixturePosts,
            feedVisiblePosts(FloraFeedTab.Subscriptions, emptyList(), ""),
        )
    }

    @Test
    fun `search filters the fixture union case-insensitively`() {
        assertEquals(
            listOf("Аврора"),
            feedVisiblePosts(FloraFeedTab.Recommendations, allFeedFixturePosts, "аВрОрА")
                .map { it.displayName },
        )
        assertEquals(
            listOf("Илья Ветров"),
            feedVisiblePosts(FloraFeedTab.Recommendations, allFeedFixturePosts, "VETROV")
                .map { it.displayName },
        )
        assertEquals(
            listOf("Мира"),
            feedVisiblePosts(FloraFeedTab.Recommendations, allFeedFixturePosts, "тишина")
                .map { it.displayName },
        )
        assertEquals(
            listOf("Лев"),
            feedVisiblePosts(FloraFeedTab.Subscriptions, allFeedFixturePosts, "нативном shell")
                .map { it.displayName },
        )
        // A non-empty query drops the pane filter and searches both panes.
        assertEquals(
            listOf("Аврора"),
            feedVisiblePosts(FloraFeedTab.Subscriptions, allFeedFixturePosts, "aurora")
                .map { it.displayName },
        )
    }

    @Test
    fun `search dedupes identical posts across the panes`() {
        assertEquals(
            listOf("@vetrov"),
            feedVisiblePosts(FloraFeedTab.Recommendations, allFeedFixturePosts, "плейлист")
                .map { it.username },
        )
        assertEquals(
            1,
            feedVisiblePosts(FloraFeedTab.Subscriptions, allFeedFixturePosts, "ветров").size,
        )
    }

    @Test
    fun `search without matches yields the search empty hint`() {
        assertTrue(
            feedVisiblePosts(FloraFeedTab.Recommendations, allFeedFixturePosts, "затмение")
                .isEmpty(),
        )
        assertEquals(
            R.string.flora_shell_feed_empty_search,
            feedEmptyMessageRes(FloraFeedTab.Subscriptions, hasSearch = true),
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
        assertEquals("empty", FloraShellFeedTags.EMPTY)
    }
}
