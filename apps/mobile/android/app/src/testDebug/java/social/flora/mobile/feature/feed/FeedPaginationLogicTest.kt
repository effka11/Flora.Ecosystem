package social.flora.mobile.feature.feed

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.preload.PREFETCH_END_THRESHOLD_VIEWPORTS

class FeedPaginationLogicTest {

    private fun post(uuid: String): FeedPost = FeedPost(
        postUuid = uuid,
        authorUserUuid = "u-$uuid",
        authorUsername = "flora",
        authorDisplayName = "Flora",
        authorAvatarUuid = null,
        authorAccountBlocked = false,
        communityUuid = null,
        communityName = null,
        communitySlug = null,
        communityAvatarUuid = null,
        text = "text",
        createdAt = "2026-01-01T00:00:00Z",
        likeCount = 0,
        commentCount = 0,
        repostCount = 0,
        viewCount = 0,
        likedByMe = false,
        repostedByMe = false,
        imageUuids = emptyList(),
        videoUuid = null,
        videoStatus = null,
    )

    private fun page(
        ids: List<String>,
        next: String? = null,
        generatedAt: String? = null,
    ): FeedPage = FeedPage(
        items = ids.map(::post),
        nextCursor = next,
        hasMore = next != null,
        generatedAt = generatedAt,
    )

    private fun loaded(
        ids: List<String>,
        next: String?,
        generatedAt: String? = "gen-1",
    ): FeedListState = applyFeedPage(page(ids, next, generatedAt))

    @Test
    fun `cache keys use the frozen preload feed keys`() {
        assertEquals("feed:recommendations", feedCacheKey(FeedKind.RECOMMENDATIONS))
        assertEquals("feed:subscriptions", feedCacheKey(FeedKind.SUBSCRIPTIONS))
        assertEquals("feed:recommendations", feedCacheKey("recommendations"))
        assertEquals("feed:subscriptions", feedCacheKey("subscriptions"))
    }

    @Test
    fun `planFeedPrefetch opens only when every RN gate allows`() {
        val state = loaded(listOf("p1", "p2"), next = "c1")
        val allowed = planFeedPrefetch(
            state = state,
            staging = FeedStagingState(),
            kind = FeedKind.RECOMMENDATIONS,
            isActivePane = true,
            isSearching = false,
            networkAllowsPrefetch = true,
        )
        assertNotNull(allowed)
        allowed!!
        assertEquals(FeedKind.RECOMMENDATIONS, allowed.kind)
        assertEquals("c1", allowed.cursor)
        assertTrue(allowed.staging.inFlight)
        assertEquals("c1", allowed.staging.cursor)
        assertEquals(FeedKind.RECOMMENDATIONS, allowed.staging.kind)
        assertNull(allowed.staging.page)

        val blocked = listOf(
            planFeedPrefetch(state, FeedStagingState(), FeedKind.RECOMMENDATIONS, false, false, true),
            planFeedPrefetch(state, FeedStagingState(), FeedKind.RECOMMENDATIONS, true, true, true),
            planFeedPrefetch(state.copy(nextCursor = null), FeedStagingState(), FeedKind.RECOMMENDATIONS, true, false, true),
            planFeedPrefetch(state.copy(nextCursor = ""), FeedStagingState(), FeedKind.RECOMMENDATIONS, true, false, true),
            planFeedPrefetch(state.copy(loading = true), FeedStagingState(), FeedKind.RECOMMENDATIONS, true, false, true),
            planFeedPrefetch(state.copy(refreshing = true), FeedStagingState(), FeedKind.RECOMMENDATIONS, true, false, true),
            planFeedPrefetch(state.copy(loadingMore = true), FeedStagingState(), FeedKind.RECOMMENDATIONS, true, false, true),
            planFeedPrefetch(
                state,
                FeedStagingState(kind = FeedKind.RECOMMENDATIONS, cursor = "c1", inFlight = true),
                FeedKind.RECOMMENDATIONS,
                true,
                false,
                true,
            ),
            planFeedPrefetch(
                state,
                FeedStagingState(
                    kind = FeedKind.RECOMMENDATIONS,
                    cursor = "c1",
                    page = page(listOf("p3"), next = "c2"),
                ),
                FeedKind.RECOMMENDATIONS,
                true,
                false,
                true,
            ),
            planFeedPrefetch(state, FeedStagingState(), FeedKind.RECOMMENDATIONS, true, false, false),
            planFeedPrefetch(
                state,
                FeedStagingState(kind = FeedKind.SUBSCRIPTIONS, cursor = "c1"),
                FeedKind.RECOMMENDATIONS,
                true,
                false,
                true,
            ),
        )
        blocked.forEach { assertNull(it) }
    }

