package social.flora.mobile.feature.feed

import androidx.compose.runtime.Immutable
import kotlinx.serialization.Serializable

/**
 * Async state of one feed pane: first page, cursor pagination, refresh and the
 * first page `generatedAt` used by the has-new banner poll.
 */
@Immutable
@Serializable
data class FeedListState(
    val items: List<FeedPost> = emptyList(),
    val loading: Boolean = true,
    val error: Boolean = false,
    val nextCursor: String? = null,
    val hasMore: Boolean = false,
    val loadingMore: Boolean = false,
    val refreshing: Boolean = false,
    val generatedAt: String? = null,
) {
    /** RN `getNextPageParam: last.nextCursor`: true when a cursor page can be requested. */
    fun canLoadMore(): Boolean =
        !loading && !loadingMore && !refreshing && !nextCursor.isNullOrEmpty()
}

/** First-page response replaces items and cursor metadata (RN infinite query page 0). */
internal fun applyFeedPage(page: FeedPage): FeedListState {
    val cursor = page.nextCursor?.takeIf { it.isNotEmpty() }
    return FeedListState(
        items = page.items.distinctBy { it.postUuid },
        loading = false,
        error = false,
        nextCursor = cursor,
        hasMore = cursor != null,
        generatedAt = page.generatedAt?.takeIf { it.isNotEmpty() },
    )
}

/** Marks a cursor page request in flight; no-op when [FeedListState.canLoadMore] is false. */
internal fun FeedListState.startLoadMore(): FeedListState =
    if (canLoadMore()) copy(loadingMore = true) else this

/** Clears the page request flag after a failed request, keeping loaded items. */
internal fun FeedListState.failLoadMore(): FeedListState =
    if (!loadingMore) this else copy(loadingMore = false)

/** Appends a cursor page, deduplicating posts by uuid and advancing the cursor. */
internal fun appendFeedPage(state: FeedListState, page: FeedPage): FeedListState {
    val seen = HashSet<String>(state.items.size + page.items.size)
    val merged = ArrayList<FeedPost>(state.items.size + page.items.size)
    for (item in state.items) {
        if (seen.add(item.postUuid)) merged.add(item)
    }
    for (item in page.items) {
        if (seen.add(item.postUuid)) merged.add(item)
    }
    val cursor = page.nextCursor?.takeIf { it.isNotEmpty() }
    return state.copy(
        items = merged,
        loading = false,
        error = false,
        nextCursor = cursor,
        hasMore = cursor != null,
        loadingMore = false,
    )
}

/** Starts a pull-to-refresh / banner refresh; loaded items stay visible until the result. */
internal fun FeedListState.beginRefresh(): FeedListState =
    if (refreshing) this else copy(refreshing = true, error = false)

/** Replaces the pane with a fresh first page (drops older pages and resets the cursor). */
internal fun FeedListState.applyRefresh(page: FeedPage): FeedListState = applyFeedPage(page)

/** Clears the refresh flag after a failed refresh, keeping loaded items. */
internal fun FeedListState.failRefresh(): FeedListState =
    if (!refreshing) this else copy(refreshing = false, loading = false)

/** RN onEndReached threshold: the visible tail is within three posts of the end. */
internal fun shouldLoadMore(visibleLastIndex: Int, itemCount: Int, hasNext: Boolean): Boolean =
    hasNext && itemCount > 0 && visibleLastIndex >= 0 && visibleLastIndex >= itemCount - 3

/** Increments the local comment counter of [postUuid] across a post list. */
internal fun bumpCommentCount(items: List<FeedPost>, postUuid: String): List<FeedPost> =
    items.map { post ->
        if (post.postUuid == postUuid) post.copy(commentCount = post.commentCount + 1) else post
    }

/** Listed search results state (RN `useQuery(["feed", "search", queryText])`). */
@Immutable
data class FeedSearchState(
    val query: String = "",
    val loading: Boolean = false,
    val error: Boolean = false,
    val items: List<FeedPost> = emptyList(),
)

internal fun hasSearchQuery(query: String): Boolean = query.trim().isNotEmpty()

internal fun beginSearch(query: String): FeedSearchState =
    FeedSearchState(query = query.trim(), loading = true)

internal fun applySearchResult(query: String, items: List<FeedPost>?): FeedSearchState =
    if (items == null) {
        FeedSearchState(query = query.trim(), loading = false, error = true)
    } else {
        FeedSearchState(query = query.trim(), items = items)
    }

internal fun searchEmpty(state: FeedSearchState): Boolean =
    !state.loading && !state.error && state.items.isEmpty()

/** Fixture-mode offline search: case-insensitive text/author match. */
internal fun filterFeedPosts(posts: List<FeedPost>, query: String): List<FeedPost> {
    val q = query.trim()
    if (q.isEmpty()) return posts
    return posts.filter { post ->
        post.text.contains(q, ignoreCase = true) ||
            post.authorDisplayName.contains(q, ignoreCase = true) ||
            post.authorUsername.contains(q, ignoreCase = true)
    }
}

/** RN `showNewPostsBanner`: recommendations tab, no active search, has-new poll true. */
internal fun shouldShowNewPostsBanner(kind: FeedKind, hasSearch: Boolean, hasNew: Boolean): Boolean =
    !hasSearch && kind == FeedKind.RECOMMENDATIONS && hasNew
