package social.flora.mobile.feature.profile

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.common.loadConcurrently
import social.flora.mobile.feature.feed.FeedAlertDialog
import social.flora.mobile.feature.feed.FeedApi
import social.flora.mobile.feature.feed.FeedCommentsPanel
import social.flora.mobile.feature.feed.FeedDeleteConfirmDialog
import social.flora.mobile.feature.feed.FeedDeleteErrorDialog
import social.flora.mobile.feature.feed.FeedEditPostSheetHost
import social.flora.mobile.feature.feed.FeedEngagementState
import social.flora.mobile.feature.feed.FeedFixture
import social.flora.mobile.feature.feed.FeedLightboxOverlay
import social.flora.mobile.feature.feed.FeedLightboxTarget
import social.flora.mobile.feature.feed.FeedPost
import social.flora.mobile.feature.feed.FeedPostCard
import social.flora.mobile.feature.feed.FeedPostMenuAction
import social.flora.mobile.feature.feed.FeedPostMenuOverlay
import social.flora.mobile.feature.feed.beginLike
import social.flora.mobile.feature.feed.beginRepost
import social.flora.mobile.feature.feed.bumpCommentCount
import social.flora.mobile.feature.feed.completeLike
import social.flora.mobile.feature.feed.completeLikeFixture
import social.flora.mobile.feature.feed.completeRepost
import social.flora.mobile.feature.feed.completeRepostFixture
import social.flora.mobile.feature.feed.isOwnFeedPost
import social.flora.mobile.feature.feed.openFeedLightbox
import social.flora.mobile.feature.feed.postMoreMenuItems
import social.flora.mobile.feature.messages.ThreadPeer
import social.flora.mobile.feature.messages.messagesThreadRoute
import social.flora.mobile.feature.people.invalidatePeopleCache
import social.flora.mobile.feature.people.patchCachedMeFollowingCount
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.preload.fetchOrLoad
import social.flora.mobile.preload.loadFloraAuthMe
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.platform.system.share.PlatformShare
import social.flora.platform.system.share.ShareLogic
import social.flora.ui.FloraListLoading
import social.flora.ui.FloraListMessage
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraPullToRefresh
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar

/** Open profile post ⋮ menu: target post and trigger bounds in root px. */
private data class ProfileMenuTarget(val postUuid: String, val anchor: Rect)

private suspend fun loadPublicProfile(
    api: ProfileApi,
    cache: FloraDataCache?,
    username: String,
    force: Boolean,
): PublicProfile? {
    if (username.isBlank()) return null
    return cache.fetchOrLoad(
        FloraPreloadKeys.profile(username),
        force = force,
        fallbackToStale = true,
    ) { api.getProfile(username) }
}

private suspend fun loadProfilePosts(
    api: ProfileApi,
    cache: FloraDataCache?,
    username: String,
    force: Boolean,
): List<ProfilePost>? {
    if (username.isBlank()) return null
    return cache.fetchOrLoad(
        FloraPreloadKeys.profilePosts(username),
        force = force,
        fallbackToStale = true,
    ) { api.getProfilePosts(username) }
}

internal fun profileFeedPosts(
    posts: List<ProfilePost>,
    header: PublicProfile?,
): List<FeedPost> =
    if (header == null) {
        emptyList()
    } else {
        posts.map { profilePostToFeedPost(it, profilePostAuthor(header)) }
    }

internal fun profilePostsWithContent(
    posts: List<ProfilePost>,
    postUuid: String,
    content: String,
): List<ProfilePost> = posts.map { post ->
    if (post.postUuid == postUuid) post.copy(content = content) else post
}

internal fun profilePostsWithout(
    posts: List<ProfilePost>,
    postUuid: String,
): List<ProfilePost> = posts.filterNot { it.postUuid == postUuid }

internal fun patchCachedProfilePosts(
    cache: FloraDataCache?,
    username: String?,
    transform: (List<ProfilePost>) -> List<ProfilePost>,
) {
    if (cache == null || username.isNullOrBlank()) return
    val key = FloraPreloadKeys.profilePosts(username)
    val current = cache.peek<List<ProfilePost>>(key) ?: return
    cache.put(key, transform(current))
}

internal fun updateCachedMeAvatar(cache: FloraDataCache?, avatarUuid: String?) {
    if (cache == null) return
    cache.invalidatePrefix("${FloraPreloadKeys.SEARCH_PREFIX}people:")
    val me = cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME) ?: return
    cache.put(FloraPreloadKeys.AUTH_ME, me.copy(avatarUuid = avatarUuid))
}

