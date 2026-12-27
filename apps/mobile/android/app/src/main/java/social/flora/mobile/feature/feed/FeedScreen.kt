package social.flora.mobile.feature.feed

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.platform.system.connectivity.ConnectivityLogic
import social.flora.platform.system.share.PlatformShare
import social.flora.platform.system.share.ShareLogic
import social.flora.ui.FloraActivity
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraPrimaryButton
import social.flora.ui.FloraSearchSwap
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTabPager
import social.flora.ui.FloraTabPagerState
import social.flora.ui.FloraTextStyles
import social.flora.ui.Ionicon
import social.flora.ui.RnChipTabs
import social.flora.ui.RnTabScreenHeader
import social.flora.ui.rememberFloraTabPagerState
import social.flora.ui.rnTextStyle

/** Open post ⋮ menu: target post and the trigger bounds in root px. */
private data class FeedMenuTarget(val postUuid: String, val anchor: Rect)

/** Viewport proximity snapshot driving RN `onEndReached` -> `onApproachingEnd`. */
private data class FeedEndSignal(
    val nearEnd: Boolean,
    val nextCursor: String?,
    val itemCount: Int,
)

/**
 * RN `(tabs)/feed/index.tsx` replica: collapsible header («Лента», search and
 * create buttons, «Рекомендации»/«Подписки» chip tabs), a paged feed list of
 * [FeedPostCard] rows and the bottom shell tab bar. Data comes from
 * `/api/auth/feed` through [FeedApi]; the debug fixtures mirror the RN
 * visual baselines (`feed`, `feed_scrolled`, `feed_after_scroll_media`,
 * `feed_lightbox`).
 *
 * The real path adds cursor pagination, pull-to-refresh, the has-new banner
 * poll and in-feed search; fixtures stay deterministic and offline (search
 * filters the fixture dataset locally, comments are local).
 */
