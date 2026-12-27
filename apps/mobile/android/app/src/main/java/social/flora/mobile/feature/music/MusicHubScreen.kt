package social.flora.mobile.feature.music

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.FloraScrollActivity
import social.flora.ui.FloraSearchSwap
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTabPager
import social.flora.ui.Ionicon
import social.flora.ui.RnChipTabs
import social.flora.ui.RnTabScreenHeader
import social.flora.ui.rememberFloraTabPagerState
import social.flora.ui.rnTextStyle

private data class MusicSearchState(
    val loading: Boolean = false,
    val error: Boolean = false,
    val items: List<MusicTrack> = emptyList(),
)

/**
 * RN `(tabs)/music/index.tsx` replica: header with menu/search/add, chip tabs
 * «Рекомендации»/«Моя музыка», the recommendations pane (flow card + genre
 * carousel) and the my-music pane (playlists carousel + library tracks),
 * search overlay, track delete confirmation, tab bar and mini-player.
 */
@Composable
fun MusicHubScreen(runtime: FloraRuntime) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = MusicFixture.isFixtureMode(fixture)
    val api = remember(runtime) { MusicApi(runtime.apiClient) }
    val dataCache = if (fixtureMode) null else LocalFloraDataCache.current
    val cachedLibrary = dataCache?.peek<List<MusicTrack>>(FloraPreloadKeys.MUSIC_LIBRARY)
    val cachedPlaylists = dataCache?.peek<List<MusicPlaylist>>(FloraPreloadKeys.MUSIC_PLAYLISTS)
    val hasSeededMusic = cachedLibrary != null || cachedPlaylists != null
    val scope = rememberCoroutineScope()
    val focusManager = LocalFocusManager.current
    val density = LocalDensity.current
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val listPaddingBottom = sPx(59).dp + maxOf(navBottom, sPx(8).dp) + sPx(15).dp
    val focusRequester = remember { FocusRequester() }
    val titleShiftPx = with(density) { (-1).dp.toPx() }

    val initialTab = remember(fixture) { MusicFixture.initialTab(fixture) }
    var activeTab by remember(fixture) { mutableStateOf(initialTab) }
    val pager = rememberFloraTabPagerState(
        pageCount = MusicBrowseTab.entries.size,
        initialIndex = MusicBrowseTab.entries.indexOf(initialTab).coerceAtLeast(0),
        onCommitIndex = { index ->
            MusicBrowseTab.entries.getOrNull(index)?.let { tab -> activeTab = tab }
        },
    )
    var search by remember(fixture) { mutableStateOf("") }
    var searchActive by remember(fixture) { mutableStateOf(false) }
    var searchTagIndex by remember { mutableIntStateOf(0) }
    var focusToken by remember { mutableIntStateOf(0) }
    var loading by remember(fixture) { mutableStateOf(!fixtureMode && !hasSeededMusic) }
    var tracks by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) MusicFixture.hubTracks(fixture) else cachedLibrary.orEmpty(),
        )
    }
    var playlists by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) MusicFixture.hubPlaylists(fixture) else cachedPlaylists.orEmpty(),
        )
    }
    var reloadToken by remember { mutableIntStateOf(0) }
    var lastAppliedReload by remember { mutableIntStateOf(0) }
    var searchState by remember { mutableStateOf(MusicSearchState()) }
    var pendingDeleteTrack by remember { mutableStateOf<MusicTrack?>(null) }

    val queryText = search.trim()
    val hasSearch = queryText.isNotEmpty()

    suspend fun refreshPlaylists() {
        val refreshed = api.playlists()
        if (refreshed == null) {
            dataCache?.invalidate(FloraPreloadKeys.MUSIC_PLAYLISTS)
            return
        }
        playlists = refreshed
        dataCache?.put(FloraPreloadKeys.MUSIC_PLAYLISTS, refreshed)
    }

    LaunchedEffect(fixture, fixtureMode, reloadToken) {
        if (fixtureMode) {
            tracks = MusicFixture.hubTracks(fixture)
            playlists = MusicFixture.hubPlaylists(fixture)
            loading = false
            return@LaunchedEffect
        }
        val force = reloadToken != lastAppliedReload
        lastAppliedReload = reloadToken
        val cache = dataCache
        coroutineScope {
            val libraryDeferred = async {
                if (cache != null) {
                    cache.fetch(
                        key = FloraPreloadKeys.MUSIC_LIBRARY,
                        ttlMs = FloraPreloadTtl.DEFAULT_MS,
                        force = force,
                    ) { api.library() }
                } else {
                    api.library()
                }
            }
            val playlistsDeferred = async {
                if (cache != null) {
                    cache.fetch(
                        key = FloraPreloadKeys.MUSIC_PLAYLISTS,
                        ttlMs = FloraPreloadTtl.DEFAULT_MS,
                        force = force,
                    ) { api.playlists() }
                } else {
                    api.playlists()
                }
            }
            val library = libraryDeferred.await()
            val playlistRows = playlistsDeferred.await()
            if (library != null) {
                tracks = library
                cache?.put(FloraPreloadKeys.MUSIC_LIBRARY, library)
            }
            if (playlistRows != null) {
                playlists = playlistRows
                cache?.put(FloraPreloadKeys.MUSIC_PLAYLISTS, playlistRows)
            }
        }
        loading = false
    }

    LaunchedEffect(hasSearch, queryText, fixture, fixtureMode, reloadToken) {
        if (!hasSearch) {
            searchState = MusicSearchState()
            return@LaunchedEffect
        }
        if (fixtureMode) {
            searchState = MusicSearchState(items = MusicFixture.searchTracks(queryText))
            return@LaunchedEffect
        }
        searchState = MusicSearchState(loading = true)
        val result = api.searchTracks(queryText, 40)
        searchState = if (result == null) {
            MusicSearchState(error = true)
        } else {
            MusicSearchState(items = result)
        }
    }

    LaunchedEffect(focusToken) {
        if (focusToken > 0 && searchActive) {
            runCatching { focusRequester.requestFocus() }
        }
    }

    fun openSearch() {
        searchActive = true
        focusToken += 1
    }

    fun closeSearch() {
        focusManager.clearFocus()
        search = ""
        searchActive = false
        searchState = MusicSearchState()
    }

    fun selectTab(tab: MusicBrowseTab) {
        if (tab == activeTab) return
        closeSearch()
        pager.selectIndex(MusicBrowseTab.entries.indexOf(tab))
    }

    fun openGenre(genre: MusicGenreOption) {
        runtime.navigator.navigate(
            FloraRoute(
                FloraSurface.MUSIC_GENRE,
                mapOf(FloraDeepLinks.PARAM_GENRE_ID to genre.id),
            ),
        )
    }

    fun openPlaylist(playlist: MusicPlaylist) {
        runtime.navigator.navigate(
            FloraRoute(
                FloraSurface.MUSIC_PLAYLIST,
                mapOf(FloraDeepLinks.PARAM_PLAYLIST_ID to playlist.id),
            ),
        )
    }

    fun confirmDeleteTrack(track: MusicTrack) {
        pendingDeleteTrack = null
        if (fixtureMode) {
            tracks = musicLibraryAfterTrackDelete(tracks, track.id)
            return
        }
        scope.launch {
            if (api.deleteTrack(track.id)) {
                tracks = musicLibraryAfterTrackDelete(tracks, track.id)
                patchMusicCacheAfterTrackDelete(dataCache, track.id)
                refreshPlaylists()
            }
        }
    }

    BackHandler(enabled = searchActive || hasSearch) { closeSearch() }

    FloraSurfaceScaffold(
        surface = FloraSurface.MUSIC,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            Column(modifier = Modifier.fillMaxSize()) {
                val tabLabels = listOf(
                    strings.get("mobile.music.tab.recommendations"),
                    strings.get("mobile.music.tab.my_music"),
                )
                FloraSearchSwap(
                    searchActive = searchActive,
                    modifier = Modifier.fillMaxWidth(),
                    idle = {
                        RnTabScreenHeader(
                            title = strings.get("mobile.music.title"),
                            onMenu = menu?.let { state -> { state.open() } },
                            trailing = {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(4).dp),
                                ) {
                                    MusicHeaderIconButton(
                                        icon = "search-outline",
                                        iconSize = 22,
                                        color = palette.gray,
                                        label = strings.get("mobile.common.search"),
                                        shiftXDp = -1f / 3f,
                                        shiftYDp = 0f,
                                        onClick = { openSearch() },
                                    )
                                    MusicHeaderIconButton(
                                        icon = "add",
                                        iconSize = 24,
                                        color = palette.greenLight,
                                        label = strings.get("mobile.music.add_track"),
                                        shiftXDp = -1f / 3f,
                                        shiftYDp = -1f / 3f,
                                        onClick = {},
                                    )
                                }
                            },
                            tabs = {
                                RnChipTabs(
                                    labels = tabLabels,
                                    selectedIndex = if (activeTab == MusicBrowseTab.RECOMMENDATIONS) 0 else 1,
                                    onSelect = { index ->
                                        selectTab(
                                            if (index == 0) MusicBrowseTab.RECOMMENDATIONS else MusicBrowseTab.MY_MUSIC,
                                        )
                                    },
                                    pager = pager,
                                )
                            },
                        )
                    },
                    search = {
                        MusicSearchHeader(
                            value = search,
                            onValueChange = { search = it },
                            onClose = { closeSearch() },
                            searchTagIndex = searchTagIndex,
                            onSearchTagSelect = { searchTagIndex = it },
                            titleShiftPx = titleShiftPx,
                            focusRequester = focusRequester,
                        )
                    },
                )

                if (loading || hasSearch) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .padding(bottom = listPaddingBottom),
                    ) {
                        if (loading) {
                            Box(
                                modifier = Modifier.fillMaxSize(),
                                contentAlignment = Alignment.Center,
                            ) {
                                Column(
                                    horizontalAlignment = Alignment.CenterHorizontally,
                                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    CircularProgressIndicator(
                                        color = palette.greenLight,
                                        strokeWidth = 2.dp,
                                        modifier = Modifier.size(sPx(20).dp),
                                    )
                                    Text(
                                        text = strings.get("mobile.shell.loading_music"),
                                        style = rnTextStyle(
                                            fontSize = 15,
                                            weight = FontWeight.Light,
                                            color = palette.gray,
                                            letterSpacing = 0.45,
                                        ),
                                    )
                                }
                            }
                        } else {
                            MusicSearchResults(
                                state = searchState,
                                strings = strings,
                                onPlayIndex = { index ->
                                    MusicPlayback.playQueue(
                                        tracks = musicTracksToPlayerTracks(searchState.items),
                                        startIndex = index,
                                        sourceId = "search",
                                    )
                                },
                            )
                        }
                    }
                } else {
                    FloraTabPager(
                        state = pager,
                        enabled = !searchActive,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .padding(bottom = listPaddingBottom),
                    ) { index ->
                        if (index == 0) {
                            MusicRecommendationsPane(
                                strings = strings,
                                fixtureMode = fixtureMode,
                                api = api,
                                onOpenGenre = { openGenre(it) },
                            )
                        } else {
                            MusicMyMusicPane(
                                strings = strings,
                                fixtureMode = fixtureMode,
                                tracks = tracks,
                                playlists = playlists,
                                api = api,
                                onCreatePlaylist = { title ->
                                    if (fixtureMode) {
                                        playlists = playlists + MusicPlaylist(
                                            id = "local-${playlists.size + 1}",
                                            title = title,
                                            trackCount = 0,
                                            kind = "user",
                                            variant = "grid",
                                            canDelete = true,
                                            coverColorId = MusicCatalog.DEFAULT_COVER_ID,
                                        )
                                        true
                                    } else {
                                        val id = api.createPlaylist(title)
                                        if (id != null) {
                                            refreshPlaylists()
                                            true
                                        } else {
                                            false
                                        }
                                    }
                                },
                                onOpenPlaylist = { openPlaylist(it) },
                                onPlayTrack = { index ->
                                    MusicPlayback.playQueue(
                                        tracks = musicTracksToPlayerTracks(tracks),
                                        startIndex = index,
                                        sourceId = "library",
                                    )
                                },
                                onDeleteTrack = { pendingDeleteTrack = it },
                            )
                        }
                    }
                }
            }

            FloraTabBar(
                selected = FloraTab.MUSIC,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            MusicMiniPlayerOverlay()

            val deleteTarget = pendingDeleteTrack
            if (deleteTarget != null) {
                FloraConfirmDialog(
                    title = strings.get("mobile.music.track_delete_title"),
                    message = musicTrackDeleteConfirm(deleteTarget.title, strings),
                    confirmLabel = strings.get("mobile.common.delete"),
                    cancelLabel = strings.get("mobile.common.cancel"),
                    destructive = true,
                    onConfirm = { confirmDeleteTrack(deleteTarget) },
                    onDismiss = { pendingDeleteTrack = null },
                )
            }
        }
    }
}

