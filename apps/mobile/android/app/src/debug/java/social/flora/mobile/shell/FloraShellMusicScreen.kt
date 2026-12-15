package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraChromeIcons
import social.flora.mobile.shell.chrome.FloraMusicIcons

/** Tabs of the `music` surface, in the `MusicBrowseTab` order of `music_tab_bar.tsx`. */
internal enum class FloraMusicTab(val labelRes: Int) {
    Recommendations(R.string.flora_shell_music_tab_recommendations),
    MyMusic(R.string.flora_shell_music_tab_my),
}

/** Selected tab of the tab row: the source maps each pane to its pager index. */
internal fun musicTabForIndex(index: Int): FloraMusicTab = FloraMusicTab.entries[index]

/** Source `hasSearch = search.trim().length > 0`. */
internal fun musicHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/**
 * Source empty hint of `components/music/music_sections.tsx`: a non-empty
 * search shows the `MusicSearchResults` empty text; otherwise both browse tabs
 * show the `MusicTracksList` empty text.
 */
internal fun musicEmptyMessageRes(
    tab: FloraMusicTab,
    hasSearch: Boolean,
): Int {
    if (hasSearch) return FloraShellMusicStrings.EMPTY_SEARCH
    return when (tab) {
        FloraMusicTab.Recommendations, FloraMusicTab.MyMusic ->
            FloraShellMusicStrings.EMPTY_TRACKS
    }
}

/** One fixture track row (`components/music/music_track_row.tsx`). */
internal data class FloraMusicTrack(
    val titleRes: Int,
    val artistRes: Int,
    val durationMs: Int,
)

/** One fixture playlist card of `Моя музыка` (`music_sections.tsx`). */
internal data class FloraMusicPlaylist(
    val id: String,
    val titleRes: Int,
    val trackCountRes: Int,
)

/** Static fixture tracks of the `music` hub in source order. */
internal val musicFixtureTracks: List<FloraMusicTrack> = listOf(
    FloraMusicTrack(
        titleRes = R.string.flora_shell_music_fixture_track_night_title,
        artistRes = R.string.flora_shell_music_fixture_track_night_artist,
        durationMs = 225_000,
    ),
    FloraMusicTrack(
        titleRes = R.string.flora_shell_music_fixture_track_rain_title,
        artistRes = R.string.flora_shell_music_fixture_track_rain_artist,
        durationMs = 241_000,
    ),
    FloraMusicTrack(
        titleRes = R.string.flora_shell_music_fixture_track_north_title,
        artistRes = R.string.flora_shell_music_fixture_track_north_artist,
        durationMs = 178_000,
    ),
)

/** First two `MUSIC_GENRES` entries of the source genre carousel fixture. */
internal val musicFixtureGenres: List<Int> = listOf(
    R.string.flora_shell_music_fixture_genre_rock,
    R.string.flora_shell_music_fixture_genre_jazz,
)

/** User playlists of `Моя музыка`; the create card is rendered before them. */
internal val musicFixturePlaylists: List<FloraMusicPlaylist> = listOf(
    FloraMusicPlaylist(
        id = "favorites",
        titleRes = R.string.flora_shell_music_fixture_playlist_favorites,
        trackCountRes = R.string.flora_shell_music_fixture_playlist_favorites_count,
    ),
)

/** Port of `formatMusicDuration` of `lib/music/music_models.ts` (`M:SS`). */
internal fun musicDurationText(durationMs: Int): String {
    val totalSeconds = Math.round(durationMs.coerceAtLeast(0) / 1000.0).toInt()
    val minutes = totalSeconds / 60
    val seconds = totalSeconds % 60
    return "$minutes:${seconds.toString().padStart(2, '0')}"
}

/**
 * Tracks the search branch renders: every fixture track for a blank query,
 * otherwise the tracks whose title or artist contains the trimmed query
 * case-insensitively. The source search hits a remote endpoint; the shell has
 * no data plane, so the match runs locally over [allTracks].
 */
internal fun musicVisibleTracks(
    allTracks: List<FloraMusicTrack>,
    searchQuery: String,
    textOf: (Int) -> String,
): List<FloraMusicTrack> {
    if (!musicHasSearch(searchQuery)) return allTracks
    val query = searchQuery.trim().lowercase()
    return allTracks.filter { track ->
        textOf(track.titleRes).lowercase().contains(query) ||
            textOf(track.artistRes).lowercase().contains(query)
    }
}

