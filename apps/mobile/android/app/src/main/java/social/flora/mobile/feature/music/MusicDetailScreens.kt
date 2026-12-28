package social.flora.mobile.feature.music

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraConfirmDialog
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

private const val ARTIST_PAGE_SIZE = 40

/**
 * Shared frame of the four music detail surfaces: RN `MusicDetailLayout`
 * (back button, title/subtitle, hairline), tab bar, mini-player and overlay
 * slot for confirmation dialogs.
 */
@Composable
private fun MusicDetailScaffold(
    surface: FloraSurface,
    runtime: FloraRuntime,
    title: String,
    subtitle: String?,
    strings: FloraStrings,
    onBack: () -> Unit,
    action: (@Composable () -> Unit)? = null,
    overlay: @Composable BoxScope.() -> Unit = {},
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    FloraSurfaceScaffold(
        surface = surface,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            MusicDetailLayout(
                title = title,
                subtitle = subtitle,
                strings = strings,
                onBack = onBack,
                action = action,
            ) {
                content()
            }
            FloraTabBar(
                selected = FloraTab.MUSIC,
                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )
            MusicMiniPlayerOverlay()
            overlay()
        }
    }
}

/** RN `styles.content` of the detail scroll views: padding 15/105, gap 15. */
@Composable
private fun MusicDetailScroll(content: @Composable ColumnScope.() -> Unit) {
    val scroll = rememberScrollState()
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(top = sPx(15).dp, bottom = sPx(105).dp),
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        content = content,
    )
}

/** RN `genre/[genreId].tsx`. */
@Composable
fun MusicGenreScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = MusicFixture.isFixtureMode(fixture)
    val api = remember(runtime) { MusicApi(runtime.apiClient) }
    val routeGenreId = route.param(FloraDeepLinks.PARAM_GENRE_ID).orEmpty()
    val genreId = if (fixtureMode) routeGenreId.ifEmpty { MusicFixture.GenrePopId } else routeGenreId

    var loading by remember(fixture) { mutableStateOf(true) }
    var page by remember(fixture) { mutableStateOf<MusicGenrePage?>(null) }
    var failed by remember(fixture) { mutableStateOf(false) }

    LaunchedEffect(fixture, fixtureMode, genreId) {
        if (fixtureMode) {
            val resolved = if (fixture == FloraShellFixture.MusicGenreError) {
                null
            } else {
                MusicFixture.genrePage(genreId, null)
            }
            page = resolved
            failed = resolved == null
            loading = false
            return@LaunchedEffect
        }
        loading = true
        failed = false
        val result = if (genreId.isEmpty()) null else api.genrePage(genreId)
        page = result
        failed = result == null
        loading = false
    }

    val current = page
    val tested = current?.genre?.id ?: genreId
    val playback = MusicPlayback.state
    MusicDetailScaffold(
        surface = FloraSurface.MUSIC_GENRE,
        runtime = runtime,
        title = current?.genre?.title ?: strings.get("mobile.music_genre.title"),
        subtitle = current?.let { musicTrackCount(it.genre.trackCount, strings) },
        strings = strings,
        onBack = { runtime.navigator.back() },
    ) {
        when {
            loading -> MusicLoadingCenter()

            failed || current == null -> MusicLoadErrorHint(
                strings.get("mobile.music_genre.load_error"),
            )

            else -> MusicDetailScroll {
                MusicFlowCard(
                    genreId = tested,
                    subgenreId = null,
                    title = musicGenreFlowTitle(current.genre.title, strings),
                    subtitle = strings.get("mobile.music_genre.recommendations"),
                    strings = strings,
                    loadWave = { exclude ->
                        if (fixtureMode) {
                            MusicFixture.flowTracks(tested, null)
                        } else {
                            api.flowWave(take = 12, genreId = tested, excludeTrackUuids = exclude)?.tracks
                        }
                    },
                )
                if (current.genre.subgenres.isNotEmpty()) {
                    MusicSubgenresSection(
                        subgenres = current.genre.subgenres,
                        strings = strings,
                        onOpenSubgenre = { subgenre ->
                            runtime.navigator.navigate(
                                FloraRoute(
                                    FloraSurface.MUSIC_SUBGENRE,
                                    mapOf(
                                        FloraDeepLinks.PARAM_GENRE_ID to tested,
                                        FloraDeepLinks.PARAM_SUBGENRE_ID to subgenre.id,
                                    ),
                                ),
                            )
                        },
                    )
                }
                MusicGenreCollections(
                    collections = current.collections,
                    strings = strings,
                    playback = playback,
                    sourcePrefix = "genre:$tested",
                )
            }
        }
    }
}

