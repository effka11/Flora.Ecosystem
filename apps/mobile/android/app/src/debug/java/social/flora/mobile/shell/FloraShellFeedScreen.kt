package social.flora.mobile.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraPost
import social.flora.mobile.shell.chrome.FloraPostCard

/** Tabs of the `feed` surface, in the `FeedKind` order of `feed_post_list.tsx`. */
internal enum class FloraFeedTab(val labelRes: Int) {
    Recommendations(R.string.flora_shell_feed_tab_recommendations),
    Subscriptions(R.string.flora_shell_feed_tab_subscriptions),
}

/** Source `hasSearch = search.trim().length > 0`. */
internal fun feedHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/** Selected tab of the tab row: the source `switchKind` maps each pane to its index. */
internal fun feedTabForIndex(index: Int): FloraFeedTab = FloraFeedTab.entries[index]

/**
 * Source `emptyHint` of `components/feed/feed_post_list.tsx`: a non-empty search
 * (`isListed`) wins over the selected tab; otherwise the tab picks its own empty
 * text.
 */
internal fun feedEmptyMessageRes(
    tab: FloraFeedTab,
    hasSearch: Boolean,
): Int = when {
    hasSearch -> R.string.flora_shell_feed_empty_search
    tab == FloraFeedTab.Subscriptions -> R.string.flora_shell_feed_empty_subscriptions
    else -> R.string.flora_shell_feed_empty_recommendations
}

/** `Рекомендации` pane fixture (`FeedKind = "recommendations"`). */
internal val feedRecommendationFixturePosts: List<FloraPost> = listOf(
    FloraPost(
        displayName = "Аврора",
        username = "@aurora",
        time = "5 мин",
        text = "Flora — это спокойная социальная сеть без шума.",
    ),
    FloraPost(
        displayName = "Илья Ветров",
        username = "@vetrov",
        time = "2 ч",
        text = "Собрал плейлист для вечерней прогулки.",
    ),
    FloraPost(
        displayName = "Мира",
        username = "@mira",
        time = "3 д",
        text = "Новый пост в сообществе «Тишина».",
    ),
)

/** `Подписки` pane fixture (`FeedKind = "subscriptions"`). */
internal val feedSubscriptionFixturePosts: List<FloraPost> = listOf(
    FloraPost(
        displayName = "Илья Ветров",
        username = "@vetrov",
        time = "2 ч",
        text = "Собрал плейлист для вечерней прогулки.",
    ),
    FloraPost(
        displayName = "Лев",
        username = "@lev",
        time = "1 д",
        text = "Проверяю новую ленту на нативном shell.",
    ),
)

/** Search corpus: both panes in source order, before deduplication. */
internal val allFeedFixturePosts: List<FloraPost> =
    feedRecommendationFixturePosts + feedSubscriptionFixturePosts

/**
 * Rows the surface renders: the `isListed` search branch or the pane
 * selection of `feed_post_list.tsx`, reduced to the fixture.
 *
 * A blank query keeps the selected pane list. A non-empty query switches every
 * pane to the search results: the union of both panes, deduplicated by identical
 * `username` + `text` pairs and matched case-insensitively against the display
 * name, the handle and the text. The source search hits a remote endpoint; the
 * shell has no data plane, so the match runs locally over [allPosts].
 */
internal fun feedVisiblePosts(
    tab: FloraFeedTab,
    allPosts: List<FloraPost>,
    searchQuery: String,
): List<FloraPost> {
    if (!feedHasSearch(searchQuery)) {
        return when (tab) {
            FloraFeedTab.Recommendations -> feedRecommendationFixturePosts
            FloraFeedTab.Subscriptions -> feedSubscriptionFixturePosts
        }
    }
    val query = searchQuery.trim().lowercase()
    return allPosts
        .distinctBy { post -> post.username to post.text }
        .filter { post ->
            post.displayName.lowercase().contains(query) ||
                post.username.lowercase().contains(query) ||
                post.text.lowercase().contains(query)
        }
}

/** Declared boxes of `design/layout/mobile/feed.json`, in fine cells. */
internal object FloraShellFeedGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val SEARCH_TOP = 18
    const val SEARCH_HEIGHT = 7
    const val SEARCH_GAP = SEARCH_TOP - CONTENT_TOP

    const val EMPTY_TOP = 25
    const val EMPTY_HEIGHT = 131
    const val EMPTY_GAP = EMPTY_TOP - (SEARCH_TOP + SEARCH_HEIGHT)
}

/** Box ids of `design/layout/mobile/feed.json` exposed as Compose test tags. */
internal object FloraShellFeedTags {
    const val SEARCH = "search"
    const val EMPTY = "empty"
}

/** Source `ListEmptyComponent` text: `gray`, centered, `marginTop 40`. */
private val FeedEmptyTop = 40.dp

/**
 * The list scrolls under the absolute [social.flora.mobile.shell.chrome.FloraTabBar], so
 * its last row must be able to clear the 59 dp bar and the navigation-bar inset.
 */
@Composable
private fun feedListBottomInset() =
    (FloraChrome.Metrics.TAB_BAR_DP + FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP + 15).dp +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `feed` surface (source: `apps/mobile/app/(tabs)/feed/index.tsx`,
 * `components/feed/feed_post_list.tsx` and `components/post_card.tsx`).
 *
 * The shell has no feed data plane: the two panes render their source-like
 * fixture rows, search filters those rows locally and the source `emptyHint`
 * of the selected pane (or of the search) stays the empty state. The pager,
 * pull-to-refresh, the new-posts banner and the composer push are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/feed.json`:
 * `top_bar` 0..17 is the chrome host, `search` 18..24 is the single 35 dp swap
 * row (sub-tabs or search tags), and `empty` 25..155 is the list viewport, so
 * both content boxes span the full frame width. Box ids double as test tags,
 * which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun FeedScreen(modifier: Modifier, searchQuery: String) {
    val boxes = FloraShellFeedGrid
    var selectedTabIndex by rememberSaveable { mutableIntStateOf(0) }
    var selectedSearchTagIndex by rememberSaveable { mutableIntStateOf(0) }
    val tab = feedTabForIndex(selectedTabIndex)
    val hasSearch = feedHasSearch(searchQuery)
    val posts = feedVisiblePosts(tab, allFeedFixturePosts, searchQuery)
    val emptyMessageRes = feedEmptyMessageRes(tab, hasSearch)

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellFeedTags.SEARCH)
                .padding(horizontal = 15.dp),
        ) {
            if (hasSearch) {
                FloraChipStrip(
                    chips = listOf(
                        stringResource(R.string.flora_shell_feed_search_tag_general),
                        stringResource(R.string.flora_shell_feed_search_tag_exact),
                    ),
                    selectedIndex = selectedSearchTagIndex,
                    onSelect = { selectedSearchTagIndex = it },
                )
            } else {
                FloraChipStrip(
                    chips = FloraFeedTab.entries.map { stringResource(it.labelRes) },
                    selectedIndex = selectedTabIndex,
                    onSelect = { selectedTabIndex = it },
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellFeedTags.EMPTY),
        ) {
            if (posts.isEmpty()) {
                FeedEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = feedListBottomInset()),
                ) {
                    items(
                        items = posts,
                        key = { post -> post.username + "\u0000" + post.text },
                    ) { post ->
                        FloraPostCard(post)
                    }
                }
            }
        }
    }
}

/** Source `ListEmptyComponent` text: `gray`, centered, `marginTop 40`. */
@Composable
private fun FeedEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = FeedEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier.fillMaxWidth(),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            textAlign = TextAlign.Center,
        )
    }
}