/**
 * RN profile screens replica: `(tabs)/profile/index.tsx` (own profile on
 * [FloraSurface.PROFILE]) and `(tabs)/profile/[username].tsx` (other profile
 * on [FloraSurface.PROFILE_USERNAME]). Header geometry matches
 * `ProfileCardHeader`; posts reuse [FeedPostCard] and the feed interactions.
 * Debug fixtures mirror `profile/default`, `profile/bio_modal` and
 * `profile_username/default`; the real path loads `/api/auth/me`, the public
 * profile and its posts through [ProfileApi].
 */
@Composable
fun ProfileScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = ProfileFixture.isFixtureMode(fixture)
    val isOwnSurface = route.surface == FloraSurface.PROFILE
    val usernameParam = route.param(FloraDeepLinks.PARAM_USERNAME)?.trim().orEmpty()
    val api = remember(runtime) { ProfileApi(runtime.apiClient) }
    val feedApi = remember(runtime) { FeedApi(runtime.apiClient) }
    val context = LocalContext.current
    val share = remember(context) { PlatformShare(context) }
    val scope = rememberCoroutineScope()
    val density = LocalDensity.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val listPaddingBottom = sPx(59).dp + maxOf(navBottom, sPx(8).dp) + sPx(15).dp
    val nowMs = remember { System.currentTimeMillis() }

    val cache = if (fixtureMode) null else LocalFloraDataCache.current
    val seededMe = cache?.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
    val seededUsername = if (isOwnSurface) {
        seededMe?.username?.takeIf { it.isNotEmpty() }
    } else {
        usernameParam.takeIf { it.isNotEmpty() }
    }
    val seededPublicProfile = seededUsername?.let {
        cache?.peek<PublicProfile>(FloraPreloadKeys.profile(it))
    }
    val seededPosts = seededUsername?.let {
        cache?.peek<List<ProfilePost>>(FloraPreloadKeys.profilePosts(it))
    }
    val seededHeader = if (isOwnSurface) {
        profileOwnHeader(seededMe, seededPublicProfile)
    } else {
        seededPublicProfile
    }
    val seededData = seededPosts != null && seededHeader != null

    var profile by remember(route, fixture) {
        mutableStateOf(
            if (fixtureMode) {
                if (isOwnSurface) ProfileFixture.ownProfile() else ProfileFixture.otherProfile()
            } else {
                seededHeader
            },
        )
    }
    var posts by remember(route, fixture) {
        mutableStateOf(
            if (fixtureMode) {
                if (isOwnSurface) ProfileFixture.ownPosts() else ProfileFixture.otherPosts(nowMs)
            } else if (seededData) {
                profileFeedPosts(seededPosts ?: emptyList(), seededHeader)
            } else {
                emptyList()
            },
        )
    }
    var loading by remember(route, fixture) { mutableStateOf(!fixtureMode && !seededData) }
    var refreshing by remember(route, fixture) { mutableStateOf(false) }
    var profileFailed by remember(route, fixture) { mutableStateOf(false) }
    var postsFailed by remember(route, fixture) { mutableStateOf(false) }
    var reloadToken by remember { mutableIntStateOf(0) }
    var lastAppliedReload by remember { mutableIntStateOf(0) }
    var postsCacheUsername by remember(route, fixture) {
        mutableStateOf(if (fixtureMode) null else seededUsername)
    }
    var viewerUsername by remember(route, fixture) {
        mutableStateOf(
            if (fixtureMode) {
                if (isOwnSurface) ProfileFixture.OwnUsername else null
            } else {
                seededMe?.username?.takeIf { it.isNotEmpty() }
            },
        )
    }
    var viewerUuid by remember(route, fixture) {
        mutableStateOf(
            if (fixtureMode) {
                if (isOwnSurface) ProfileFixture.OwnUserUuid else null
            } else {
                seededMe?.userUuid?.takeIf { it.isNotEmpty() }
            },
        )
    }

    var detailsOpen by remember(fixture) { mutableStateOf(ProfileFixture.initialDetailsOpen(fixture)) }
    var avatarOpen by remember { mutableStateOf(false) }
    var followBusy by remember { mutableStateOf(false) }
    var followNotice by remember { mutableStateOf(false) }
    var engagement by remember { mutableStateOf(FeedEngagementState()) }
    var openMenu by remember { mutableStateOf<ProfileMenuTarget?>(null) }
    var deleteTarget by remember { mutableStateOf<FeedPost?>(null) }
    var deleteError by remember { mutableStateOf(false) }
    var editPost by remember { mutableStateOf<FeedPost?>(null) }
    var commentsOpenPostUuid by remember { mutableStateOf<String?>(null) }
    var lightbox by remember { mutableStateOf<FeedLightboxTarget?>(null) }

    LaunchedEffect(route, fixture, reloadToken) {
        if (fixtureMode) {
            val own = isOwnSurface
            profile = if (own) ProfileFixture.ownProfile() else ProfileFixture.otherProfile()
            posts = if (own) ProfileFixture.ownPosts() else ProfileFixture.otherPosts(nowMs)
            viewerUsername = if (own) ProfileFixture.OwnUsername else null
            viewerUuid = if (own) ProfileFixture.OwnUserUuid else null
            loading = false
            refreshing = false
            profileFailed = false
            postsFailed = false
            return@LaunchedEffect
        }
        val force = reloadToken != lastAppliedReload
        lastAppliedReload = reloadToken
        if (isOwnSurface) {
            val meData = loadFloraAuthMe(cache, api, force)
            if (meData == null) {
                profile = null
                posts = emptyList()
                postsCacheUsername = null
                profileFailed = true
                postsFailed = true
                loading = false
                refreshing = false
                return@LaunchedEffect
            }
            val username = meData.username
            postsCacheUsername = username.takeIf { it.isNotEmpty() }
            val (publicProfile, list) = loadConcurrently(
                {
                    if (username.isNotEmpty()) {
                        loadPublicProfile(api, cache, username, force)
                    } else {
                        null
                    }
                },
                {
                    if (username.isNotEmpty()) {
                        loadProfilePosts(api, cache, username, force)
                    } else {
                        null
                    }
                },
            )
            val header = profileOwnHeader(meData, publicProfile)
            profile = header
            posts = if (list != null && header != null) {
                profileFeedPosts(list, header)
            } else {
                emptyList()
            }
            viewerUsername = meData.username.takeIf { it.isNotEmpty() }
            viewerUuid = meData.userUuid.takeIf { it.isNotEmpty() }
            profileFailed = header == null
            postsFailed = list == null
        } else {
            val (publicProfile, meData) = loadConcurrently(
                { loadPublicProfile(api, cache, usernameParam, force) },
                { loadFloraAuthMe(cache, api, force) },
            )
            val list = if (publicProfile != null) {
                loadProfilePosts(api, cache, usernameParam, force)
            } else {
                null
            }
            postsCacheUsername = usernameParam.takeIf { it.isNotEmpty() }
            profile = publicProfile
            posts = if (publicProfile != null && list != null) {
                profileFeedPosts(list, publicProfile)
            } else {
                emptyList()
            }
            viewerUsername = meData?.username?.takeIf { it.isNotEmpty() }
            viewerUuid = meData?.userUuid?.takeIf { it.isNotEmpty() }
            profileFailed = publicProfile == null
            postsFailed = list == null
        }
        loading = false
        refreshing = false
    }

    val viewingOwn = isOwnSurface || (
        !fixtureMode && profile != null && viewerUuid != null &&
            profileIsOwn(profile?.userUuid, viewerUuid)
        )
    val actionVariant = when {
        viewingOwn -> ProfileActionVariant.OWN
        fixtureMode -> ProfileActionVariant.OTHER
        !viewerUuid.isNullOrEmpty() &&
            !profile?.userUuid.isNullOrEmpty() -> ProfileActionVariant.OTHER

        else -> ProfileActionVariant.NONE
    }
    val displayedProfile = profile ?: if (isOwnSurface) {
        PublicProfile(
            userUuid = "",
            username = "",
            displayName = strings.get("mobile.profile.title"),
        )
    } else {
        PublicProfile(
            userUuid = "",
            username = usernameParam,
            displayName = usernameParam,
        )
    }

    fun toggleFollow() {
        val current = profile ?: return
        if (followBusy) return
        val next = followToggleNext(current.isFollowingByMe)
        followBusy = true
        if (fixtureMode) {
            profile = current.copy(
                isFollowingByMe = next,
                followersCount = maxOf(0, current.followersCount + if (next) 1 else -1),
            )
            followBusy = false
            return
        }
        scope.launch {
            val ok = if (next) api.follow(current.username) else api.unfollow(current.username)
            if (ok) {
                val refreshed = api.getProfile(current.username)
                val nextProfile = refreshed ?: current.copy(
                    isFollowingByMe = next,
                    followersCount = maxOf(0, current.followersCount + if (next) 1 else -1),
                )
                profile = nextProfile
                if (current.username.isNotBlank()) {
                    invalidatePeopleCache(cache, current.username)
                    patchCachedMeFollowingCount(cache, if (next) 1 else -1)
                    cache?.put(FloraPreloadKeys.profile(current.username), nextProfile)
                }
            } else {
                followNotice = true
            }
            followBusy = false
        }
    }

    fun updatePostText(postUuid: String, content: String) {
        posts = posts.map { post ->
            if (post.postUuid == postUuid) post.copy(text = content) else post
        }
        patchCachedProfilePosts(cache, postsCacheUsername) { list ->
            profilePostsWithContent(list, postUuid, content)
        }
    }

    fun removePost(postUuid: String) {
        posts = posts.filterNot { it.postUuid == postUuid }
        patchCachedProfilePosts(cache, postsCacheUsername) { list ->
            profilePostsWithout(list, postUuid)
        }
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

    fun refreshProfile() {
        if (fixtureMode || refreshing) return
        refreshing = true
        reloadToken++
    }

    fun openEditProfile() {
        detailsOpen = false
        runtime.navigator.navigate(FloraRoute(FloraSurface.SETTINGS_ACCOUNT))
    }

    /** RN `openDmWithUser`: open the DM with this profile, not the inbox. */
    fun openDirectMessage() {
        val target = profile ?: return
        if (!fixtureMode && (!target.canMessageByMe || target.accountBlocked)) return
        val viewer = viewerUuid ?: if (fixtureMode) ProfileFixture.OwnUserUuid else null
        val threadRoute = messagesThreadRoute(
            viewerUserUuid = viewer,
            peer = ThreadPeer(
                conversationUuid = "",
                userUuid = target.userUuid,
                username = target.username,
                displayName = target.displayName,
                avatarUuid = target.avatarUuid,
                accountBlocked = target.accountBlocked,
            ),
        ) ?: return
        runtime.navigator.navigate(threadRoute)
    }

    BackHandler(enabled = followNotice) { followNotice = false }
    BackHandler(enabled = deleteTarget != null) { deleteTarget = null }
    BackHandler(enabled = deleteError) { deleteError = false }
    BackHandler(enabled = openMenu != null) { openMenu = null }
    BackHandler(enabled = lightbox != null) { lightbox = null }

    val listState = remember(route, fixture) { LazyListState() }
    val scrollOwner = remember(route, fixture) { Any() }
    FloraListScrollActivity(listState, scrollOwner)
    val listContent: @Composable () -> Unit = {
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = listPaddingBottom),
        ) {
            item(key = "profile_header") {
                ProfileHeader(
                    profile = displayedProfile,
                    strings = strings,
                    actionVariant = actionVariant,
                    isFollowing = profile?.isFollowingByMe ?: false,
                    followBusy = followBusy,
                    onEditProfile = { openEditProfile() },
                    onWrite = { openDirectMessage() },
                    onToggleFollow = { toggleFollow() },
                    onDetailsClick = { detailsOpen = true },
                    onAvatarClick = if (viewingOwn) {
                        { avatarOpen = true }
                    } else {
                        null
                    },
                    imageStore = if (fixtureMode) null else runtime.imageStore,
                )
            }
            if (loading) {
                item(key = "profile_loading") {
                    FloraListLoading()
                }
            } else if (posts.isEmpty()) {
                val messageKey = profilePostsMessageKey(
                    loading = false,
                    profileFailed = profileFailed,
                    postsFailed = postsFailed,
                )
                if (messageKey != null) {
                    item(key = "profile_message") {
                        FloraListMessage(strings.get(messageKey))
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
                        singleImageRatio = if (fixtureMode) {
                            FeedFixture.imageRatioFor(post.postUuid)
                        } else {
                            null
                        },
                        imageStore = if (fixtureMode) null else runtime.imageStore,
                        textCollapsedLines = if (
                            fixtureMode && post.postUuid == ProfileFixture.OtherPostUuid
                        ) {
                            ProfileFixture.OtherPostCollapsedLines
                        } else {
                            null
                        },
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
                            openMenu = ProfileMenuTarget(post.postUuid, bounds)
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
                                imageStore = if (fixtureMode) null else runtime.imageStore,
                                onCommentAdded = { uuid -> incrementCommentCount(uuid) },
                            )
                        },
                    )
                }
            }
        }
    }

    FloraSurfaceScaffold(
        surface = if (isOwnSurface) FloraSurface.PROFILE else FloraSurface.PROFILE_USERNAME,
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
                    FloraPullToRefresh(
                        refreshing = refreshing,
                        onRefresh = { refreshProfile() },
                    ) {
                        listContent()
                    }
                }
            }

            FloraTabBar(
                selected = FloraTab.PROFILE,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            val lightboxTarget = lightbox
            if (lightboxTarget != null) {
                val lightboxPost = posts.firstOrNull { it.postUuid == lightboxTarget.postUuid }
                FeedLightboxOverlay(
                    strings = strings,
                    statusTop = statusTop,
                    navBottom = navBottom,
                    onClose = { lightbox = null },
                    imageStore = if (fixtureMode) null else runtime.imageStore,
                    imageUuid = lightboxPost?.imageUuids?.getOrNull(lightboxTarget.imageIndex),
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
                val canDelete = ownPost && viewingOwn
                FeedPostMenuOverlay(
                    actions = postMoreMenuItems(isOwnPost = ownPost, canDeletePost = canDelete),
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
                                if (!fixtureMode) {
                                    ShareLogic.postPayload(
                                        postUuid = menuPost.postUuid,
                                        content = menuPost.text,
                                        authorHandle = menuPost.authorUsername,
                                    )?.let { payload ->
                                        share.share(payload, strings.get("mobile.feed.post_more.share"))
                                    }
                                }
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
                FeedDeleteConfirmDialog(
                    post = pendingDelete,
                    strings = strings,
                    onConfirm = { confirmDelete(it) },
                    onDismiss = { deleteTarget = null },
                )
            }

            if (deleteError) {
                FeedDeleteErrorDialog(
                    strings = strings,
                    onDismiss = { deleteError = false },
                )
            }

            if (followNotice) {
                FeedAlertDialog(
                    title = strings.get("mobile.profile.follow_title"),
                    message = strings.get("mobile.people.follow_error"),
                    confirmLabel = strings.get("mobile.common.close"),
                    onDismiss = { followNotice = false },
                )
            }

            FeedEditPostSheetHost(
                post = editPost,
                api = feedApi,
                fixtureMode = fixtureMode,
                statusTop = statusTop,
                navBottom = navBottom,
                strings = strings,
                onUpdated = { postUuid, content -> updatePostText(postUuid, content) },
                onDismiss = { editPost = null },
                imageStore = if (fixtureMode) null else runtime.imageStore,
            )

            if (detailsOpen) {
                ProfileDetailsModal(
                    profile = displayedProfile,
                    strings = strings,
                    showEdit = viewingOwn,
                    onEditProfile = { openEditProfile() },
                    onDismiss = { detailsOpen = false },
                )
            }

            if (avatarOpen) {
                val current = profile
                if (current != null) {
                    ProfileAvatarEditorModal(
                        displayName = current.displayName,
                        username = current.username,
                        avatarUuid = current.avatarUuid,
                        strings = strings,
                        isFixture = fixtureMode,
                        onDeleteAvatar = {
                            if (fixtureMode) true else api.deleteAvatar()
                        },
                        onAvatarChanged = {
                            if (fixtureMode) {
                                profile = profile?.copy(avatarUuid = null)
                            } else {
                                scope.launch {
                                    api.getProfile(current.username)?.let { updated ->
                                        profile = updated
                                        if (current.username.isNotBlank()) {
                                            cache?.put(FloraPreloadKeys.profile(current.username), updated)
                                        }
                                        updateCachedMeAvatar(cache, updated.avatarUuid)
                                    }
                                }
                            }
                        },
                        onDismiss = { avatarOpen = false },
                        imageStore = if (fixtureMode) null else runtime.imageStore,
                    )
                }
            }
        }
    }
}



/** Registers the own and other profile surfaces on [registry]. */
fun registerProfileScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.PROFILE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                ProfileScreen(runtime, route)
            }
        },
    )
    registry.register(
        FloraSurface.PROFILE_USERNAME,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                ProfileScreen(runtime, route)
            }
        },
    )
}