/** RN `genre/[genreId]/[subgenreId].tsx`. */
@Composable
fun MusicSubgenreScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = MusicFixture.isFixtureMode(fixture)
    val api = remember(runtime) { MusicApi(runtime.apiClient) }
    val routeGenreId = route.param(FloraDeepLinks.PARAM_GENRE_ID).orEmpty()
    val routeSubgenreId = route.param(FloraDeepLinks.PARAM_SUBGENRE_ID).orEmpty()
    val genreId = if (fixtureMode) routeGenreId.ifEmpty { MusicFixture.GenrePopId } else routeGenreId
    val subgenreId = if (fixtureMode) {
        routeSubgenreId.ifEmpty { MusicFixture.SubgenreIndiePopId }
    } else {
        routeSubgenreId
    }

    var loading by remember(fixture) { mutableStateOf(true) }
    var page by remember(fixture) { mutableStateOf<MusicGenrePage?>(null) }
    var failed by remember(fixture) { mutableStateOf(false) }

    LaunchedEffect(fixture, fixtureMode, genreId, subgenreId) {
        if (fixtureMode) {
            val resolved = if (fixture == FloraShellFixture.MusicSubgenreError) {
                null
            } else {
                MusicFixture.genrePage(genreId, subgenreId)
            }
            page = resolved
            failed = resolved == null
            loading = false
            return@LaunchedEffect
        }
        loading = true
        failed = false
        val result = if (genreId.isEmpty() || subgenreId.isEmpty()) {
            null
        } else {
            api.genrePage(genreId, subgenreId)
        }
        page = result
        failed = result == null
        loading = false
    }

    val current = page
    val tested = current?.genre?.id ?: genreId
    val testedSubgenre = current?.activeSubgenre?.id ?: subgenreId
    val headerTitle = current?.activeSubgenre?.title
        ?: current?.genre?.title
        ?: strings.get("mobile.music_subgenre.title")
    val playback = MusicPlayback.state
    MusicDetailScaffold(
        surface = FloraSurface.MUSIC_SUBGENRE,
        runtime = runtime,
        title = headerTitle,
        subtitle = current?.genre?.title,
        strings = strings,
        onBack = { runtime.navigator.back() },
    ) {
        when {
            loading -> MusicLoadingCenter()

            failed || current == null -> MusicLoadErrorHint(
                strings.get("mobile.music_subgenre.load_error"),
            )

            else -> MusicDetailScroll {
                MusicFlowCard(
                    genreId = tested,
                    subgenreId = testedSubgenre,
                    title = musicSubgenreFlowTitle(headerTitle, strings),
                    subtitle = strings.get("mobile.music_subgenre.recommendations"),
                    strings = strings,
                    loadWave = { exclude ->
                        if (fixtureMode) {
                            MusicFixture.flowTracks(tested, testedSubgenre)
                        } else {
                            api.flowWave(
                                take = 12,
                                genreId = tested,
                                subgenreId = testedSubgenre,
                                excludeTrackUuids = exclude,
                            )?.tracks
                        }
                    },
                )
                MusicGenreCollections(
                    collections = current.collections,
                    strings = strings,
                    playback = playback,
                    sourcePrefix = "genre:$tested:$testedSubgenre",
                )
            }
        }
    }
}

@Composable
private fun MusicGenreCollections(
    collections: List<MusicGenreCollection>,
    strings: FloraStrings,
    playback: MusicQueueState,
    sourcePrefix: String,
) {
    collections.forEach { collection ->
        MusicTracksList(
            title = collection.title,
            tracks = collection.tracks,
            strings = strings,
            playingId = playback.current?.id,
            playing = playback.playing,
            onPlayIndex = { index ->
                MusicPlayback.playQueue(
                    tracks = musicTracksToPlayerTracks(collection.tracks),
                    startIndex = index,
                    sourceId = "$sourcePrefix:${collection.id}",
                )
            },
        )
    }
}