@Composable
fun FeedScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val fixture = LocalFloraShellFixture.current
    val density = LocalDensity.current
    val context = LocalContext.current
    val api = remember(runtime) { FeedApi(runtime.apiClient) }
    val share = remember(context) { PlatformShare(context) }

    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val headerHeightDp: Dp = statusTop + sPx(101).dp
    val headerHeightPx = with(density) { headerHeightDp.roundToPx() }
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val listPaddingBottom = sPx(59).dp + maxOf(navBottom, sPx(8).dp) + sPx(15).dp

    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current
    var activeTab by rememberSaveable { mutableIntStateOf(0) }
    val initialTab = remember { activeTab }
    val pager = rememberFloraTabPagerState(
        pageCount = FeedKind.entries.size,
        initialIndex = initialTab.coerceIn(0, FeedKind.entries.lastIndex),
        onCommitIndex = { index -> activeTab = index },
    )
    var lightbox by remember(fixture) {
        mutableStateOf(
            feedLightboxFixtureTarget(
                fixture = fixture,
                posts = FeedFixture.list(FeedKind.RECOMMENDATIONS, fixture),
            ),
        )
    }
    var viewerUsername by remember(fixture) {
        mutableStateOf(FeedFixture.viewerUsernameFor(fixture))
    }
    var engagement by remember { mutableStateOf(FeedEngagementState()) }
    var openMenu by remember { mutableStateOf<FeedMenuTarget?>(null) }
    var deleteTarget by remember { mutableStateOf<FeedPost?>(null) }
    var deleteError by remember { mutableStateOf(false) }
    var editPost by remember { mutableStateOf<FeedPost?>(null) }
    var commentsOpenPostUuid by remember { mutableStateOf<String?>(null) }
    var searchOpen by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var searchState by remember { mutableStateOf(FeedSearchState()) }
    var searchReloadToken by remember { mutableIntStateOf(0) }
    var searchRefreshing by remember { mutableStateOf(false) }
    var hasNew by remember { mutableStateOf(false) }
    val trimmedQuery = query.trim()
    val hasSearch = hasSearchQuery(query)

    val kind = if (activeTab == 0) FeedKind.RECOMMENDATIONS else FeedKind.SUBSCRIPTIONS
    val dataCache = LocalFloraDataCache.current
    val stateCache = remember { mutableStateMapOf<String, FeedListState>() }
    val network by runtime.network.collectAsState()
    val networkAllowsPrefetch = ConnectivityLogic.canWarmNetwork(network)
    var staging by remember(fixture) { mutableStateOf(FeedStagingState()) }

    val initialOffsetDp = FeedFixture.initialScrollOffsetDp(fixture)
    val isFixture = initialOffsetDp != null
    suspend fun loadFirstFeedPage(targetKind: FeedKind): FeedPage? = when (targetKind) {
        FeedKind.RECOMMENDATIONS -> api.recommendations()
        FeedKind.SUBSCRIPTIONS -> api.subscriptions()
    }
    LaunchedEffect(fixture, isFixture) {
        viewerUsername = if (isFixture) {
            FeedFixture.viewerUsernameFor(fixture)
        } else {
            api.myUsername()
        }
    }
    val initialOffsetPx = with(density) { (initialOffsetDp ?: 0f).dp.roundToPx() }
    val listStates = remember(fixture) {
        arrayOf(
            if (isFixture) {
                LazyListState(
                    firstVisibleItemIndex = 1,
                    firstVisibleItemScrollOffset = initialOffsetPx,
                )
            } else {
                LazyListState()
            },
            LazyListState(),
        )
    }
    val activeListState = listStates[activeTab.coerceIn(0, listStates.lastIndex)]
    val searchListState = remember(fixture) { LazyListState() }
    var pendingFeedScroll by remember(fixture) { mutableStateOf<Pair<Int, Int>?>(null) }

    fun closeSearch() {
        pendingFeedScroll = activeListState.firstVisibleItemIndex to activeListState.firstVisibleItemScrollOffset
        focusManager.clearFocus(force = true)
        searchOpen = false
        query = ""
        searchState = FeedSearchState()
        searchRefreshing = false
    }
    LaunchedEffect(pendingFeedScroll) {
        val saved = pendingFeedScroll ?: return@LaunchedEffect
        withFrameNanos { }
        focusManager.clearFocus(force = true)
        if (!searchOpen && !hasSearch) {
            activeListState.scrollToItem(saved.first, saved.second)
        }
        pendingFeedScroll = null
    }
    // Back priority (LIFO of composed handlers): dialog > menu > edit sheet >
    // lightbox > search.
    BackHandler(enabled = searchOpen || hasSearch) { closeSearch() }
    BackHandler(enabled = lightbox != null) { lightbox = null }
    BackHandler(enabled = openMenu != null) { openMenu = null }
    BackHandler(enabled = deleteTarget != null) { deleteTarget = null }
    BackHandler(enabled = deleteError) { deleteError = false }

    suspend fun loadFeedKind(targetKind: FeedKind) {
        val key = targetKind.key
        if (isFixture) {
            stateCache[key] = FeedListState(
                items = FeedFixture.list(targetKind, fixture),
                loading = false,
                error = false,
            )
            return
        }
        val cachedKey = feedCacheKey(targetKind)
        val cached = stateCache[key] ?: dataCache?.peek<FeedListState>(cachedKey)
        val showLoading = cached == null || cached.items.isEmpty()
        stateCache[key] = (cached ?: FeedListState()).copy(
            loading = showLoading,
            error = false,
            loadingMore = false,
            refreshing = false,
        )
        val loaded = if (dataCache != null) {
            dataCache.fetch(cachedKey, FloraPreloadTtl.DEFAULT_MS) {
                loadFirstFeedPage(targetKind)?.let { page -> applyFeedPage(page) }
            }
        } else {
            loadFirstFeedPage(targetKind)?.let { page -> applyFeedPage(page) }
        }
        if (loaded == null) {
            val current = stateCache[key] ?: cached ?: FeedListState()
            if (!current.refreshing) {
                stateCache[key] = current.copy(loading = false, error = true)
            }
        } else {
            stateCache[key] = loaded
        }
    }
    LaunchedEffect(activeTab, fixture, dataCache) {
        loadFeedKind(kind)
    }
    // Both pager panes stay mounted in RN (two feed queries), so warm the
    // neighbour kind once to avoid an empty page while swiping.
    LaunchedEffect(fixture, dataCache) {
        val neighbour = if (initialTab == 0) FeedKind.SUBSCRIPTIONS else FeedKind.RECOMMENDATIONS
        loadFeedKind(neighbour)
    }

    fun feedStateFor(targetKind: FeedKind): FeedListState = stateCache[targetKind.key] ?: if (isFixture) {
        FeedListState()
    } else {
        dataCache?.peek<FeedListState>(feedCacheKey(targetKind)) ?: FeedListState()
    }
    val state = feedStateFor(kind)
    val posts = state.items
    val nowMs = remember { System.currentTimeMillis() }

    fun persistFeedState(kindKey: String, updated: FeedListState) {
        stateCache[kindKey] = updated
        if (!isFixture) dataCache?.put(feedCacheKey(kindKey), updated)
    }

    fun updateAllFeedStates(transform: (FeedListState) -> FeedListState) {
        for (feedKind in FeedKind.entries) {
            val stored = stateCache[feedKind.key] ?: (
                if (isFixture) null else dataCache?.peek<FeedListState>(feedCacheKey(feedKind))
            ) ?: continue
            val updated = transform(stored)
            if (updated != stored) persistFeedState(feedKind.key, updated)
        }
    }

    fun attachStagedFeed(force: Boolean) {
        if (isFixture) return
        val staged = staging
        if (!staged.hasStagedPage) return
        val targetKind = staged.kind ?: return
        val list = stateCache[targetKind.key] ?: return
        val outcome = attachFeedStagedPage(
            list = list,
            staging = staged,
            settled = FloraActivity.isSettled(),
            force = force,
        )
        staging = outcome.staging
        if (outcome.attached) persistFeedState(targetKind.key, outcome.list)
    }

    fun maybeStartStagedPrefetch() {
        if (isFixture) return
        val current = stateCache[kind.key] ?: return
        val plan = planFeedPrefetch(
            state = current,
            staging = staging,
            kind = kind,
            isActivePane = true,
            isSearching = hasSearch,
            networkAllowsPrefetch = networkAllowsPrefetch,
        ) ?: return
        staging = plan.staging
        val requestKind = plan.kind
        val requestCursor = plan.cursor
        scope.launch {
            val page = when (requestKind) {
                FeedKind.RECOMMENDATIONS -> api.recommendations(requestCursor)
                FeedKind.SUBSCRIPTIONS -> api.subscriptions(requestCursor)
            }
            if (page == null) {
                staging = failFeedStagedRequest(staging, requestKind, requestCursor)
                return@launch
            }
            if (!staging.acceptsStagedPage(requestKind, requestCursor)) return@launch
            val currentList = stateCache[requestKind.key] ?: return@launch
            val outcome = onFeedStagedPageLoaded(
                list = currentList,
                staging = staging,
                kind = requestKind,
                requestCursor = requestCursor,
                page = page,
                settled = FloraActivity.isSettled(),
            )
            staging = outcome.staging
            if (outcome.attached) persistFeedState(requestKind.key, outcome.list)
        }
    }

    fun onFeedApproachingEnd() {
        if (isFixture) return
        attachStagedFeed(force = true)
        maybeStartStagedPrefetch()
    }

    // RN `useEffect([generatedAt, kind])`: drop staged work tied to the old tail.
    LaunchedEffect(kind, state.generatedAt, fixture) {
        staging = FeedStagingState()
    }

    var feedActivitySettled by remember { mutableStateOf(FloraActivity.isSettled()) }
    DisposableEffect(isFixture) {
        if (isFixture) {
            onDispose { }
        } else {
            feedActivitySettled = FloraActivity.isSettled()
            val unsubscribe = FloraActivity.subscribeSettled { settledValue ->
                scope.launch { feedActivitySettled = settledValue }
            }
            onDispose { unsubscribe() }
        }
    }
    LaunchedEffect(feedActivitySettled, fixture, dataCache) {
        if (!isFixture && feedActivitySettled) {
            attachStagedFeed(force = false)
        }
    }

    LaunchedEffect(hasSearch, trimmedQuery, searchReloadToken, fixture, activeTab) {
        if (!hasSearch) {
            searchState = FeedSearchState()
            searchRefreshing = false
            return@LaunchedEffect
        }
        if (isFixture) {
            val dataset = FeedFixture.list(kind, fixture)
            searchState = applySearchResult(trimmedQuery, filterFeedPosts(dataset, trimmedQuery))
            searchRefreshing = false
            return@LaunchedEffect
        }
        val refreshing = searchRefreshing
        searchState = if (refreshing) {
            searchState.copy(query = trimmedQuery, loading = false, error = false)
        } else {
            beginSearch(trimmedQuery)
        }
        if (!refreshing) delay(250L)
        val previous = searchState
        val result = api.search(trimmedQuery, 40)
        searchState = if (result == null && previous.items.isNotEmpty()) {
            previous.copy(query = trimmedQuery, loading = false, error = false)
        } else {
            applySearchResult(trimmedQuery, result)
        }
        searchRefreshing = false
    }

    val recommendationsGeneratedAt = feedStateFor(FeedKind.RECOMMENDATIONS).generatedAt
    LaunchedEffect(fixture, isFixture, recommendationsGeneratedAt) {
        if (isFixture || recommendationsGeneratedAt == null) {
            hasNew = false
            return@LaunchedEffect
        }
        hasNew = false
        while (true) {
            val has = api.hasNew(recommendationsGeneratedAt)
            hasNew = has
            if (has) break
            delay(30_000L)
        }
    }

    LaunchedEffect(
        activeTab,
        fixture,
        isFixture,
        hasSearch,
        activeListState,
        networkAllowsPrefetch,
        dataCache,
    ) {
        if (isFixture || hasSearch) return@LaunchedEffect
        val key = kind.key
        snapshotFlow {
            val info = activeListState.layoutInfo
            val visible = info.visibleItemsInfo
            val last = visible.lastOrNull()
            val current = stateCache[key]
            val nearEnd = if (last == null || current == null) {
                false
            } else {
                val rows = if (visible.size > 1) visible.filter { it.index != 0 } else visible
                val sample = rows.ifEmpty { visible }
                val averageHeight = sample.sumOf { it.size }.toFloat() / sample.size
                val distance = feedDistanceToEndPx(
                    lastVisibleIndex = last.index,
                    lastVisibleBottomPx = last.offset + last.size,
                    viewportEndOffsetPx = info.viewportEndOffset,
                    totalItemCount = info.totalItemsCount,
                    averageItemHeightPx = averageHeight,
                )
                isFeedNearEnd(
                    distanceToEndPx = distance,
                    viewportSizePx = info.viewportEndOffset - info.viewportStartOffset,
                )
            }
            FeedEndSignal(
                nearEnd = nearEnd,
                nextCursor = current?.nextCursor,
                itemCount = current?.items?.size ?: 0,
            )
        }
            .distinctUntilChanged()
            .collect { signal ->
                if (signal.nearEnd) onFeedApproachingEnd()
            }
    }

    fun removePostFromCache(postUuid: String) {
        updateAllFeedStates { entry ->
            entry.copy(items = entry.items.filterNot { it.postUuid == postUuid })
        }
        searchState = searchState.copy(
            items = searchState.items.filterNot { it.postUuid == postUuid },
        )
    }

    fun updatePostText(postUuid: String, content: String) {
        updateAllFeedStates { entry ->
            entry.copy(
                items = entry.items.map { post ->
                    if (post.postUuid == postUuid) post.copy(text = content) else post
                },
            )
        }
        searchState = searchState.copy(
            items = searchState.items.map { post ->
                if (post.postUuid == postUuid) post.copy(text = content) else post
            },
        )
    }

    fun incrementCommentCount(postUuid: String) {
        updateAllFeedStates { entry ->
            entry.copy(items = bumpCommentCount(entry.items, postUuid))
        }
        if (searchState.items.isNotEmpty()) {
            searchState = searchState.copy(items = bumpCommentCount(searchState.items, postUuid))
        }
    }

    fun applyEngagementToFeeds(postUuid: String, snapshot: FeedEngagementSnapshot) {
        if (isFixture) return
        updateAllFeedStates { entry ->
            entry.copy(items = applyFeedEngagement(entry.items, postUuid, snapshot))
        }
    }

    fun toggleLike(post: FeedPost) {
        val transition = engagement.beginLike(post) ?: return
        if (isFixture) {
            engagement = transition.optimisticState.completeLikeFixture(transition)
            return
        }
        engagement = transition.optimisticState
        applyEngagementToFeeds(post.postUuid, engagement.snapshotFor(post))
        scope.launch {
            val result = if (transition.nextLiked) {
                api.like(post.postUuid)
            } else {
                api.unlike(post.postUuid)
            }
            engagement = engagement.completeLike(transition, result)
            applyEngagementToFeeds(post.postUuid, engagement.snapshotFor(post))
        }
    }

    fun toggleRepost(post: FeedPost) {
        val transition = engagement.beginRepost(post) ?: return
        if (isFixture) {
            engagement = transition.optimisticState.completeRepostFixture(transition)
            return
        }
        engagement = transition.optimisticState
        applyEngagementToFeeds(post.postUuid, engagement.snapshotFor(post))
        scope.launch {
            val result = if (transition.nextReposted) {
                api.repost(post.postUuid)
            } else {
                api.unrepost(post.postUuid)
            }
            engagement = engagement.completeRepost(transition, result)
            applyEngagementToFeeds(post.postUuid, engagement.snapshotFor(post))
        }
    }

    fun confirmDelete(post: FeedPost) {
        deleteTarget = null
        if (isFixture) {
            removePostFromCache(post.postUuid)
            return
        }
        scope.launch {
            if (api.deletePost(post.postUuid)) {
                removePostFromCache(post.postUuid)
            } else {
                deleteError = true
            }
        }
    }

    fun refreshFeedKind(refreshingKind: FeedKind) {
        if (isFixture) return
        val key = refreshingKind.key
        val current = stateCache[key] ?: FeedListState(loading = false)
        if (current.refreshing) return
        staging = FeedStagingState()
        dataCache?.invalidate(feedCacheKey(refreshingKind))
        stateCache[key] = current.beginRefresh()
        val refreshingTab = FeedKind.entries.indexOf(refreshingKind)
        val targetListState = listStates[refreshingTab.coerceIn(0, listStates.lastIndex)]
        scope.launch {
            val loader: suspend () -> FeedListState? = {
                loadFirstFeedPage(refreshingKind)?.let { page -> applyFeedPage(page) }
            }
            val refreshed = if (dataCache != null) {
                dataCache.fetch(
                    feedCacheKey(refreshingKind),
                    FloraPreloadTtl.DEFAULT_MS,
                    force = true,
                    loader = loader,
                )
            } else {
                loader()
            }
            val latest = stateCache[key] ?: FeedListState(loading = false)
            if (refreshed == null) {
                val failed = latest.failRefresh()
                stateCache[key] = if (failed.items.isEmpty()) failed.copy(error = true) else failed
            } else {
                stateCache[key] = refreshed
                if (activeTab == refreshingTab) {
                    targetListState.scrollToItem(0)
                }
                if (refreshingKind == FeedKind.RECOMMENDATIONS) hasNew = false
            }
        }
    }

    fun refreshActive() {
        refreshFeedKind(kind)
    }

    fun refreshFeeds() {
        if (isFixture) return
        stateCache.remove(FeedKind.SUBSCRIPTIONS.key)
        dataCache?.invalidate(feedCacheKey(FeedKind.SUBSCRIPTIONS))
        staging = FeedStagingState()
        hasNew = false
        refreshActive()
    }

    fun refreshSearch() {
        if (!hasSearch) return
        if (isFixture) {
            val dataset = FeedFixture.list(kind, fixture)
            searchState = applySearchResult(trimmedQuery, filterFeedPosts(dataset, trimmedQuery))
            searchRefreshing = false
            return
        }
        if (searchRefreshing) return
        searchRefreshing = true
        searchReloadToken++
    }

    val tabLabels = listOf(
        strings.get("mobile.common.recommendations"),
        strings.get("mobile.common.subscriptions"),
    )
    val collapsePx by remember(activeListState, headerHeightPx, fixture) {
        derivedStateOf {
            when (fixture) {
                FloraShellFixture.Feed,
                FloraShellFixture.FeedMenuSheet,
                -> 0
                FloraShellFixture.FeedScrolled,
                FloraShellFixture.FeedLightbox,
                -> headerHeightPx
                else -> {
                    val first = activeListState.layoutInfo.visibleItemsInfo.firstOrNull()
                    when {
                        first == null -> 0
                        first.index == 0 -> (-first.offset).coerceIn(0, headerHeightPx)
                        else -> headerHeightPx
                    }
                }
            }
        }
    }
    val headerCollapsePx = if (searchOpen || hasSearch) 0 else collapsePx
    val searchQueryPending = hasSearch && searchState.query != trimmedQuery
    val searchDisplayedPosts = when {
        hasSearch && !searchQueryPending -> searchState.items
        else -> emptyList()
    }
    val searchDisplayedLoading = searchState.loading || searchQueryPending
    val searchDisplayedFailed = !searchQueryPending && searchState.error && !searchState.loading
    val scrollActivityState = if (hasSearch) searchListState else activeListState
    // The active pane state is the reporter owner so staged pages attach only
    // after scroll settles; each pager pane keeps its own LazyListState.
    FloraListScrollActivity(state = scrollActivityState, owner = scrollActivityState)
    val showNewPostsBanner = !isFixture && shouldShowNewPostsBanner(kind, hasSearch, hasNew)

    val postCardContent: @Composable (FeedPost) -> Unit = { post ->
        FeedPostCard(
            post = post,
            engagement = engagement.snapshotFor(post),
            nowMs = nowMs,
            strings = strings,
            likePending = engagement.isLikePending(post.postUuid),
            repostPending = engagement.isRepostPending(post.postUuid),
            moreMenuOpen = openMenu?.postUuid == post.postUuid,
            commentsOpen = commentsOpenPostUuid == post.postUuid,
            singleImageRatio = FeedFixture.imageRatioFor(post.postUuid),
            onImageClick = { imageIndex ->
                openFeedLightbox(post, imageIndex)?.let { target ->
                    lightbox = target
                }
            },
            onToggleLike = { toggleLike(post) },
            onToggleRepost = { toggleRepost(post) },
            onToggleComments = {
                commentsOpenPostUuid = if (commentsOpenPostUuid == post.postUuid) {
                    null
                } else {
                    post.postUuid
                }
            },
            onMoreClick = { bounds ->
                openMenu = FeedMenuTarget(post.postUuid, bounds)
            },
            comments = { open ->
                FeedCommentsPanel(
                    postUuid = post.postUuid,
                    open = open,
                    isFixture = isFixture,
                    viewerUsername = viewerUsername,
                    api = api,
                    nowMs = nowMs,
                    strings = strings,
                    onCommentAdded = { uuid -> incrementCommentCount(uuid) },
                )
            },
        )
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.FEED,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            val feedPageBody: @Composable (FeedKind, Int) -> Unit = { pageKind, pageIndex ->
                val pageState = feedStateFor(pageKind)
                val pagePosts = pageState.items
                val body: @Composable () -> Unit = {
                    if (pagePosts.isEmpty()) {
                        FeedEmptyState(
                            loading = pageState.loading,
                            failed = pageState.error && !pageState.loading,
                            activeTab = pageIndex,
                            searching = false,
                            headerHeightDp = headerHeightDp,
                            strings = strings,
                        )
                    } else {
                        LazyColumn(
                            state = listStates[pageIndex.coerceIn(0, listStates.lastIndex)],
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(bottom = listPaddingBottom),
                        ) {
                            item(key = "feed_chrome_spacer") {
                                Spacer(Modifier.height(headerHeightDp))
                            }
                            items(pagePosts, key = { it.postUuid }) { post ->
                                postCardContent(post)
                            }
                            if (!isFixture && pageState.loadingMore && pagePosts.isNotEmpty()) {
                                item(key = "feed_loading_more") {
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(vertical = sPx(20).dp),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        CircularProgressIndicator(
                                            color = palette.greenLight,
                                            strokeWidth = 2.dp,
                                            modifier = Modifier.size(sPx(20).dp),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
                if (isFixture) {
                    body()
                } else {
                    FeedPullToRefresh(
                        refreshing = pageState.refreshing,
                        onRefresh = { refreshFeedKind(pageKind) },
                    ) {
                        body()
                    }
                }
            }
            val searchBody: @Composable () -> Unit = {
                val body: @Composable () -> Unit = {
                    if (searchDisplayedPosts.isEmpty()) {
                        FeedEmptyState(
                            loading = searchDisplayedLoading,
                            failed = searchDisplayedFailed,
                            activeTab = activeTab,
                            searching = true,
                            headerHeightDp = headerHeightDp,
                            strings = strings,
                        )
                    } else {
                        LazyColumn(
                            state = searchListState,
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(bottom = listPaddingBottom),
                        ) {
                            item(key = "feed_chrome_spacer") {
                                Spacer(Modifier.height(headerHeightDp))
                            }
                            items(searchDisplayedPosts, key = { it.postUuid }) { post ->
                                postCardContent(post)
                            }
                        }
                    }
                }
                if (isFixture) {
                    body()
                } else {
                    FeedPullToRefresh(
                        refreshing = searchRefreshing,
                        onRefresh = { refreshSearch() },
                    ) {
                        body()
                    }
                }
            }
            if (hasSearch) {
                searchBody()
            } else {
                FloraTabPager(
                    state = pager,
                    enabled = !searchOpen && !hasSearch,
                    modifier = Modifier.fillMaxSize(),
                ) { index ->
                    val pageKind = FeedKind.entries.getOrNull(index) ?: FeedKind.RECOMMENDATIONS
                    feedPageBody(pageKind, index)
                }
            }

            if (searchOpen || headerCollapsePx < headerHeightPx) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .fillMaxWidth()
                        .height(headerHeightDp)
                        .graphicsLayer { translationY = -headerCollapsePx.toFloat() },
                ) {
                    FloraSearchSwap(
                        searchActive = searchOpen,
                        modifier = Modifier.fillMaxSize(),
                        idle = {
                            FeedHeader(
                                title = strings.get("mobile.shell.tab.feed"),
                                tabLabels = tabLabels,
                                selectedTab = activeTab,
                                onSelectTab = { index ->
                                    if (!searchOpen && index != activeTab) pager.selectIndex(index)
                                },
                                pager = pager,
                                strings = strings,
                                onMenu = menu?.let { state ->
                                    { if (!searchOpen) state.open() }
                                },
                                onSearch = { if (!searchOpen) searchOpen = true },
                                onCreate = {
                                    if (!searchOpen) {
                                        runtime.navigator.navigate(FloraRoute(FloraSurface.FEED_COMPOSE))
                                    }
                                },
                                modifier = Modifier.fillMaxSize(),
                            )
                        },
                        search = {
                            FeedSearchHeader(
                                value = query,
                                placeholder = strings.get("mobile.feed.search_placeholder"),
                                clearLabel = strings.get("mobile.feed.search_clear"),
                                onValueChange = { value ->
                                    query = value
                                    searchRefreshing = false
                                },
                                onClose = { closeSearch() },
                                modifier = Modifier.fillMaxSize(),
                            )
                        },
                    )
                }
            }

            if (showNewPostsBanner) {
                FeedNewPostsBanner(
                    text = strings.get("mobile.shell.new_posts"),
                    onClick = { refreshFeeds() },
                    modifier = Modifier
                        .align(Alignment.TopCenter)
                        .padding(top = headerHeightDp + sPx(10).dp)
                        .graphicsLayer { translationY = -headerCollapsePx.toFloat() },
                )
            }

            // RN `statusBarFill`: opaque bg above the scrolling content.
            Box(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .fillMaxWidth()
                    .height(statusTop)
                    .background(palette.bg),
            )

            FloraTabBar(
                selected = FloraTab.FEED,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            // RN `feed_lightbox_host.tsx`: the layer carries zIndex 2000, so it
            // dims the tab bar and every feed node despite the accessibility
            // tree listing the tab bar after the lightbox.
            if (lightbox != null) {
                FeedLightboxOverlay(
                    strings = strings,
                    statusTop = statusTop,
                    navBottom = navBottom,
                    onClose = { lightbox = null },
                )
            }

            val menuTarget = openMenu
            val menuPost = menuTarget?.let { target ->
                searchDisplayedPosts.firstOrNull { it.postUuid == target.postUuid }
                    ?: posts.firstOrNull { it.postUuid == target.postUuid }
            }
            if (menuTarget != null && menuPost != null) {
                val isOwn = isOwnFeedPost(menuPost, viewerUserUuid = null, viewerUsername = viewerUsername)
                FeedPostMenuOverlay(
                    actions = postMoreMenuItems(isOwnPost = isOwn, canDeletePost = isOwn),
                    anchor = menuTarget.anchor,
                    strings = strings,
                    onAction = { action ->
                        when (action) {
                            FeedPostMenuAction.EDIT -> {
                                editPost = menuPost
                                openMenu = null
                            }

                            FeedPostMenuAction.DELETE -> {
                                deleteTarget = menuPost
                                openMenu = null
                            }

                            FeedPostMenuAction.SHARE -> {
                                if (fixture != FloraShellFixture.None) {
                                    openMenu = null
                                } else {
                                    ShareLogic.postPayload(
                                        postUuid = menuPost.postUuid,
                                        content = menuPost.text,
                                        authorHandle = menuPost.authorUsername,
                                    )?.let { payload ->
                                        share.share(payload, strings.get("mobile.feed.post_more.share"))
                                    }
                                    openMenu = null
                                }
                            }

                            else -> openMenu = null
                        }
                    },
                    onDismiss = { openMenu = null },
                )
            }

            val pendingDelete = deleteTarget
            if (pendingDelete != null) {
                FloraConfirmDialog(
                    title = strings.get("mobile.feed.delete.confirm_title"),
                    message = strings.get("mobile.feed.delete.confirm_body"),
                    confirmLabel = strings.get("mobile.common.delete"),
                    onConfirm = { confirmDelete(pendingDelete) },
                    onDismiss = { deleteTarget = null },
                    cancelLabel = strings.get("mobile.common.cancel"),
                    destructive = true,
                )
            }

            if (deleteError) {
                FeedAlertDialog(
                    title = strings.get("mobile.feed.delete.error_title"),
                    message = strings.get("mobile.feed.delete.error_body"),
                    confirmLabel = strings.get("mobile.common.close"),
                    onDismiss = { deleteError = false },
                )
            }

            val editingPost = editPost
            if (editingPost != null) {
                EditPostSheet(
                    post = editingPost,
                    statusTop = statusTop,
                    navBottom = navBottom,
                    strings = strings,
                    onDismiss = { editPost = null },
                    onSave = { text ->
                        if (isFixture) {
                            val clamped = clampFeedPostContent(text)
                            updatePostText(editingPost.postUuid, clamped)
                            clamped
                        } else {
                            val updated = api.updatePost(editingPost.postUuid, text)
                            if (updated != null) {
                                updatePostText(editingPost.postUuid, updated.content)
                                updated.content
                            } else {
                                null
                            }
                        }
                    },
                    onSaved = { editPost = null },
                )
            }
        }
    }
}

@Composable
private fun FeedHeader(
    title: String,
    tabLabels: List<String>,
    selectedTab: Int,
    onSelectTab: (Int) -> Unit,
    strings: FloraStrings,
    onMenu: (() -> Unit)?,
    onSearch: () -> Unit,
    onCreate: () -> Unit,
    modifier: Modifier = Modifier,
    pager: FloraTabPagerState? = null,
) {
    val palette = LocalFloraPalette.current
    RnTabScreenHeader(
        title = title,
        onMenu = onMenu,
        modifier = modifier,
        trailing = {
            FeedHeaderButton(
                icon = "search-outline",
                iconSize = 22,
                color = palette.gray,
                label = strings.get("mobile.common.search"),
                shiftXDp = -1f / 3f,
                shiftYDp = 0f,
                onClick = onSearch,
            )
            // RN `trailingActions` keeps a 4 dp gap between search and create.
            Spacer(Modifier.width(4.dp))
            FeedHeaderButton(
                icon = "add",
                iconSize = 24,
                color = palette.greenLight,
                label = strings.get("mobile.shell.create_post"),
                shiftXDp = -1f / 3f,
                shiftYDp = -1f / 3f,
                onClick = onCreate,
            )
        },
        tabs = {
            RnChipTabs(
                labels = tabLabels,
                selectedIndex = selectedTab,
                onSelect = onSelectTab,
                pager = pager,
            )
        },
    )
}

@Composable
private fun FeedSearchHeader(
    value: String,
    placeholder: String,
    clearLabel: String,
    onValueChange: (String) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val focusRequester = remember { FocusRequester() }
    val interaction = remember { MutableInteractionSource() }
    LaunchedEffect(Unit) {
        runCatching { focusRequester.requestFocus() }
    }
    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.bg),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(45).dp)
                    .padding(horizontal = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = sPx(45).dp)
                        .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
                        .padding(horizontal = sPx(14).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
                ) {
                    Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
                    Box(
                        modifier = Modifier.weight(1f),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (value.isEmpty()) {
                            Text(
                                text = placeholder,
                                style = rnTextStyle(
                                    fontSize = 15,
                                    weight = FontWeight.Light,
                                    color = palette.gray,
                                    letterSpacing = 0.45,
                                ),
                                maxLines = 1,
                            )
                        }
                        BasicTextField(
                            value = value,
                            onValueChange = onValueChange,
                            singleLine = true,
                            interactionSource = interaction,
                            textStyle = rnTextStyle(
                                fontSize = 15,
                                weight = FontWeight.Light,
                                color = palette.whiteTemplate,
                                letterSpacing = 0.45,
                            ),
                            cursorBrush = SolidColor(palette.greenLight),
                            modifier = Modifier
                                .fillMaxWidth()
                                .focusRequester(focusRequester),
                        )
                    }
                    Box(
                        modifier = Modifier
                            .size(sPx(28).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onClose,
                            )
                            .semantics { contentDescription = clearLabel },
                        contentAlignment = Alignment.Center,
                    ) {
                        Ionicon(
                            name = "add",
                            size = sPx(24).sp,
                            color = palette.greenLight,
                            modifier = Modifier.graphicsLayer { rotationZ = 45f },
                        )
                    }
                }
            }
            Spacer(Modifier.height(sPx(5).dp))
            // RN swaps the chip strip for search suggestion tags; keep its slot height.
            Spacer(Modifier.height(sPx(35).dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.hairline),
            )
        }
    }
}

