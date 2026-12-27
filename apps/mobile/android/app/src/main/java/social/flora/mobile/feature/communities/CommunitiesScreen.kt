package social.flora.mobile.feature.communities

import android.widget.Toast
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.feature.profile.ProfileMe
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraListScrollActivity
import social.flora.ui.FloraSearchSwap
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTabPager
import social.flora.ui.rememberFloraTabPagerState

private data class HubListState(
    val items: List<CommunityItem> = emptyList(),
    val loading: Boolean = false,
    val error: Boolean = false,
)

/**
 * RN `(tabs)/communities/index.tsx` replica: header with menu/title/search/
 * create, chip tabs «Рекомендации»/«Подписки» with the pager indicator, the
 * two community panes, the search overlay with its own tag strip, and the
 * create-community full-screen sheet. Fixtures mirror `communities/default`,
 * `communities/subscribed`, `communities/search_results` and the create
 * sheet; the real path loads recommended/owned/subscriptions/search through
 * [CommunitiesApi].
 */
@Composable
fun CommunitiesScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = CommunitiesFixture.isHubFixture(fixture)
    val api = remember(runtime) { CommunitiesApi(runtime.apiClient) }
    val profileApi = remember(runtime) { ProfileApi(runtime.apiClient) }
    val dataCache = if (fixtureMode) null else LocalFloraDataCache.current
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val focusManager = LocalFocusManager.current
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val listPaddingBottom = sPx(59).dp + maxOf(navBottom, sPx(8).dp) + sPx(15).dp

    val initialTab = remember(fixture) { CommunitiesFixture.initialTab(fixture) }
    var activeTab by remember(fixture) { mutableStateOf(initialTab) }
    val pager = rememberFloraTabPagerState(
        pageCount = CommunityTab.entries.size,
        initialIndex = CommunityTab.entries.indexOf(initialTab).coerceAtLeast(0),
        onCommitIndex = { index ->
            CommunityTab.entries.getOrNull(index)?.let { tab -> activeTab = tab }
        },
    )
    var search by remember(fixture) {
        mutableStateOf(if (fixtureMode) CommunitiesFixture.initialSearch(fixture) else "")
    }
    var searchActive by remember(fixture) {
        mutableStateOf(fixtureMode && fixture == FloraShellFixture.CommunitiesSearchResults)
    }
    var focusToken by remember { mutableIntStateOf(0) }
    var searchTagIndex by remember { mutableIntStateOf(0) }
    var createOpen by remember(fixture) {
        mutableStateOf(fixtureMode && CommunitiesFixture.initialCreateOpen(fixture))
    }
    var localJoined by remember { mutableStateOf<Map<String, Boolean>>(emptyMap()) }
    var busyCommunityId by remember { mutableStateOf<String?>(null) }
    val seededMe = if (fixtureMode) null else dataCache?.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
    val seeds = if (fixtureMode) {
        null
    } else {
        readCommunitiesCacheSeeds(dataCache, seededMe?.username)
    }
    var ownedItems by remember { mutableStateOf(seeds?.owned.orEmpty()) }
    var recommendedState by remember { mutableStateOf(HubListState(items = seeds?.recommended.orEmpty())) }
    var subscriptionsState by remember {
        mutableStateOf(HubListState(items = seeds?.subscriptions.orEmpty()))
    }
    var searchState by remember { mutableStateOf(HubListState()) }
    var reloadToken by remember { mutableIntStateOf(0) }
    var lastAppliedReload by remember { mutableIntStateOf(0) }

    val queryText = search.trim()
    val hasSearch = queryText.isNotEmpty()

    LaunchedEffect(fixture, reloadToken, fixtureMode) {
        if (fixtureMode) {
            recommendedState = HubListState(items = CommunitiesFixture.recommended(fixture))
            subscriptionsState = HubListState(items = CommunitiesFixture.subscriptions(fixture))
            ownedItems = emptyList()
            searchState = HubListState()
            return@LaunchedEffect
        }
        val force = reloadToken != lastAppliedReload
        lastAppliedReload = reloadToken
        recommendedState = recommendedState.copy(
            loading = recommendedState.items.isEmpty(),
            error = false,
        )
        val recommended = loadCommunitiesList(
            dataCache,
            FloraPreloadKeys.COMMUNITIES_RECOMMENDED,
            force,
        ) { api.recommended(30) }
        recommendedState = if (recommended == null) {
            HubListState(items = recommendedState.items, error = true)
        } else {
            HubListState(items = recommended)
        }
        ownedItems = loadCommunitiesList(
            dataCache,
            FloraPreloadKeys.COMMUNITIES_OWNED,
            force,
        ) { api.owned() }.orEmpty()
        val username = loadCommunitiesMe(profileApi, dataCache, force)?.username.orEmpty()
        if (username.isEmpty()) {
            subscriptionsState = HubListState()
            return@LaunchedEffect
        }
        subscriptionsState = subscriptionsState.copy(
            loading = subscriptionsState.items.isEmpty(),
            error = false,
        )
        val subscriptions = loadCommunitiesList(
            dataCache,
            FloraPreloadKeys.communitiesSubscriptions(username),
            force,
        ) { api.subscriptions(username) }
        subscriptionsState = if (subscriptions == null) {
            HubListState(items = subscriptionsState.items, error = true)
        } else {
            HubListState(items = subscriptions)
        }
    }

    LaunchedEffect(hasSearch, queryText, fixture, fixtureMode, reloadToken) {
        if (!hasSearch) {
            searchState = HubListState()
            return@LaunchedEffect
        }
        if (fixtureMode) {
            searchState = HubListState(items = CommunitiesFixture.search(queryText))
            return@LaunchedEffect
        }
        searchState = HubListState(loading = true)
        val result = api.search(queryText, 0, 40)
        searchState = if (result == null) {
            HubListState(error = true)
        } else {
            HubListState(items = result)
        }
    }

    val ownedIds = remember(ownedItems) { ownedItems.map { it.communityId }.toSet() }
    val memberIdsFromServer = remember(
        ownedItems,
        subscriptionsState.items,
        recommendedState.items,
        searchState.items,
    ) {
        communityMemberIdsFromServer(
            owned = ownedItems,
            subscriptions = subscriptionsState.items,
            recommended = recommendedState.items,
            search = searchState.items,
        )
    }

    fun isMember(community: CommunityItem): Boolean =
        isCommunityMember(community, ownedIds, localJoined, memberIdsFromServer)

    fun rowActions(tab: CommunityTab, searching: Boolean): (CommunityItem) -> CommunityRowActions = { community ->
        communityRowActions(
            community = community,
            tab = tab,
            searching = searching,
            ownedIds = ownedIds,
            isMember = isMember(community),
        )
    }

    fun toggleMembership(community: CommunityItem, join: Boolean) {
        val previous = localJoined
        busyCommunityId = community.communityId
        localJoined = previous + (community.communityId to join)
        if (fixtureMode) {
            busyCommunityId = null
            return
        }
        scope.launch {
            val result = if (join) {
                api.join(community.communityId)
            } else {
                api.leave(community.communityId)
            }
            val ok = result is CommunityMembershipResult.Joined || result is CommunityMembershipResult.Left
            if (ok) {
                invalidateCommunitiesCache(dataCache)
                reloadToken += 1
            } else {
                localJoined = previous
                Toast.makeText(
                    context,
                    strings.get(membershipErrorKey(join)),
                    Toast.LENGTH_SHORT,
                ).show()
            }
            busyCommunityId = null
        }
    }

    fun openCommunity(community: CommunityItem) {
        runtime.navigator.navigate(
            FloraRoute(
                FloraSurface.COMMUNITY,
                mapOf(FloraDeepLinks.PARAM_SLUG to community.slug),
            ),
        )
    }

    fun closeSearch() {
        focusManager.clearFocus()
        search = ""
        searchActive = false
        searchState = HubListState()
    }

    BackHandler(enabled = searchActive || hasSearch) { closeSearch() }

    fun openSearch() {
        searchActive = true
        focusToken += 1
    }

    fun selectTab(tab: CommunityTab) {
        if (tab != activeTab) {
            closeSearch()
            pager.selectIndex(CommunityTab.entries.indexOf(tab))
        }
    }

    fun refreshAfterCreate(community: CommunityItem) {
        if (fixtureMode) {
            CommunitiesFixture.createdCommunity = community
        } else {
            invalidateCommunitiesCache(dataCache)
            reloadToken += 1
        }
        openCommunity(community)
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.COMMUNITIES,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(modifier = Modifier.fillMaxSize()) {
            Column(modifier = Modifier.fillMaxSize()) {
                FloraSearchSwap(
                    searchActive = searchActive,
                    modifier = Modifier.fillMaxWidth(),
                    idle = {
                        CommunitiesHeader(
                            search = search,
                            onSearchChange = { search = it },
                            searchActive = false,
                            onSearchOpen = { openSearch() },
                            onSearchClose = { closeSearch() },
                            focusToken = focusToken,
                            searchTagIndex = searchTagIndex,
                            onSearchTagSelect = { index -> searchTagIndex = index },
                            activeTab = activeTab,
                            onSelectTab = { tab -> selectTab(tab) },
                            onMenu = menu?.let { state -> { state.open() } },
                            onCreate = { createOpen = true },
                            strings = strings,
                            pager = pager,
                        )
                    },
                    search = {
                        CommunitiesHeader(
                            search = search,
                            onSearchChange = { search = it },
                            searchActive = true,
                            onSearchOpen = { openSearch() },
                            onSearchClose = { closeSearch() },
                            focusToken = focusToken,
                            searchTagIndex = searchTagIndex,
                            onSearchTagSelect = { index -> searchTagIndex = index },
                            activeTab = activeTab,
                            onSelectTab = { tab -> selectTab(tab) },
                            onMenu = menu?.let { state -> { state.open() } },
                            onCreate = { createOpen = true },
                            strings = strings,
                            pager = pager,
                        )
                    },
                )
                if (hasSearch) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    ) {
                        Box(
                            modifier = Modifier
                                .fillMaxSize()
                                .background(palette.bg),
                        ) {
                            CommunityPane(
                                tab = activeTab,
                                state = searchState,
                                searching = true,
                                rowActions = rowActions(activeTab, true),
                                busyCommunityId = busyCommunityId,
                                listPaddingBottom = listPaddingBottom,
                                strings = strings,
                                onOpen = { openCommunity(it) },
                                onJoin = { toggleMembership(it, true) },
                                onLeave = { toggleMembership(it, false) },
                            )
                        }
                    }
                } else {
                    FloraTabPager(
                        state = pager,
                        enabled = !searchActive && !hasSearch,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f),
                    ) { index ->
                        val tab = CommunityTab.entries.getOrNull(index) ?: CommunityTab.RECOMMENDED
                        val tabState = when (tab) {
                            CommunityTab.RECOMMENDED -> recommendedState
                            CommunityTab.SUBSCRIPTIONS -> subscriptionsState
                        }
                        CommunityPane(
                            tab = tab,
                            state = tabState,
                            searching = false,
                            rowActions = rowActions(tab, false),
                            busyCommunityId = busyCommunityId,
                            listPaddingBottom = listPaddingBottom,
                            strings = strings,
                            onOpen = { openCommunity(it) },
                            onJoin = { toggleMembership(it, true) },
                            onLeave = { toggleMembership(it, false) },
                        )
                    }
                }
            }

            FloraTabBar(
                selected = null,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            CreateCommunitySheet(
                visible = createOpen,
                strings = strings,
                onClose = { createOpen = false },
                onCreated = { community -> refreshAfterCreate(community) },
                create = { name, slug, isPrivate ->
                    if (fixtureMode) {
                        CommunityCreateResult.Created(
                            CommunityItem(
                                communityId = "00000000-0000-4000-8000-000000000399",
                                name = name,
                                slug = slug ?: normalizeCommunitySlug(name),
                                memberCount = 0,
                                avatarUuid = null,
                                isPrivate = isPrivate,
                                role = CommunityRole.OWNER,
                            ),
                        )
                    } else {
                        api.create(name, slug, isPrivate)
                    }
                },
            )
        }
    }
}