/** RN `artist/[artistUuid].tsx`: hero with «Слушать», paged artist tracks. */
@Composable
fun MusicArtistScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = MusicFixture.isFixtureMode(fixture)
    val api = remember(runtime) { MusicApi(runtime.apiClient) }
    val routeArtistUuid = route.param(FloraDeepLinks.PARAM_ARTIST_UUID).orEmpty()
    val artistUuid = if (fixtureMode) routeArtistUuid.ifEmpty { MusicFixture.ArtistUuid } else routeArtistUuid

    var loading by remember(fixture) { mutableStateOf(true) }
    var artist by remember(fixture) { mutableStateOf<MusicArtist?>(null) }
    var tracks by remember(fixture) { mutableStateOf(emptyList<MusicTrack>()) }
    var totalCount by remember(fixture) { mutableIntStateOf(0) }
    var currentPage by remember(fixture) { mutableIntStateOf(1) }
    var failed by remember(fixture) { mutableStateOf(false) }
    var loadingMore by remember(fixture) { mutableStateOf(false) }

    LaunchedEffect(fixture, fixtureMode, artistUuid) {
        if (fixtureMode) {
            val resolvedArtist = if (fixture == FloraShellFixture.MusicArtistError) {
                null
            } else {
                MusicFixture.artist(artistUuid)
            }
            val resolvedTracks = if (resolvedArtist == null) {
                emptyList()
            } else {
                MusicFixture.artistTracks(artistUuid)
            }
            artist = resolvedArtist
            tracks = resolvedTracks
            totalCount = resolvedTracks.size
            currentPage = 1
            failed = resolvedArtist == null
            loading = false
            return@LaunchedEffect
        }
        loading = true
        failed = false
        loadingMore = false
        tracks = emptyList()
        totalCount = 0
        currentPage = 1
        val resolvedArtist = if (artistUuid.isEmpty()) null else api.artist(artistUuid)
        val resolvedTracks = if (artistUuid.isEmpty()) {
            null
        } else {
            api.artistTracks(artistUuid, 1, ARTIST_PAGE_SIZE)
        }
        artist = resolvedArtist
        if (resolvedTracks != null) {
            tracks = resolvedTracks.tracks
            totalCount = maxOf(resolvedTracks.totalCount, resolvedTracks.tracks.size)
        }
        failed = resolvedArtist == null
        loading = false
    }

    val scroll = rememberScrollState()
    val loadMoreThreshold = sPx(180)
    val atEnd by remember(scroll) {
        derivedStateOf {
            scroll.maxValue > 0 && scroll.value >= scroll.maxValue - loadMoreThreshold
        }
    }
    LaunchedEffect(atEnd, fixtureMode, artistUuid) {
        if (!atEnd || fixtureMode || loading || loadingMore) return@LaunchedEffect
        if (tracks.size >= totalCount) return@LaunchedEffect
        loadingMore = true
        val nextPage = currentPage + 1
        val result = api.artistTracks(artistUuid, nextPage, ARTIST_PAGE_SIZE)
        if (result != null) {
            val known = tracks.map { it.id }.toSet()
            tracks = tracks + result.tracks.filterNot { it.id in known }
            totalCount = maxOf(result.totalCount, tracks.size)
            currentPage = nextPage
        }
        loadingMore = false
    }

    val current = artist
    val playback = MusicPlayback.state
    MusicDetailScaffold(
        surface = FloraSurface.MUSIC_ARTIST,
        runtime = runtime,
        title = current?.displayName ?: strings.get("mobile.music_artist.title"),
        subtitle = current?.let { musicTrackCount(it.tracksCount, strings) },
        strings = strings,
        onBack = { runtime.navigator.back() },
    ) {
        when {
            loading -> MusicLoadingCenter()

            failed || current == null -> MusicLoadErrorHint(
                strings.get("mobile.music_artist.load_error"),
            )

            else -> {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(scroll)
                        .padding(top = sPx(15).dp, bottom = sPx(105).dp),
                    verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                ) {
                    MusicHeroCard(
                        title = current.displayName,
                        subtitle = musicTrackCount(current.tracksCount, strings),
                        playLabel = strings.get("mobile.music_artist.listen"),
                        playEnabled = tracks.isNotEmpty(),
                        onPlay = {
                            if (tracks.isNotEmpty()) {
                                MusicPlayback.playQueue(
                                    tracks = musicTracksToPlayerTracks(tracks),
                                    startIndex = 0,
                                    sourceId = "artist:${current.artistUuid}",
                                )
                            }
                        },
                        cover = {
                            Box(
                                modifier = Modifier
                                    .size(sPx(92).dp)
                                    .clip(CircleShape)
                                    .background(palette.greenLight),
                                contentAlignment = Alignment.Center,
                            ) {
                                Ionicon(
                                    name = "person",
                                    size = sPx(34).sp,
                                    color = palette.greenDark,
                                )
                            }
                        },
                    )
                    MusicTracksList(
                        title = strings.get("mobile.music_artist.recommendations"),
                        tracks = tracks,
                        strings = strings,
                        playingId = playback.current?.id,
                        playing = playback.playing,
                        onPlayIndex = { index ->
                            MusicPlayback.playQueue(
                                tracks = musicTracksToPlayerTracks(tracks),
                                startIndex = index,
                                sourceId = "artist:${current.artistUuid}",
                            )
                        },
                    )
                }
            }
        }
    }
}