/** Declared boxes of `design/layout/mobile/music.json`, in fine cells. */
internal object FloraShellMusicGrid {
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

/** Box ids of `design/layout/mobile/music.json` exposed as Compose test tags. */
internal object FloraShellMusicTags {
    const val SEARCH = "search"
    const val EMPTY = "empty"
}

/** Visible strings of the `music` surface, in box order. */
internal object FloraShellMusicStrings {
    val SEARCH_PLACEHOLDER = R.string.flora_shell_music_search_placeholder
    val CREATE = R.string.flora_shell_music_create
    val SEARCH_TAG_GENERAL = R.string.flora_shell_music_search_tag_general
    val SEARCH_TAG_EXACT = R.string.flora_shell_music_search_tag_exact
    val FLOW_TITLE = R.string.flora_shell_music_flow_title
    val FLOW_SUBTITLE = R.string.flora_shell_music_flow_subtitle
    val SECTION_GENRES = R.string.flora_shell_music_section_genres
    val SECTION_PLAYLISTS = R.string.flora_shell_music_section_playlists
    val SECTION_TRACKS = R.string.flora_shell_music_section_tracks
    val SECTION_MY_MUSIC = R.string.flora_shell_music_tab_my
    val PLAYLIST_CREATE = R.string.flora_shell_music_playlist_create
    val EMPTY_TRACKS = R.string.flora_shell_music_empty_tracks
    val EMPTY_SEARCH = R.string.flora_shell_music_empty_search
}

private val MusicSwapInset = 15.dp
private val MusicContentInset = 15.dp
private val MusicContentTop = 15.dp
private val MusicContentGap = 15.dp
private val MusicSectionGap = 10.dp
private val MusicFlowRadius = 18.dp
private val MusicFlowPadding = 15.dp
private val MusicFlowArt = 54.dp
private val MusicFlowArtRadius = 18.dp
private val MusicFlowArtIcon = 26.dp
private val MusicFlowPlay = 44.dp
private val MusicFlowPlayIcon = 20.dp
private val MusicFlowSubtitleGap = 3.dp
private val MusicGenreWidth = 132.dp
private val MusicGenreHeight = 86.dp
private val MusicGenreIcon = 20.dp
private val MusicPlaylistWidth = 132.dp
private val MusicPlaylistMinHeight = 150.dp
private val MusicPlaylistCoverHeight = 78.dp
private val MusicPlaylistCoverRadius = 16.dp
private val MusicPlaylistGap = 5.dp
private val MusicCreateIcon = 24.dp
private val MusicTrackMinHeight = 64.dp
private val MusicTrackCover = 42.dp
private val MusicTrackCoverRadius = 12.dp
private val MusicTrackCoverIcon = 18.dp
private val MusicTrackGap = 10.dp
private val MusicTrackPaddingHorizontal = 15.dp
private val MusicTrackPaddingVertical = 10.dp
private val MusicTrackTitleLine = 20.sp
private val MusicTrackArtistLine = 16.sp
private val MusicTrackArtistGap = 3.dp
private val MusicTrackDurationMinWidth = 38.dp
private val MusicEmptyTop = 45.dp
private val MusicEmptyHorizontal = 30.dp
private val MusicEmptyLine = 22.sp
private val MusicSectionTitleSize = 18.sp
private val MusicFlowTitleSize = 19.sp
private val MusicFlowSubtitleSize = 13.sp
private val MusicCardLabelSize = 15.sp
private val MusicPlaylistTitleSize = 14.sp
private val MusicPlaylistCountSize = 12.sp
private const val MUSIC_SECTION_TITLE_TRACKING_SP = 0.54f
private const val MUSIC_FLOW_TITLE_TRACKING_SP = 0.57f
private const val MUSIC_FLOW_SUBTITLE_TRACKING_SP = 0.39f
private const val MUSIC_CARD_LABEL_TRACKING_SP = 0.45f
private const val MUSIC_PLAYLIST_TITLE_TRACKING_SP = 0.42f
private const val MUSIC_ARTIST_TRACKING_SP = 0.36f
private const val MUSIC_CARD_BORDER_ALPHA = 0.08f
private const val MUSIC_HAIRLINE_ALPHA = 0.08f

/**
 * The list scrolls under the absolute [social.flora.mobile.shell.chrome.FloraTabBar], so
 * its last row must be able to clear the 59 dp bar and the navigation-bar inset.
 */
@Composable
private fun musicListBottomInset(): Dp =
    (FloraChrome.Metrics.TAB_BAR_DP + FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP + 15).dp +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

@Composable
private fun musicFixtureTexts(): Map<Int, String> = mapOf(
    R.string.flora_shell_music_fixture_track_night_title to
        stringResource(R.string.flora_shell_music_fixture_track_night_title),
    R.string.flora_shell_music_fixture_track_night_artist to
        stringResource(R.string.flora_shell_music_fixture_track_night_artist),
    R.string.flora_shell_music_fixture_track_rain_title to
        stringResource(R.string.flora_shell_music_fixture_track_rain_title),
    R.string.flora_shell_music_fixture_track_rain_artist to
        stringResource(R.string.flora_shell_music_fixture_track_rain_artist),
    R.string.flora_shell_music_fixture_track_north_title to
        stringResource(R.string.flora_shell_music_fixture_track_north_title),
    R.string.flora_shell_music_fixture_track_north_artist to
        stringResource(R.string.flora_shell_music_fixture_track_north_artist),
)

/**
 * Debug `music` surface (source: `apps/mobile/app/(tabs)/music/index.tsx`,
 * `components/music/music_sections.tsx`, `music_track_row.tsx` and
 * `music_tab_bar.tsx`).
 *
 * The source header lives in the app chrome. The shell has no music data
 * plane: the swap row renders the two browse tabs or the two search tags, the
 * `Рекомендации` pane shows the source-like flow card and genre cards, the
 * `Моя музыка` pane shows the playlist cards and three fixture track rows, and
 * an active query filters those tracks locally. Playback, the mini-player, the
 * pager, pull-to-refresh, the add-track modal and genre/playlist routes are
 * residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/music.json`:
 * `top_bar` 0..17 is the chrome host, `search` 18..24 is the single 35 dp swap
 * row (sub-tabs or search tags), and `empty` 25..155 is the scroll viewport, so
 * both content boxes span the full frame width. Box ids double as test tags,
 * which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun MusicScreen(modifier: Modifier, searchQuery: String = "") {
    val boxes = FloraShellMusicGrid
    var selectedTabIndex by rememberSaveable { mutableIntStateOf(0) }
    var selectedSearchTagIndex by rememberSaveable { mutableIntStateOf(0) }
    val tab = musicTabForIndex(selectedTabIndex)
    val hasSearch = musicHasSearch(searchQuery)
    val fixtureTexts = musicFixtureTexts()
    val textOf = { res: Int -> fixtureTexts.getValue(res) }
    val tracks = musicVisibleTracks(musicFixtureTracks, searchQuery, textOf)
    val emptyMessageRes = musicEmptyMessageRes(tab, hasSearch)
    val bottomInset = musicListBottomInset()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellMusicTags.SEARCH)
                .padding(horizontal = MusicSwapInset),
        ) {
            if (hasSearch) {
                FloraChipStrip(
                    chips = listOf(
                        stringResource(FloraShellMusicStrings.SEARCH_TAG_GENERAL),
                        stringResource(FloraShellMusicStrings.SEARCH_TAG_EXACT),
                    ),
                    selectedIndex = selectedSearchTagIndex,
                    onSelect = { selectedSearchTagIndex = it },
                )
            } else {
                FloraChipStrip(
                    chips = FloraMusicTab.entries.map { stringResource(it.labelRes) },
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
                .testTag(FloraShellMusicTags.EMPTY),
        ) {
            when {
                hasSearch -> {
                    if (tracks.isEmpty()) {
                        MusicEmptyHint(emptyMessageRes)
                    } else {
                        MusicSearchResults(
                            tracks = tracks,
                            textOf = textOf,
                            bottomInset = bottomInset,
                        )
                    }
                }

                tab == FloraMusicTab.Recommendations -> MusicRecommendations(bottomInset)

                else -> MusicMyMusic(
                    tracks = tracks,
                    textOf = textOf,
                    emptyMessageRes = emptyMessageRes,
                    bottomInset = bottomInset,
                )
            }
        }
    }
}

/** Source `RecommendationsSection`: flow card and genres carousel. */
@Composable
private fun MusicRecommendations(bottomInset: Dp) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = MusicContentTop, bottom = bottomInset),
        verticalArrangement = Arrangement.spacedBy(MusicContentGap),
    ) {
        item(key = "flow") {
            MusicFlowCard()
        }
        item(key = "genres") {
            Column(verticalArrangement = Arrangement.spacedBy(MusicSectionGap)) {
                MusicSectionTitle(FloraShellMusicStrings.SECTION_GENRES)
                MusicGenreRow()
            }
        }
    }
}