@Composable
private fun FeedNewPostsBanner(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = RoundedCornerShape(999.dp)
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp)
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clip(shape)
            .border(1.dp, palette.overlay(0.28f), shape)
            .background(palette.overlay(0.12f))
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(14).dp, vertical = sPx(9).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.Center,
    ) {
        Ionicon(name = "arrow-up-outline", size = sPx(14).sp, color = palette.greenLight)
        Spacer(Modifier.width(sPx(7).dp))
        Text(
            text = text,
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.greenLight,
                letterSpacing = 0.39,
                textAlign = TextAlign.Center,
            ),
            textAlign = TextAlign.Center,
            maxLines = 2,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FeedPullToRefresh(
    refreshing: Boolean,
    onRefresh: () -> Unit,
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val state = rememberPullToRefreshState()
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = onRefresh,
        modifier = Modifier.fillMaxSize(),
        state = state,
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = state,
                isRefreshing = refreshing,
                modifier = Modifier.align(Alignment.TopCenter),
                color = palette.greenLight,
            )
        },
    ) {
        content()
    }
}

@Composable
private fun FeedHeaderButton(
    icon: String,
    iconSize: Int,
    color: Color,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
) {
    val density = LocalDensity.current
    val shiftX = with(density) { shiftXDp.dp.toPx() }
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(
            name = icon,
            size = sPx(iconSize).sp,
            color = color,
            modifier = Modifier.graphicsLayer {
                translationX = shiftX
                translationY = shiftY
            },
        )
    }
}

