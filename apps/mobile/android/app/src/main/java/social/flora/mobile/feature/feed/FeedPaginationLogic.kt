package social.flora.mobile.feature.feed

import androidx.compose.runtime.Immutable
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.PREFETCH_END_THRESHOLD_VIEWPORTS
import social.flora.mobile.preload.PrefetchGateInput
import social.flora.mobile.preload.canAttachToTail
import social.flora.mobile.preload.shouldAttachStaged
import social.flora.mobile.preload.shouldStartPrefetch

/**
 * Pure feed pagination rules ported from RN `use_staged_feed_pagination.ts`
 * (`apps/mobile/lib/use_staged_feed_pagination.ts`).
 *
 * The value persisted under [feedCacheKey] in `FloraDataCache` is the whole
 * [FeedListState] of one pane. The preload host does not write feed keys
 * (feed cache entries are screen/pagination-driven), so the feed screen owns
 * both `peek` seeding and writes for the two frozen keys.
 */
internal fun feedCacheKey(kind: FeedKind): String = FloraPreloadKeys.feed(kind.key)

internal fun feedCacheKey(kindKey: String): String = FloraPreloadKeys.feed(kindKey)

/** Next page held off-list until the list settles (RN `Staging` ref). */
@Immutable
internal data class FeedStagingState(
    val kind: FeedKind? = null,
    val cursor: String? = null,
    val inFlight: Boolean = false,
    val page: FeedPage? = null,
) {
    val hasStagedPage: Boolean get() = page != null
}

/** A staged request to run: the tail cursor to fetch and the in-flight state. */
@Immutable
internal data class FeedPrefetchPlan(
    val kind: FeedKind,
    val cursor: String,
    val staging: FeedStagingState,
)

internal fun planFeedPrefetch(
    state: FeedListState,
    staging: FeedStagingState,
    kind: FeedKind,
    isActivePane: Boolean,
    isSearching: Boolean,
    networkAllowsPrefetch: Boolean,
): FeedPrefetchPlan? {
    if (staging.kind != null && staging.kind != kind) return null
    val tail = state.nextCursor?.takeIf { it.isNotEmpty() }
    val gate = PrefetchGateInput(
        isActivePane = isActivePane,
        isSearching = isSearching,
        hasNextPage = tail != null,
        isFetching = state.loading || state.refreshing || state.loadingMore,
        isStaging = staging.inFlight,
        hasStagedForTail = staging.page != null && tail != null && staging.cursor == tail,
        networkAllowsPrefetch = networkAllowsPrefetch,
    )
    if (!shouldStartPrefetch(gate) || tail == null) return null
    return FeedPrefetchPlan(
        kind = kind,
        cursor = tail,
        staging = FeedStagingState(kind = kind, cursor = tail, inFlight = true),
    )
}

internal data class FeedStagedOutcome(
    val list: FeedListState,
    val staging: FeedStagingState,
    val attached: Boolean = false,
)

/**
 * RN `.then(page => { staging = { cursor, inFlight: false, page }; attachIfReady(false) })`:
 * a page that lands while the list is scrolling stays off-list until settle.
 */
internal fun onFeedStagedPageLoaded(
    list: FeedListState,
    staging: FeedStagingState,
    kind: FeedKind,
    requestCursor: String,
    page: FeedPage,
    settled: Boolean,
): FeedStagedOutcome {
    if (!staging.acceptsStagedPage(kind, requestCursor)) {
        return FeedStagedOutcome(list = list, staging = staging)
    }
    val ready = staging.copy(inFlight = false, page = page)
    return attachFeedStagedPage(list, ready, settled = settled, force = false)
}

/**
 * RN `attachIfReady(force)`: appends only when scroll is settled or the end
 * safety-net forces it. The tail cursor must still match the staged request.
 */
internal fun attachFeedStagedPage(
    list: FeedListState,
    staging: FeedStagingState,
    settled: Boolean,
    force: Boolean,
): FeedStagedOutcome {
    val requestCursor = staging.cursor
    val staged = staging.page
    val hasStaged = staged != null && !requestCursor.isNullOrEmpty()
    if (!shouldAttachStaged(hasStaged, settled, force)) {
        return FeedStagedOutcome(list = list, staging = staging)
    }
    // RN clears the staging ref whenever the attach pass runs, even if the
    // tail moved and the page is dropped.
    val cleared = FeedStagingState()
    if (staged == null || requestCursor == null) {
        return FeedStagedOutcome(list = list, staging = cleared)
    }
    if (!canAttachToTail(list.nextCursor, requestCursor)) {
        return FeedStagedOutcome(list = list, staging = cleared)
    }
    return FeedStagedOutcome(
        list = appendFeedPage(list, staged),
        staging = cleared,
        attached = true,
    )
}

/** RN `.catch`: a failed stage drops so a later approach can retry the tail. */
internal fun failFeedStagedRequest(
    staging: FeedStagingState,
    kind: FeedKind,
    requestCursor: String,
): FeedStagingState =
    if (staging.kind == kind && staging.cursor == requestCursor && staging.inFlight) {
        FeedStagingState()
    } else {
        staging
    }

/** True while [staging] still expects the response for [requestCursor] of [kind]. */
internal fun FeedStagingState.acceptsStagedPage(kind: FeedKind, requestCursor: String): Boolean =
    kind == this.kind && cursor == requestCursor && inFlight

/**
 * Remaining content below the viewport in pixels. `LazyColumn` does not expose
 * the total content height, so rows that have not been composed yet are
 * estimated with [averageItemHeightPx] (RN `onEndReachedThreshold` is
 * viewport-relative rather than a fixed row count).
 */
internal fun feedDistanceToEndPx(
    lastVisibleIndex: Int,
    lastVisibleBottomPx: Int,
    viewportEndOffsetPx: Int,
    totalItemCount: Int,
    averageItemHeightPx: Float,
): Float? {
    if (lastVisibleIndex < 0 || totalItemCount <= 0) return null
    val belowViewport = (lastVisibleBottomPx - viewportEndOffsetPx).coerceAtLeast(0).toFloat()
    val rowsAfter = (totalItemCount - 1 - lastVisibleIndex).coerceAtLeast(0)
    return belowViewport + rowsAfter * averageItemHeightPx.coerceAtLeast(0f)
}

/** RN `onEndReachedThreshold = PREFETCH_END_THRESHOLD_VIEWPORTS`. */
internal fun isFeedNearEnd(
    distanceToEndPx: Float?,
    viewportSizePx: Int,
    thresholdViewports: Double = PREFETCH_END_THRESHOLD_VIEWPORTS,
): Boolean {
    if (distanceToEndPx == null || viewportSizePx <= 0) return false
    return distanceToEndPx <= (thresholdViewports * viewportSizePx).toFloat()
}

/** Copies an engagement snapshot onto the matching feed posts for cache persistence. */
internal fun applyFeedEngagement(
    items: List<FeedPost>,
    postUuid: String,
    snapshot: FeedEngagementSnapshot,
): List<FeedPost> = items.map { post ->
    if (post.postUuid != postUuid) {
        post
    } else {
        post.copy(
            likedByMe = snapshot.liked,
            likeCount = snapshot.likesCount,
            repostedByMe = snapshot.reposted,
            repostCount = snapshot.repostsCount,
        )
    }
}