/** Source `MyMusicSection`: playlists carousel and `Моя музыка` track list. */
@Composable
private fun MusicMyMusic(
    tracks: List<FloraMusicTrack>,
    textOf: (Int) -> String,
    emptyMessageRes: Int,
    bottomInset: Dp,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = MusicContentTop, bottom = bottomInset),
        verticalArrangement = Arrangement.spacedBy(MusicContentGap),
    ) {
        item(key = "playlists") {
            Column(verticalArrangement = Arrangement.spacedBy(MusicSectionGap)) {
                MusicSectionTitle(FloraShellMusicStrings.SECTION_PLAYLISTS)
                MusicPlaylistRow()
            }
        }
        if (tracks.isEmpty()) {
            item(key = "empty") {
                MusicEmptyText(
                    messageRes = emptyMessageRes,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(
                            top = MusicEmptyTop,
                            start = MusicEmptyHorizontal,
                            end = MusicEmptyHorizontal,
                        ),
                )
            }
        } else {
            item(key = "tracks") {
                MusicTracksSection(
                    titleRes = FloraShellMusicStrings.SECTION_MY_MUSIC,
                    tracks = tracks,
                    textOf = textOf,
                )
            }
        }
    }
}

/** Source `MusicSearchResults`: local track matches under the `Треки` heading. */
@Composable
private fun MusicSearchResults(
    tracks: List<FloraMusicTrack>,
    textOf: (Int) -> String,
    bottomInset: Dp,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = MusicContentTop, bottom = bottomInset),
    ) {
        item(key = "tracks") {
            MusicTracksSection(
                titleRes = FloraShellMusicStrings.SECTION_TRACKS,
                tracks = tracks,
                textOf = textOf,
            )
        }
    }
}