@Composable
private fun CommunityPane(
    tab: CommunityTab,
    state: HubListState,
    searching: Boolean,
    rowActions: (CommunityItem) -> CommunityRowActions,
    busyCommunityId: String?,
    listPaddingBottom: androidx.compose.ui.unit.Dp,
    strings: social.flora.i18n.FloraStrings,
    onOpen: (CommunityItem) -> Unit,
    onJoin: (CommunityItem) -> Unit,
    onLeave: (CommunityItem) -> Unit,
) {
    val listState = rememberLazyListState()
    val scrollOwner = remember { Any() }
    FloraListScrollActivity(listState, scrollOwner)
    if (state.items.isEmpty()) {
        CommunityPaneEmpty(
            tab = tab,
            loading = state.loading,
            error = state.error,
            searching = searching,
            strings = strings,
        )
    } else {
        LazyColumn(
            state = listState,
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(bottom = listPaddingBottom),
        ) {
            items(state.items, key = { it.communityId }) { community ->
                val actions = rowActions(community)
                CommunityRow(
                    community = community,
                    showLeave = actions.showLeave,
                    showJoin = actions.showJoin,
                    actionBusy = busyCommunityId == community.communityId,
                    strings = strings,
                    onOpen = { onOpen(community) },
                    onJoin = { onJoin(community) },
                    onLeave = { onLeave(community) },
                )
            }
        }
    }
}