/** RN `playlist/[playlistId].tsx`: hero, tracks and confirmed playlist/track deletion. */
@Composable
fun MusicPlaylistScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = MusicFixture.isFixtureMode(fixture)
    val api = remember(runtime) { MusicApi(runtime.apiClient) }
    val dataCache = if (fixtureMode) null else LocalFloraDataCache.current
    val scope = rememberCoroutineScope()
    val routePlaylistId = route.param(FloraDeepLinks.PARAM_PLAYLIST_ID).orEmpty()
    val playlistId = if (fixtureMode) {
        routePlaylistId.ifEmpty { MusicFixture.PlaylistFavoritesId }
    } else {
        routePlaylistId
    }

    var loading by remember(fixture) { mutableStateOf(true) }
    var playlist by remember(fixture) { mutableStateOf<MusicPlaylist?>(null) }
    var failed by remember(fixture) { mutableStateOf(false) }
    var pendingDeleteTrack by remember { mutableStateOf<MusicTrack?>(null) }
    var pendingDeletePlaylist by remember { mutableStateOf(false) }

    LaunchedEffect(fixture, fixtureMode, playlistId) {
        if (fixtureMode) {
            val resolved = if (fixture == FloraShellFixture.MusicPlaylistError) {
                null
            } else {
                MusicFixture.playlist(playlistId)
            }
            playlist = resolved
            failed = resolved == null
            loading = false
            return@LaunchedEffect
        }
        loading = true
        failed = false
        val result = if (playlistId.isEmpty()) null else api.playlist(playlistId)
        playlist = result
        failed = result == null
        loading = false
    }

    fun confirmDeleteTrack(track: MusicTrack) {
        val current = playlist ?: return
        pendingDeleteTrack = null
        if (fixtureMode) {
            val remaining = current.tracks.orEmpty().filterNot { it.id == track.id }
            playlist = current.copy(tracks = remaining, trackCount = remaining.size)
            return
        }
        scope.launch {
            if (api.deleteTrack(track.id)) {
                val latest = playlist ?: return@launch
                val remaining = latest.tracks.orEmpty().filterNot { it.id == track.id }
                playlist = latest.copy(
                    tracks = remaining,
                    trackCount = maxOf(0, latest.trackCount - 1),
                )
                dataCache?.invalidatePrefix("music:")
                dataCache?.invalidatePrefix("${FloraPreloadKeys.SEARCH_PREFIX}music:")
            }
        }
    }

    fun confirmDeletePlaylist() {
        val current = playlist ?: return
        pendingDeletePlaylist = false
        if (fixtureMode) {
            runtime.navigator.back()
            return
        }
        scope.launch {
            if (api.deletePlaylist(current.id)) {
                dataCache?.invalidatePrefix("music:")
                dataCache?.invalidatePrefix("${FloraPreloadKeys.SEARCH_PREFIX}music:")
                runtime.navigator.back()
            }
        }
    }

    BackHandler(enabled = pendingDeleteTrack != null || pendingDeletePlaylist) {
        pendingDeleteTrack = null
        pendingDeletePlaylist = false
    }

    val current = playlist
    val tracks = current?.tracks.orEmpty()
    val playback = MusicPlayback.state
    val headerAction: (@Composable () -> Unit)? = if (current?.canDelete == true) {
        {
            Box(
                modifier = Modifier
                    .size(sPx(38).dp)
                    .clip(CircleShape)
                    .musicPressable(onClick = { pendingDeletePlaylist = true })
                    .semantics {
                        contentDescription = strings.get("mobile.music_playlist.delete_title")
                    },
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = "trash-outline",
                    size = sPx(18).sp,
                    color = palette.gray,
                )
            }
        }
    } else {
        null
    }

    MusicDetailScaffold(
        surface = FloraSurface.MUSIC_PLAYLIST,
        runtime = runtime,
        title = current?.title ?: strings.get("mobile.music_playlist.title"),
        subtitle = current?.let { musicTrackCount(it.trackCount, strings) },
        strings = strings,
        onBack = { runtime.navigator.back() },
        action = headerAction,
        overlay = {
            val deletePlaylist = current
            if (pendingDeletePlaylist && deletePlaylist != null) {
                FloraConfirmDialog(
                    title = strings.get("mobile.music_playlist.delete_title"),
                    message = musicPlaylistDeleteConfirm(deletePlaylist.title, strings),
                    confirmLabel = strings.get("mobile.common.delete"),
                    cancelLabel = strings.get("mobile.common.cancel"),
                    destructive = true,
                    onConfirm = { confirmDeletePlaylist() },
                    onDismiss = { pendingDeletePlaylist = false },
                )
            }
            val deleteTrack = pendingDeleteTrack
            if (deleteTrack != null) {
                FloraConfirmDialog(
                    title = strings.get("mobile.music.track_delete_title"),
                    message = musicTrackDeleteConfirm(deleteTrack.title, strings),
                    confirmLabel = strings.get("mobile.common.delete"),
                    cancelLabel = strings.get("mobile.common.cancel"),
                    destructive = true,
                    onConfirm = { confirmDeleteTrack(deleteTrack) },
                    onDismiss = { pendingDeleteTrack = null },
                )
            }
        },
    ) {
        when {
            loading -> MusicLoadingCenter()

            failed || current == null -> MusicLoadErrorHint(
                strings.get("mobile.music_playlist.load_error"),
            )

            else -> MusicDetailScroll {
                MusicHeroCard(
                    title = current.title,
                    subtitle = musicTrackCount(current.trackCount, strings),
                    playLabel = strings.get("mobile.music_artist.listen"),
                    playEnabled = tracks.isNotEmpty(),
                    onPlay = {
                        if (tracks.isNotEmpty()) {
                            MusicPlayback.playQueue(
                                tracks = musicTracksToPlayerTracks(tracks),
                                startIndex = 0,
                                sourceId = "playlist:${current.id}",
                            )
                        }
                    },
                    cover = {
                        Box(
                            modifier = Modifier
                                .size(sPx(92).dp)
                                .clip(RoundedCornerShape(sPx(20).dp))
                                .background(current.coverColor),
                        )
                    },
                )
                MusicTracksList(
                    title = strings.get("mobile.music.tracks"),
                    tracks = tracks,
                    strings = strings,
                    playingId = playback.current?.id,
                    playing = playback.playing,
                    onPlayIndex = { index ->
                        MusicPlayback.playQueue(
                            tracks = musicTracksToPlayerTracks(tracks),
                            startIndex = index,
                            sourceId = "playlist:${current.id}",
                        )
                    },
                    onDelete = { track -> pendingDeleteTrack = track },
                )
            }
        }
    }
}