    @Test
    fun `staged page for another tail allows a fresh prefetch for the current tail`() {
        val state = loaded(listOf("p1"), next = "c2")
        val stale = FeedStagingState(
            kind = FeedKind.RECOMMENDATIONS,
            cursor = "c1",
            page = page(listOf("old"), next = "c-old"),
        )
        val plan = planFeedPrefetch(
            state = state,
            staging = stale,
            kind = FeedKind.RECOMMENDATIONS,
            isActivePane = true,
            isSearching = false,
            networkAllowsPrefetch = true,
        )
        assertNotNull(plan)
        assertEquals("c2", plan!!.cursor)
        assertTrue(plan.staging.inFlight)
        assertNull(plan.staging.page)
    }

    @Test
    fun `staged page landing mid-scroll stays off-list until scroll settles`() {
        val list = loaded(listOf("p1", "p2"), next = "c1")
        val staging = planFeedPrefetch(
            state = list,
            staging = FeedStagingState(),
            kind = FeedKind.RECOMMENDATIONS,
            isActivePane = true,
            isSearching = false,
            networkAllowsPrefetch = true,
        )!!.staging
        val stagedPage = page(listOf("p3", "p4"), next = "c2")

        val midScroll = onFeedStagedPageLoaded(
            list = list,
            staging = staging,
            kind = FeedKind.RECOMMENDATIONS,
            requestCursor = "c1",
            page = stagedPage,
            settled = false,
        )
        assertFalse(midScroll.attached)
        assertEquals(list, midScroll.list)
        assertEquals(listOf("p1", "p2"), midScroll.list.items.map { it.postUuid })
        assertFalse(midScroll.staging.inFlight)
        assertEquals("c1", midScroll.staging.cursor)
        assertEquals(stagedPage, midScroll.staging.page)

        val settled = attachFeedStagedPage(
            list = midScroll.list,
            staging = midScroll.staging,
            settled = true,
            force = false,
        )
        assertTrue(settled.attached)
        assertEquals(listOf("p1", "p2", "p3", "p4"), settled.list.items.map { it.postUuid })
        assertEquals("c2", settled.list.nextCursor)
        assertEquals("gen-1", settled.list.generatedAt)
        assertEquals(FeedStagingState(), settled.staging)

        val again = attachFeedStagedPage(
            list = settled.list,
            staging = settled.staging,
            settled = true,
            force = false,
        )
        assertFalse(again.attached)
        assertEquals(settled.list, again.list)
    }

    @Test
    fun `staged page attaches on arrival when settled and dedups the tail`() {
        val list = loaded(listOf("p1", "p2"), next = "c1")
        val staging = planFeedPrefetch(
            state = list,
            staging = FeedStagingState(),
            kind = FeedKind.RECOMMENDATIONS,
            isActivePane = true,
            isSearching = false,
            networkAllowsPrefetch = true,
        )!!.staging
        val outcome = onFeedStagedPageLoaded(
            list = list,
            staging = staging,
            kind = FeedKind.RECOMMENDATIONS,
            requestCursor = "c1",
            page = page(listOf("p2", "p3"), next = "c2"),
            settled = true,
        )
        assertTrue(outcome.attached)
        assertEquals(listOf("p1", "p2", "p3"), outcome.list.items.map { it.postUuid })
        assertEquals("c2", outcome.list.nextCursor)
        assertEquals(FeedStagingState(), outcome.staging)
    }

    @Test
    fun `force attach is the RN end safety net for an unsettled list`() {
        val list = loaded(listOf("p1"), next = "c1")
        val ready = FeedStagingState(
            kind = FeedKind.RECOMMENDATIONS,
            cursor = "c1",
            page = page(listOf("p2"), next = "c2"),
        )
        val notForced = attachFeedStagedPage(list, ready, settled = false, force = false)
        assertFalse(notForced.attached)
        assertEquals(list, notForced.list)
        assertEquals(ready, notForced.staging)

        val forced = attachFeedStagedPage(list, ready, settled = false, force = true)
        assertTrue(forced.attached)
        assertEquals(listOf("p1", "p2"), forced.list.items.map { it.postUuid })
        assertEquals(FeedStagingState(), forced.staging)
    }

    @Test
    fun `attach requires the current tail cursor and clears mismatched staging`() {
        val list = loaded(listOf("p1"), next = "c2")
        val ready = FeedStagingState(
            kind = FeedKind.RECOMMENDATIONS,
            cursor = "c1",
            page = page(listOf("p3"), next = "c3"),
        )
        val outcome = attachFeedStagedPage(list, ready, settled = true, force = false)
        assertFalse(outcome.attached)
        assertEquals(list, outcome.list)
        assertEquals(FeedStagingState(), outcome.staging)

        val withoutTail = attachFeedStagedPage(
            list.copy(nextCursor = null),
            ready,
            settled = true,
            force = false,
        )
        assertFalse(withoutTail.attached)
        assertEquals(FeedStagingState(), withoutTail.staging)
    }