@Composable
private fun MusicSearchHeader(
    value: String,
    onValueChange: (String) -> Unit,
    onClose: () -> Unit,
    searchTagIndex: Int,
    onSearchTagSelect: (Int) -> Unit,
    titleShiftPx: Float,
    focusRequester: FocusRequester,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val searchLabel = strings.get(
        if (value.trim().isNotEmpty()) "mobile.common.search_saved" else "mobile.common.search",
    )
    Column(
        modifier = Modifier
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
                    .heightIn(min = sPx(45).dp)
                    .padding(horizontal = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = sPx(45).dp)
                        .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
                        .padding(horizontal = sPx(14).dp + 1.dp, vertical = 1.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
                ) {
                    Box(
                        modifier = Modifier.semantics { contentDescription = searchLabel },
                    ) {
                        Ionicon(
                            name = "search-outline",
                            size = sPx(20).sp,
                            color = palette.gray,
                        )
                    }
                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .padding(start = 4.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (value.isEmpty()) {
                            Text(
                                text = strings.get("mobile.music.search_placeholder"),
                                style = rnTextStyle(
                                    fontSize = 15,
                                    weight = FontWeight.Light,
                                    color = palette.gray,
                                    letterSpacing = 0.45,
                                ),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        BasicTextField(
                            value = value,
                            onValueChange = onValueChange,
                            singleLine = true,
                            interactionSource = remember { MutableInteractionSource() },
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
                            .semantics { contentDescription = strings.get("mobile.common.search_clear") },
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
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(35).dp),
            ) {
                val tagLabels = listOf(
                    strings.get("mobile.common.search_scope_general"),
                    strings.get("mobile.common.search_scope_exact"),
                )
                RnChipTabs(
                    labels = tagLabels,
                    selectedIndex = searchTagIndex.coerceIn(tagLabels.indices),
                    onSelect = onSearchTagSelect,
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.hairline),
        )
    }
}

@Composable
private fun MusicRecommendationsPane(
    strings: social.flora.i18n.FloraStrings,
    fixtureMode: Boolean,
    api: MusicApi,
    onOpenGenre: (MusicGenreOption) -> Unit,
) {
    val scroll = rememberScrollState()
    FloraScrollActivity(state = scroll, owner = scroll)
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(top = sPx(15).dp, bottom = sPx(105).dp),
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        MusicFlowCard(
            genreId = null,
            subgenreId = null,
            title = strings.get("mobile.music.flow.title"),
            subtitle = strings.get("mobile.music.flow.subtitle"),
            strings = strings,
            loadWave = { exclude ->
                if (fixtureMode) {
                    MusicFixture.flowTracks(null, null)
                } else {
                    api.flowWave(take = 12, excludeTrackUuids = exclude)?.tracks
                }
            },
        )
        MusicGenresCarousel(
            strings = strings,
            onOpenGenre = onOpenGenre,
        )
    }
}

@Composable
private fun MusicMyMusicPane(
    strings: social.flora.i18n.FloraStrings,
    fixtureMode: Boolean,
    tracks: List<MusicTrack>,
    playlists: List<MusicPlaylist>,
    api: MusicApi,
    onCreatePlaylist: suspend (String) -> Boolean,
    onOpenPlaylist: (MusicPlaylist) -> Unit,
    onPlayTrack: (Int) -> Unit,
    onDeleteTrack: (MusicTrack) -> Unit,
) {
    val scroll = rememberScrollState()
    FloraScrollActivity(state = scroll, owner = scroll)
    val playback = MusicPlayback.state
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(top = sPx(15).dp, bottom = sPx(105).dp),
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        MusicPlaylistsCarousel(
            playlists = playlists,
            strings = strings,
            onCreate = onCreatePlaylist,
            onOpenPlaylist = onOpenPlaylist,
        )
        MusicTracksList(
            title = strings.get("mobile.music.tab.my_music"),
            tracks = tracks,
            strings = strings,
            playingId = playback.current?.id,
            playing = playback.playing,
            onPlayIndex = onPlayTrack,
            onDelete = onDeleteTrack,
        )
    }
}

@Composable
private fun MusicSearchResults(
    state: MusicSearchState,
    strings: social.flora.i18n.FloraStrings,
    onPlayIndex: (Int) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val scroll = rememberScrollState()
    FloraScrollActivity(state = scroll, owner = scroll)
    val playback = MusicPlayback.state
    when {
        state.loading -> Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = sPx(45).dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            CircularProgressIndicator(
                color = palette.greenLight,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
            MusicEmptyHint(strings.get("mobile.music.searching"))
        }

        state.error -> MusicEmptyHint(strings.get("mobile.music.search_error"))

        else -> Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scroll)
                .padding(top = sPx(15).dp, bottom = sPx(105).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            if (state.items.isNotEmpty()) {
                MusicTracksList(
                    title = strings.get("mobile.music.tracks"),
                    tracks = state.items,
                    strings = strings,
                    playingId = playback.current?.id,
                    playing = playback.playing,
                    onPlayIndex = onPlayIndex,
                )
            } else {
                MusicEmptyHint(strings.get("mobile.music.search_empty"))
            }
        }
    }
}

internal fun musicLibraryAfterTrackDelete(
    tracks: List<MusicTrack>,
    trackId: String,
): List<MusicTrack> = tracks.filterNot { it.id == trackId }

internal fun patchMusicCacheAfterTrackDelete(
    cache: FloraDataCache?,
    trackId: String,
) {
    if (cache == null) return
    val library = cache.peek<List<MusicTrack>>(FloraPreloadKeys.MUSIC_LIBRARY)
    if (library != null) {
        cache.put(FloraPreloadKeys.MUSIC_LIBRARY, musicLibraryAfterTrackDelete(library, trackId))
    }
    cache.invalidate(FloraPreloadKeys.MUSIC_PLAYLISTS)
}