private val CommunitiesCachePrefix: String =
    FloraPreloadKeys.COMMUNITIES_RECOMMENDED.substringBefore(":") + ":"

/** Cache entries the communities hub can seed from; value types match `FloraPreloadRuntime.kt` loaders. */
internal data class CommunitiesCacheSeeds(
    val recommended: List<CommunityItem>? = null,
    val owned: List<CommunityItem>? = null,
    val subscriptions: List<CommunityItem>? = null,
)

internal fun readCommunitiesCacheSeeds(
    cache: FloraDataCache?,
    username: String?,
): CommunitiesCacheSeeds {
    if (cache == null) return CommunitiesCacheSeeds()
    val handle = username?.takeIf { it.isNotBlank() }
    return CommunitiesCacheSeeds(
        recommended = cache.peek<List<CommunityItem>>(FloraPreloadKeys.COMMUNITIES_RECOMMENDED),
        owned = cache.peek<List<CommunityItem>>(FloraPreloadKeys.COMMUNITIES_OWNED),
        subscriptions = handle?.let {
            cache.peek<List<CommunityItem>>(FloraPreloadKeys.communitiesSubscriptions(it))
        },
    )
}

internal fun invalidateCommunitiesCache(cache: FloraDataCache?) {
    cache?.invalidatePrefix(CommunitiesCachePrefix)
}

private suspend fun loadCommunitiesMe(
    api: ProfileApi,
    cache: FloraDataCache?,
    force: Boolean,
): ProfileMe? {
    if (cache == null) return api.getMe()
    return cache.fetch(
        key = FloraPreloadKeys.AUTH_ME,
        ttlMs = FloraPreloadTtl.DEFAULT_MS,
        force = force,
        loader = { api.getMe() },
    ) ?: cache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
}

private suspend fun loadCommunitiesList(
    cache: FloraDataCache?,
    key: String,
    force: Boolean,
    loader: suspend () -> List<CommunityItem>?,
): List<CommunityItem>? =
    if (cache == null) {
        loader()
    } else {
        cache.fetch(
            key = key,
            ttlMs = FloraPreloadTtl.DEFAULT_MS,
            force = force,
            loader = loader,
        )
    }

/** Registers the three communities surfaces on [registry]. */
fun registerCommunitiesScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.COMMUNITIES,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                CommunitiesScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.COMMUNITY,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                CommunityScreen(runtime, route)
            }
        },
    )
    registry.register(
        FloraSurface.COMMUNITY_SETTINGS,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                CommunitySettingsScreen(runtime, route)
            }
        },
    )
}