/**
 * RN `FeedLightboxLayer`: full-screen 0.85 black backdrop closing on tap,
 * with a padded contain frame (16 dp sides, inset + 16 dp top/bottom). Fades in
 * over `LIGHTBOX_FADE_MS` with Reanimated's default timing. The real FRC decode
 * is outside this scope; the frame is the D7 placeholder.
 */
@Composable
internal fun FeedLightboxOverlay(
    strings: FloraStrings,
    statusTop: Dp,
    navBottom: Dp,
    onClose: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val closeLabel = strings.get("mobile.feed.lightbox_close")
    val fade = remember { Animatable(0f) }
    LaunchedEffect(Unit) {
        fade.animateTo(
            targetValue = 1f,
            animationSpec = tween(
                durationMillis = FloraMotion.LIGHTBOX_FADE_MS,
                easing = FloraEasing.ReanimatedDefault,
            ),
        )
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .graphicsLayer { alpha = fade.value }
            .background(FeedLightboxScrim)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClose,
            )
            .semantics { contentDescription = closeLabel }
            .padding(horizontal = sPx(16).dp)
            .padding(
                top = statusTop + sPx(16).dp,
                bottom = navBottom + sPx(16).dp,
            ),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .clip(RoundedCornerShape(sPx(5).dp))
                .background(palette.overlay(0.05f)),
        )
    }
}