@Composable
private fun MusicSectionTitle(titleRes: Int) {
    Text(
        text = stringResource(titleRes),
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = MusicContentInset),
        color = FloraChrome.Colors.WhiteTemplate,
        fontSize = MusicSectionTitleSize,
        fontWeight = FontWeight.Light,
        letterSpacing = MUSIC_SECTION_TITLE_TRACKING_SP.sp,
    )
}

/** Source `MusicFlowCard`: art, title/subtitle and the round play control. */
@Composable
private fun MusicFlowCard() {
    val shape = RoundedCornerShape(MusicFlowRadius)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = MusicContentInset)
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(MUSIC_CARD_BORDER_ALPHA), shape)
            .padding(MusicFlowPadding),
        horizontalArrangement = Arrangement.spacedBy(MusicContentGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(MusicFlowArt)
                .clip(RoundedCornerShape(MusicFlowArtRadius))
                .background(FloraChrome.Colors.WhiteTemplate),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.Sparkles,
                contentDescription = null,
                modifier = Modifier.size(MusicFlowArtIcon),
                tint = FloraChrome.Colors.GreenDark,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = stringResource(FloraShellMusicStrings.FLOW_TITLE),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = MusicFlowTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_FLOW_TITLE_TRACKING_SP.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(MusicFlowSubtitleGap))
            Text(
                text = stringResource(FloraShellMusicStrings.FLOW_SUBTITLE),
                color = FloraChrome.Colors.Gray,
                fontSize = MusicFlowSubtitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_FLOW_SUBTITLE_TRACKING_SP.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box(
            modifier = Modifier
                .size(MusicFlowPlay)
                .clip(CircleShape)
                .background(FloraChrome.Colors.WhiteTemplate),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.Play,
                contentDescription = null,
                modifier = Modifier.size(MusicFlowPlayIcon),
                tint = FloraChrome.Colors.Bg,
            )
        }
    }
}

@Composable
private fun MusicGenreRow() {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = MusicContentInset),
        horizontalArrangement = Arrangement.spacedBy(MusicContentGap),
    ) {
        musicFixtureGenres.forEach { genreRes ->
            MusicGenreCard(genreRes)
        }
    }
}

