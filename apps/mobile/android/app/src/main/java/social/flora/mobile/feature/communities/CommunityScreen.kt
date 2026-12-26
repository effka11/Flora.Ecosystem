package social.flora.mobile.feature.communities

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.feature.feed.EditPostSheet
import social.flora.mobile.feature.feed.FeedAlertDialog
import social.flora.mobile.feature.feed.FeedApi
import social.flora.mobile.feature.feed.FeedCommentsPanel
import social.flora.mobile.feature.feed.FeedEngagementState
import social.flora.mobile.feature.feed.FeedLightboxOverlay
import social.flora.mobile.feature.feed.FeedLightboxTarget
import social.flora.mobile.feature.feed.FeedPost
import social.flora.mobile.feature.feed.FeedPostCard
import social.flora.mobile.feature.feed.FeedPostMenuAction
import social.flora.mobile.feature.feed.FeedPostMenuOverlay
import social.flora.mobile.feature.feed.beginLike
import social.flora.mobile.feature.feed.beginRepost
import social.flora.mobile.feature.feed.bumpCommentCount
import social.flora.mobile.feature.feed.clampFeedPostContent
import social.flora.mobile.feature.feed.completeLike
import social.flora.mobile.feature.feed.completeLikeFixture
import social.flora.mobile.feature.feed.completeRepost
import social.flora.mobile.feature.feed.completeRepostFixture
import social.flora.mobile.feature.feed.isOwnFeedPost
import social.flora.mobile.feature.feed.openFeedLightbox
import social.flora.mobile.feature.feed.postMoreMenuItems
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTabBar
import social.flora.ui.rnTextStyle

/** Open community post ⋮ menu: target post and trigger bounds in root px. */
private data class CommunityMenuTarget(val postUuid: String, val anchor: Rect)

/**
 * RN `(tabs)/communities/[slug].tsx` replica: `CommunityCardHeader` with the
 * owner compose/settings actions or member subscribe buttons, the community
 * posts list rendered with [FeedPostCard] and the feed interactions, and the
 * bottom tab bar. Fixtures mirror `community` (Flora Studio owned by the
 * viewer); the real path loads the community by slug, the signed-in viewer
 * and its posts through [CommunitiesApi].
 */