/** RN `rgba(0, 0, 0, 0.85)` backdrop of the feed lightbox. */
private val FeedLightboxScrim = Color.Black.copy(alpha = 0.85f)

/** Single-action message dialog for failed mutations (RN `Alert.alert(title, message)`). */
@Composable
internal fun FeedAlertDialog(
    title: String,
    message: String,
    confirmLabel: String,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(16).dp)
    Box(
        modifier = Modifier.fillMaxSize(),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(palette.bg.copy(alpha = 0.55f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onDismiss,
                ),
        )
        Column(
            modifier = Modifier
                .padding(horizontal = sPx(12).dp)
                .fillMaxWidth()
                .clip(shape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.grayDivider, shape)
                .padding(sPx(16).dp),
        ) {
            Text(
                text = title,
                style = FloraTextStyles.title(),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(sPx(8).dp))
            Text(
                text = message,
                style = FloraTextStyles.secondary(),
            )
            Spacer(Modifier.height(sPx(16).dp))
            FloraPrimaryButton(
                text = confirmLabel,
                onClick = onDismiss,
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(44).dp),
            )
        }
    }
}

@Composable
private fun FeedEmptyState(
    loading: Boolean,
    failed: Boolean,
    activeTab: Int,
    searching: Boolean,
    headerHeightDp: Dp,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    val hint = when {
        loading -> ""
        failed -> strings.get("mobile.feed.load_error")
        searching -> strings.get("mobile.feed.search_empty")
        activeTab == 1 -> strings.get("mobile.feed.empty_subscriptions")
        else -> strings.get("mobile.feed.empty")
    }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = headerHeightDp)
            .padding(horizontal = sPx(15).dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (loading) {
            CircularProgressIndicator(
                color = palette.greenLight,
                strokeWidth = 2.dp,
                modifier = Modifier
                    .padding(vertical = sPx(20).dp)
                    .size(sPx(20).dp),
            )
        } else {
            Text(
                text = hint,
                modifier = Modifier.padding(top = sPx(40).dp),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.45,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
        }
    }
}

/** Registers the feed surfaces on [registry]. */
fun registerFeedScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.FEED,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                FeedScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.FEED_COMPOSE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                ComposeScreen(runtime, route)
            }
        },
    )
}