@Composable
private fun MusicGenreCard(titleRes: Int) {
    val shape = RoundedCornerShape(MusicFlowRadius)
    Column(
        modifier = Modifier
            .width(MusicGenreWidth)
            .height(MusicGenreHeight)
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(MUSIC_CARD_BORDER_ALPHA), shape)
            .padding(MusicContentInset),
        verticalArrangement = Arrangement.SpaceBetween,
    ) {
        Icon(
            imageVector = FloraMusicIcons.Radio,
            contentDescription = null,
            modifier = Modifier.size(MusicGenreIcon),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
        Text(
            text = stringResource(titleRes),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = MusicCardLabelSize,
            fontWeight = FontWeight.Light,
            letterSpacing = MUSIC_CARD_LABEL_TRACKING_SP.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun MusicPlaylistRow() {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = MusicContentInset),
        horizontalArrangement = Arrangement.spacedBy(MusicContentGap),
    ) {
        MusicCreatePlaylistCard()
        musicFixturePlaylists.forEach { playlist ->
            MusicPlaylistCard(playlist)
        }
    }
}

@Composable
private fun MusicCreatePlaylistCard() {
    val shape = RoundedCornerShape(MusicFlowRadius)
    Column(
        modifier = Modifier
            .width(MusicPlaylistWidth)
            .heightIn(min = MusicPlaylistMinHeight)
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(MUSIC_CARD_BORDER_ALPHA), shape)
            .padding(MusicContentInset),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(
            imageVector = FloraChromeIcons.Add,
            contentDescription = null,
            modifier = Modifier.size(MusicCreateIcon),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
        Spacer(modifier = Modifier.height(MusicPlaylistGap))
        Text(
            text = stringResource(FloraShellMusicStrings.PLAYLIST_CREATE),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = MusicPlaylistTitleSize,
            fontWeight = FontWeight.Light,
            letterSpacing = MUSIC_PLAYLIST_TITLE_TRACKING_SP.sp,
        )
    }
}

@Composable
private fun MusicPlaylistCard(playlist: FloraMusicPlaylist) {
    val shape = RoundedCornerShape(MusicFlowRadius)
    Column(
        modifier = Modifier
            .width(MusicPlaylistWidth)
            .heightIn(min = MusicPlaylistMinHeight)
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(MUSIC_CARD_BORDER_ALPHA), shape)
            .padding(MusicContentInset),
        verticalArrangement = Arrangement.spacedBy(MusicPlaylistGap),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(MusicPlaylistCoverHeight)
                .clip(RoundedCornerShape(MusicPlaylistCoverRadius))
                .background(FloraChrome.Colors.GreenDark),
        )
        Text(
            text = stringResource(playlist.titleRes),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = MusicPlaylistTitleSize,
            fontWeight = FontWeight.Light,
            letterSpacing = MUSIC_PLAYLIST_TITLE_TRACKING_SP.sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Text(
            text = stringResource(playlist.trackCountRes),
            color = FloraChrome.Colors.Gray,
            fontSize = MusicPlaylistCountSize,
        )
    }
}

@Composable
private fun MusicTracksSection(
    titleRes: Int,
    tracks: List<FloraMusicTrack>,
    textOf: (Int) -> String,
) {
    Column(verticalArrangement = Arrangement.spacedBy(MusicSectionGap)) {
        MusicSectionTitle(titleRes)
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(FloraChrome.Colors.Surface),
        ) {
            tracks.forEachIndexed { index, track ->
                MusicTrackRow(track, textOf)
                if (index < tracks.lastIndex) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(1.dp)
                            .background(FloraChrome.Colors.overlay(MUSIC_HAIRLINE_ALPHA)),
                    )
                }
            }
        }
    }
}

@Composable
private fun MusicTrackRow(track: FloraMusicTrack, textOf: (Int) -> String) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = MusicTrackMinHeight)
            .padding(
                horizontal = MusicTrackPaddingHorizontal,
                vertical = MusicTrackPaddingVertical,
            ),
        horizontalArrangement = Arrangement.spacedBy(MusicTrackGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(MusicTrackCover)
                .clip(RoundedCornerShape(MusicTrackCoverRadius))
                .background(FloraChrome.Colors.GreenDark),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.MusicNote,
                contentDescription = null,
                modifier = Modifier.size(MusicTrackCoverIcon),
                tint = FloraChrome.Colors.WhiteTemplate,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = textOf(track.titleRes),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = FloraChrome.Type.BODY_SP.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                lineHeight = MusicTrackTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(MusicTrackArtistGap))
            Text(
                text = textOf(track.artistRes),
                color = FloraChrome.Colors.Gray,
                fontSize = 12.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_ARTIST_TRACKING_SP.sp,
                lineHeight = MusicTrackArtistLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(
            text = musicDurationText(track.durationMs),
            modifier = Modifier.widthIn(min = MusicTrackDurationMinWidth),
            color = FloraChrome.Colors.Gray,
            fontSize = 12.sp,
            textAlign = TextAlign.End,
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, horizontal 30, line 22. */
@Composable
private fun MusicEmptyHint(messageRes: Int) {
    MusicEmptyText(
        messageRes = messageRes,
        modifier = Modifier
            .fillMaxSize()
            .padding(
                top = MusicEmptyTop,
                start = MusicEmptyHorizontal,
                end = MusicEmptyHorizontal,
            ),
    )
}

@Composable
private fun MusicEmptyText(messageRes: Int, modifier: Modifier = Modifier) {
    Column(modifier = modifier) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier.fillMaxWidth(),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = MusicEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