    @Test
    fun `stale staged response is ignored after reset or kind change`() {
        val list = loaded(listOf("p1"), next = "c1")
        val reset = FeedStagingState()
        val afterReset = onFeedStagedPageLoaded(
            list = list,
            staging = reset,
            kind = FeedKind.RECOMMENDATIONS,
            requestCursor = "c1",
            page = page(listOf("p2"), next = "c2"),
            settled = true,
        )
        assertFalse(afterReset.attached)
        assertEquals(list, afterReset.list)
        assertEquals(reset, afterReset.staging)

        val inFlight = FeedStagingState(
            kind = FeedKind.RECOMMENDATIONS,
            cursor = "c1",
            inFlight = true,
        )
        val wrongKind = onFeedStagedPageLoaded(
            list = list,
            staging = inFlight,
            kind = FeedKind.SUBSCRIPTIONS,
            requestCursor = "c1",
            page = page(listOf("p2"), next = "c2"),
            settled = true,
        )
        assertFalse(wrongKind.attached)
        assertEquals(list, wrongKind.list)
        assertEquals(inFlight, wrongKind.staging)

        val wrongCursor = onFeedStagedPageLoaded(
            list = list,
            staging = inFlight,
            kind = FeedKind.RECOMMENDATIONS,
            requestCursor = "c-other",
            page = page(listOf("p2"), next = "c2"),
            settled = true,
        )
        assertFalse(wrongCursor.attached)
        assertEquals(inFlight, wrongCursor.staging)
    }

    @Test
    fun `failed stage resets for a retry of the same tail`() {
        val list = loaded(listOf("p1"), next = "c1")
        val plan = planFeedPrefetch(
            state = list,
            staging = FeedStagingState(),
            kind = FeedKind.RECOMMENDATIONS,
            isActivePane = true,
            isSearching = false,
            networkAllowsPrefetch = true,
        )!!
        val failed = failFeedStagedRequest(plan.staging, FeedKind.RECOMMENDATIONS, "c1")
        assertEquals(FeedStagingState(), failed)

        val retry = planFeedPrefetch(
            state = list,
            staging = failed,
            kind = FeedKind.RECOMMENDATIONS,
            isActivePane = true,
            isSearching = false,
            networkAllowsPrefetch = true,
        )
        assertNotNull(retry)
        assertEquals("c1", retry!!.cursor)

        assertEquals(
            plan.staging,
            failFeedStagedRequest(plan.staging, FeedKind.RECOMMENDATIONS, "c-other"),
        )
        assertEquals(
            plan.staging,
            failFeedStagedRequest(plan.staging, FeedKind.SUBSCRIPTIONS, "c1"),
        )
        val ready = FeedStagingState(
            kind = FeedKind.RECOMMENDATIONS,
            cursor = "c1",
            page = page(listOf("p2"), next = "c2"),
        )
        assertEquals(ready, failFeedStagedRequest(ready, FeedKind.RECOMMENDATIONS, "c1"))
    }

    @Test
    fun `distance to end estimates unlaid rows and uses the viewport threshold`() {
        assertNull(feedDistanceToEndPx(-1, 0, 1000, 10, 100f))
        assertNull(feedDistanceToEndPx(0, 0, 1000, 0, 100f))
        assertEquals(300f, feedDistanceToEndPx(9, 1300, 1000, 10, 100f)!!, 0.001f)
        assertEquals(0f, feedDistanceToEndPx(9, 900, 1000, 10, 100f)!!, 0.001f)
        assertEquals(320f, feedDistanceToEndPx(6, 1020, 1000, 10, 100f)!!, 0.001f)
        assertEquals(0f, feedDistanceToEndPx(0, 0, 1000, 1, -50f)!!, 0.001f)

        assertEquals(2.5, PREFETCH_END_THRESHOLD_VIEWPORTS, 0.0)
        assertTrue(isFeedNearEnd(2500f, viewportSizePx = 1000))
        assertTrue(isFeedNearEnd(0f, viewportSizePx = 1000))
        assertFalse(isFeedNearEnd(2500.5f, viewportSizePx = 1000))
        assertFalse(isFeedNearEnd(null, viewportSizePx = 1000))
        assertFalse(isFeedNearEnd(0f, viewportSizePx = 0))
    }

    @Test
    fun `applyFeedEngagement updates only the matching post for cache persistence`() {
        val items = listOf(post("p1"), post("p2"))
        val snapshot = FeedEngagementSnapshot(
            liked = true,
            reposted = true,
            likesCount = 11,
            repostsCount = 4,
        )
        val updated = applyFeedEngagement(items, "p1", snapshot)
        assertEquals(items[1], updated[1])
        assertTrue(updated[0].likedByMe)
        assertEquals(11, updated[0].likeCount)
        assertTrue(updated[0].repostedByMe)
        assertEquals(4, updated[0].repostCount)
        assertEquals(items, applyFeedEngagement(items, "missing", snapshot))
    }
}