/** RN subgenre chip row of `genre/[genreId].tsx`. */
@Composable
private fun MusicSubgenresSection(
    subgenres: List<MusicSubgenre>,
    strings: FloraStrings,
    onOpenSubgenre: (MusicSubgenre) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val scroll = rememberScrollState()
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        MusicSectionHeader(
            title = strings.get("mobile.music_genre.subgenres"),
            letterSpacing = 0.0,
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(scroll)
                .padding(horizontal = sPx(15).dp),
            horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            subgenres.forEach { subgenre ->
                Box(
                    modifier = Modifier
                        .heightIn(min = sPx(34).dp)
                        .clip(RoundedCornerShape(999.dp))
                        .border(1.dp, palette.greenDark, RoundedCornerShape(999.dp))
                        .musicPressable(onClick = { onOpenSubgenre(subgenre) })
                        .padding(horizontal = sPx(15).dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = subgenre.title,
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Normal,
                            color = palette.greenLight,
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/** Registers the five music surfaces on [registry]. */
fun registerMusicScreens(registry: FloraScreenRegistry) {
    registry.register(
        FloraSurface.MUSIC,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MusicHubScreen(runtime)
            }
        },
    )
    registry.register(
        FloraSurface.MUSIC_GENRE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MusicGenreScreen(runtime, route)
            }
        },
    )
    registry.register(
        FloraSurface.MUSIC_SUBGENRE,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MusicSubgenreScreen(runtime, route)
            }
        },
    )
    registry.register(
        FloraSurface.MUSIC_ARTIST,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MusicArtistScreen(runtime, route)
            }
        },
    )
    registry.register(
        FloraSurface.MUSIC_PLAYLIST,
        object : FloraScreenProvider {
            @Composable
            override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                MusicPlaylistScreen(runtime, route)
            }
        },
    )
}