@Composable
fun CommunityScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = CommunitiesFixture.isCommunityFixture(fixture)
    val slugParam = route.param(FloraDeepLinks.PARAM_SLUG)?.trim().orEmpty()
    val slug = if (fixtureMode) {
        slugParam.ifEmpty { CommunitiesFixture.FloraSlug }
    } else {
        communityRouteSlug(slugParam)
    }
    val api = remember(runtime) { CommunitiesApi(runtime.apiClient) }
    val feedApi = remember(runtime) { FeedApi(runtime.apiClient) }
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val nowMs = remember { System.currentTimeMillis() }

    val initialCommunity = remember(fixture, slug) {
        if (fixtureMode) CommunitiesFixture.communityForSlug(slug) else null
    }
    var community by remember(fixture, slug) { mutableStateOf(initialCommunity) }
    var posts by remember(fixture, slug) {
        val initial = initialCommunity
        mutableStateOf<List<FeedPost>>(
            if (fixtureMode && initial != null) {
                CommunitiesFixture.posts(nowMs).map { post ->
                    communityPostToFeedPost(post, initial)
                }
            } else {
                emptyList()
            },
        )
    }
    var loading by remember(fixture, slug) { mutableStateOf(!fixtureMode) }
    var refreshing by remember(fixture, slug) { mutableStateOf(false) }
    var communityFailed by remember(fixture, slug) {
        mutableStateOf(fixtureMode && initialCommunity == null)
    }
    var postsLoading by remember(fixture, slug) { mutableStateOf(false) }
    var postsFailed by remember(fixture, slug) { mutableStateOf(false) }
    var postsForbidden by remember(fixture, slug) { mutableStateOf(false) }
    var reloadToken by remember { mutableIntStateOf(0) }
    var localMembersCount by remember(fixture, slug) {
        mutableStateOf(initialCommunity?.memberCount)
    }
    var membershipBusy by remember(fixture, slug) { mutableStateOf(false) }
    var membershipError by remember(fixture, slug) { mutableStateOf<String?>(null) }
    var membershipAlert by remember(fixture, slug) { mutableStateOf(false) }
    var membersOpen by remember { mutableStateOf(false) }
    var viewerUsername by remember(fixture, slug) {
        mutableStateOf(if (fixtureMode) CommunitiesFixture.ViewerUsername else null)
    }
    var viewerUuid by remember(fixture, slug) {
        mutableStateOf(if (fixtureMode) CommunitiesFixture.ViewerUserUuid else null)
    }
    var engagement by remember { mutableStateOf(FeedEngagementState()) }
    var openMenu by remember { mutableStateOf<CommunityMenuTarget?>(null) }
    var deleteTarget by remember { mutableStateOf<FeedPost?>(null) }
    var deleteError by remember { mutableStateOf(false) }
    var editPost by remember { mutableStateOf<FeedPost?>(null) }
    var commentsOpenPostUuid by remember(fixture, slug) { mutableStateOf<String?>(null) }
    var lightbox by remember { mutableStateOf<FeedLightboxTarget?>(null) }

    LaunchedEffect(fixture, slug, reloadToken) {
        if (fixtureMode) {
            val found = CommunitiesFixture.communityForSlug(slug)
            community = found
            posts = if (found != null) {
                CommunitiesFixture.posts(nowMs).map { communityPostToFeedPost(it, found) }
            } else {
                emptyList()
            }
            loading = false
            refreshing = false
            communityFailed = found == null
            postsLoading = false
            postsFailed = false
            postsForbidden = false
            localMembersCount = found?.memberCount
            membershipError = null
            viewerUsername = CommunitiesFixture.ViewerUsername
            viewerUuid = CommunitiesFixture.ViewerUserUuid
            return@LaunchedEffect
        }
        loading = community == null
        communityFailed = false
        postsForbidden = false
        postsFailed = false
        if (community == null) postsLoading = false
        val loaded = api.getBySlug(slug)
        if (loaded == null) {
            community = null
            posts = emptyList()
            communityFailed = true
            loading = false
            refreshing = false
            postsLoading = false
            return@LaunchedEffect
        }
        community = loaded
        localMembersCount = loaded.memberCount
        membershipError = null
        loading = false
        postsLoading = posts.isEmpty()
        val viewer = api.myViewer()
        viewerUsername = viewer?.username?.takeIf { it.isNotEmpty() }
        viewerUuid = viewer?.userUuid?.takeIf { it.isNotEmpty() }
        when (val result = api.posts(loaded.communityId)) {
            is CommunityPostsResult.Loaded -> {
                posts = result.posts.map { communityPostToFeedPost(it, loaded) }
            }

            CommunityPostsResult.Forbidden -> {
                posts = emptyList()
                postsForbidden = true
            }

            CommunityPostsResult.Failed -> {
                postsFailed = true
            }
        }
        postsLoading = false
        refreshing = false
    }

    val displayed = community ?: CommunityItem(
        communityId = slug,
        name = slug,
        slug = slug,
    )
    val isOwner = community?.role == CommunityRole.OWNER
    val isMember = community?.role == CommunityRole.MEMBER
    val memberCount = localMembersCount ?: community?.memberCount ?: 0

    fun subscribe() {
        val current = community ?: return
        if (membershipBusy) return
        membershipBusy = true
        membershipError = null
        if (fixtureMode) {
            val joined = current.copy(
                memberCount = current.memberCount + 1,
                role = CommunityRole.MEMBER,
            )
            val merged = mergeJoinedCommunity(current, joined)
            community = merged
            localMembersCount = merged.memberCount
            membershipBusy = false
            return
        }
        scope.launch {
            when (val result = api.join(current.communityId)) {
                is CommunityMembershipResult.Joined -> {
                    val merged = mergeJoinedCommunity(current, result.community)
                    community = merged
                    localMembersCount = merged.memberCount
                }

                is CommunityMembershipResult.Failed -> {
                    membershipError = strings.get(result.errorKey)
                    membershipAlert = true
                }

                CommunityMembershipResult.Left -> Unit
            }
            membershipBusy = false
        }
    }

    fun unsubscribe() {
        val current = community ?: return
        if (membershipBusy) return
        membershipBusy = true
        membershipError = null
        if (fixtureMode) {
            val left = mergeLeftCommunity(current)
            community = left
            localMembersCount = left.memberCount
            membershipBusy = false
            return
        }
        scope.launch {
            when (val result = api.leave(current.communityId)) {
                CommunityMembershipResult.Left -> {
                    val left = mergeLeftCommunity(current)
                    community = left
                    localMembersCount = left.memberCount
                }

                is CommunityMembershipResult.Failed -> {
                    membershipError = strings.get(result.errorKey)
                    membershipAlert = true
                }

                is CommunityMembershipResult.Joined -> Unit
            }
            membershipBusy = false
        }
    }

    fun updatePostText(postUuid: String, content: String) {
        posts = posts.map { post ->
            if (post.postUuid == postUuid) post.copy(text = content) else post
        }
    }

    fun removePost(postUuid: String) {
        posts = posts.filterNot { it.postUuid == postUuid }
    }

    fun incrementCommentCount(postUuid: String) {
        posts = bumpCommentCount(posts, postUuid)
    }

    fun toggleLike(post: FeedPost) {
        val transition = engagement.beginLike(post) ?: return
        if (fixtureMode) {
            engagement = transition.optimisticState.completeLikeFixture(transition)
            return
        }
        engagement = transition.optimisticState
        scope.launch {
            val result = if (transition.nextLiked) {
                feedApi.like(post.postUuid)
            } else {
                feedApi.unlike(post.postUuid)
            }
            engagement = engagement.completeLike(transition, result)
        }
    }

    fun toggleRepost(post: FeedPost) {
        val transition = engagement.beginRepost(post) ?: return
        if (fixtureMode) {
            engagement = transition.optimisticState.completeRepostFixture(transition)
            return
        }
        engagement = transition.optimisticState
        scope.launch {
            val result = if (transition.nextReposted) {
                feedApi.repost(post.postUuid)
            } else {
                feedApi.unrepost(post.postUuid)
            }
            engagement = engagement.completeRepost(transition, result)
        }
    }

    fun confirmDelete(post: FeedPost) {
        deleteTarget = null
        if (fixtureMode) {
            removePost(post.postUuid)
            return
        }
        scope.launch {
            if (feedApi.deletePost(post.postUuid)) {
                removePost(post.postUuid)
            } else {
                deleteError = true
            }
        }
    }

    fun refresh() {
        if (fixtureMode || refreshing) return
        refreshing = true
        reloadToken += 1
    }

    BackHandler(enabled = membershipAlert) { membershipAlert = false }
    BackHandler(enabled = deleteTarget != null) { deleteTarget = null }
    BackHandler(enabled = deleteError) { deleteError = false }
    BackHandler(enabled = openMenu != null) { openMenu = null }
    BackHandler(enabled = lightbox != null) { lightbox = null }

    val messageKey = communityPostsMessageKey(
        communityLoading = loading,
        communityFailed = communityFailed,
        postsLoading = postsLoading,
        postsForbidden = postsForbidden,
        postsFailed = postsFailed,
        isOwner = isOwner,
    )
    val listState = remember(fixture, slug) { LazyListState() }
    val listContent: @Composable () -> Unit = {
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = sPx(15).dp * 2),
        ) {
            item(key = "community_header") {
                CommunityCardHeader(
                    community = displayed,
                    memberCount = memberCount,
                    loading = loading,
                    membershipBusy = membershipBusy,
                    membershipError = membershipError,
                    isOwner = isOwner,
                    isMember = isMember,
                    strings = strings,
                    onComposePress = if (isOwner && community != null) {
                        {
                            runtime.navigator.navigate(
                                FloraRoute(
                                    FloraSurface.FEED_COMPOSE,
                                    mapOf("communityUuid" to displayed.communityId),
                                ),
                            )
                        }
                    } else {
                        null
                    },
                    onSettingsPress = if (isOwner && community != null) {
                        {
                            runtime.navigator.navigate(
                                FloraRoute(
                                    FloraSurface.COMMUNITY_SETTINGS,
                                    mapOf(FloraDeepLinks.PARAM_SLUG to displayed.slug),
                                ),
                            )
                        }
                    } else {
                        null
                    },
                    onSubscribePress = if (community != null && !isOwner && !isMember) {
                        { subscribe() }
                    } else {
                        null
                    },
                    onUnsubscribePress = if (isMember) {
                        { unsubscribe() }
                    } else {
                        null
                    },
                    onShowMembers = { membersOpen = true },
                )
            }
            if (posts.isEmpty()) {
                if (messageKey == null) {
                    item(key = "community_loading") {
                        CommunityPostsLoading()
                    }
                } else {
                    item(key = "community_message") {
                        CommunityPostsMessage(strings.get(messageKey))
                    }
                }
            } else {
                items(posts, key = { it.postUuid }) { post ->
                    val openMenuPost = openMenu?.postUuid == post.postUuid
                    FeedPostCard(
                        post = post,
                        engagement = engagement.snapshotFor(post),
                        nowMs = nowMs,
                        strings = strings,
                        likePending = engagement.isLikePending(post.postUuid),
                        repostPending = engagement.isRepostPending(post.postUuid),
                        moreMenuOpen = openMenuPost,
                        commentsOpen = commentsOpenPostUuid == post.postUuid,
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
                            openMenu = CommunityMenuTarget(post.postUuid, bounds)
                        },
                        comments = { open ->
                            FeedCommentsPanel(
                                postUuid = post.postUuid,
                                open = open,
                                isFixture = fixtureMode,
                                viewerUsername = viewerUsername,
                                api = feedApi,
                                nowMs = nowMs,
                                strings = strings,
                                onCommentAdded = { uuid -> incrementCommentCount(uuid) },
                            )
                        },
                    )
                }
            }
        }
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.COMMUNITY,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(top = statusTop),
            ) {
                if (fixtureMode) {
                    listContent()
                } else {
                    CommunityPullToRefresh(
                        refreshing = refreshing,
                        onRefresh = { refresh() },
                    ) {
                        listContent()
                    }
                }
            }

            FloraTabBar(
                selected = null,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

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
                posts.firstOrNull { it.postUuid == target.postUuid }
            }
            if (menuTarget != null && menuPost != null) {
                val ownPost = isOwnFeedPost(
                    menuPost,
                    viewerUserUuid = viewerUuid,
                    viewerUsername = viewerUsername,
                )
                FeedPostMenuOverlay(
                    actions = postMoreMenuItems(
                        isOwnPost = ownPost,
                        canDeletePost = isOwner || ownPost,
                    ),
                    anchor = menuTarget.anchor,
                    strings = strings,
                    onAction = { action ->
                        when (action) {
                            FeedPostMenuAction.EDIT -> {
                                if (ownPost) editPost = menuPost
                                openMenu = null
                            }

                            FeedPostMenuAction.DELETE -> {
                                deleteTarget = menuPost
                                openMenu = null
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

            if (membershipAlert) {
                FeedAlertDialog(
                    title = strings.get("mobile.communities.alert_title"),
                    message = membershipError ?: strings.get("mobile.communities.membership_error"),
                    confirmLabel = strings.get("mobile.common.close"),
                    onDismiss = { membershipAlert = false },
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
                        if (fixtureMode) {
                            val clamped = clampFeedPostContent(text)
                            updatePostText(editingPost.postUuid, clamped)
                            clamped
                        } else {
                            val updated = feedApi.updatePost(editingPost.postUuid, text)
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

            if (membersOpen) {
                CommunityMembersModal(
                    strings = strings,
                    onDismiss = { membersOpen = false },
                )
            }
        }
    }
}

@Composable
private fun CommunityPostsLoading() {
    val palette = LocalFloraPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = sPx(45).dp),
        contentAlignment = Alignment.Center,
    ) {
        CircularProgressIndicator(
            color = palette.greenLight,
            strokeWidth = 2.dp,
            modifier = Modifier.size(sPx(20).dp),
        )
    }
}

@Composable
private fun CommunityPostsMessage(text: String) {
    val palette = LocalFloraPalette.current
    Text(
        text = text,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp, vertical = sPx(30).dp),
        style = rnTextStyle(
            fontSize = 14,
            weight = FontWeight.Light,
            color = palette.gray,
            letterSpacing = 0.42,
        ),
    )
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun CommunityPullToRefresh(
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
