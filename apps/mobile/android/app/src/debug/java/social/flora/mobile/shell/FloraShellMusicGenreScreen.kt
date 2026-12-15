package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraMusicIcons

/** One collection section of the genre page (`MusicTracksList` of `music_sections.tsx`). */
internal data class FloraMusicGenreCollection(
    val id: String,
    val titleRes: Int,
    val tracks: List<FloraMusicTrack>,
)

private fun musicGenreFixtureTrack(titleRes: Int): FloraMusicTrack =
    musicFixtureTracks.first { it.titleRes == titleRes }

/** Preferred genre of `music_genre`; the title fallback lives in the detail header. */
internal val musicGenreFixtureTitleRes: Int = R.string.flora_shell_music_fixture_genre_rock

/** Three subgenre chips of the fixture genre, in source chip order. */
internal val musicGenreFixtureSubgenres: List<Int> = listOf(
    R.string.flora_shell_music_genre_chip_punk,
    R.string.flora_shell_music_genre_chip_metal,
    R.string.flora_shell_music_genre_chip_indie,
)

/**
 * Two source-like collections: `Популярное в жанре` with two tracks and
 * `Новое` with one track. The three fixture tracks are shared with the music
 * hub so titles, artists and durations stay identical across surfaces.
 */
internal val musicGenreFixtureCollections: List<FloraMusicGenreCollection> = listOf(
    FloraMusicGenreCollection(
        id = "popular",
        titleRes = R.string.flora_shell_music_genre_collection_popular,
        tracks = listOf(
            musicGenreFixtureTrack(R.string.flora_shell_music_fixture_track_night_title),
            musicGenreFixtureTrack(R.string.flora_shell_music_fixture_track_rain_title),
        ),
    ),
    FloraMusicGenreCollection(
        id = "new",
        titleRes = R.string.flora_shell_music_genre_collection_new,
        tracks = listOf(
            musicGenreFixtureTrack(R.string.flora_shell_music_fixture_track_north_title),
        ),
    ),
)

/** All fixture tracks of the genre page in collection order (3 tracks). */
internal val musicGenreFixtureTracks: List<FloraMusicTrack> =
    musicGenreFixtureCollections.flatMap { it.tracks }

/** Source `MusicTracksList` empty text shown when the genre has no collections. */
internal fun musicGenreEmptyMessageRes(): Int = R.string.flora_shell_music_genre_empty

/** Source header subtitle format `${genre.trackCount} треков`. */
internal fun musicGenreTracksSubtitle(trackCount: Int): String = "$trackCount треков"

/** Declared boxes of `design/layout/mobile/music_genre.json`, in fine cells. */
internal object FloraShellMusicGenreGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val FLOW_TOP = 22
    const val FLOW_HEIGHT = 24
    const val FLOW_GAP = FLOW_TOP - CONTENT_TOP

    const val SUBGENRES_TOP = 48
    const val SUBGENRES_HEIGHT = 7
    const val SUBGENRES_GAP = SUBGENRES_TOP - (FLOW_TOP + FLOW_HEIGHT)

    const val EMPTY_TOP = 55
    const val EMPTY_HEIGHT = 101
    const val EMPTY_GAP = EMPTY_TOP - (SUBGENRES_TOP + SUBGENRES_HEIGHT)
}

/** Box ids of `design/layout/mobile/music_genre.json` exposed as Compose test tags. */
internal object FloraShellMusicGenreTags {
    const val FLOW = "flow"
    const val SUBGENRES = "subgenres"
    const val EMPTY = "empty"
}

private val MusicGenreHorizontalPadding = 15.dp
private val MusicGenreFlowPadding = 15.dp
private val MusicGenreFlowRadius = 18.dp
private val MusicGenreFlowGap = 15.dp
private val MusicGenreFlowArt = 54.dp
private val MusicGenreFlowArtRadius = 18.dp
private val MusicGenreFlowArtIcon = 26.dp
private val MusicGenreFlowPlay = 44.dp
private val MusicGenreFlowPlayIcon = 20.dp
private val MusicGenreFlowTitleSize = 19.sp
private val MusicGenreFlowTitleLine = 24.sp
private val MusicGenreFlowSubtitleSize = 13.sp
private val MusicGenreFlowSubtitleLine = 18.sp
private val MusicGenreFlowSubtitleGap = 5.dp
private val MusicGenreChipHeight = 34.dp
private val MusicGenreChipRadius = 999.dp
private val MusicGenreChipPaddingHorizontal = 15.dp
private val MusicGenreChipGap = 10.dp
private val MusicGenreChipTextSize = 13.sp
private val MusicGenreListTop = 15.dp
private val MusicGenreListBottomGap = 15.dp
private val MusicGenreCollectionGap = 15.dp
private val MusicGenreSectionGap = 10.dp
private val MusicGenreSectionTitleSize = 18.sp
private val MusicGenreTrackMinHeight = 64.dp
private val MusicGenreTrackPaddingHorizontal = 15.dp
private val MusicGenreTrackPaddingVertical = 10.dp
private val MusicGenreTrackGap = 12.dp
private val MusicGenreTrackCover = 42.dp
private val MusicGenreTrackCoverRadius = 12.dp
private val MusicGenreTrackCoverIcon = 18.dp
private val MusicGenreTrackTitleSize = 15.sp
private val MusicGenreTrackTitleLine = 20.sp
private val MusicGenreTrackArtistSize = 12.sp
private val MusicGenreTrackArtistLine = 16.sp
private val MusicGenreTrackArtistGap = 2.dp
private val MusicGenreTrackDurationMinWidth = 38.dp
private val MusicGenreEmptyTop = 45.dp
private val MusicGenreEmptyHorizontal = 30.dp
private val MusicGenreEmptyLine = 22.sp
private const val MUSIC_GENRE_SECTION_TITLE_TRACKING_SP = 0.54f
private const val MUSIC_GENRE_FLOW_TITLE_TRACKING_SP = 0.57f
private const val MUSIC_GENRE_FLOW_SUBTITLE_TRACKING_SP = 0.39f
private const val MUSIC_GENRE_CHIP_TRACKING_SP = 0.39f
private const val MUSIC_GENRE_TRACK_TITLE_TRACKING_SP = 0.45f
private const val MUSIC_GENRE_TRACK_ARTIST_TRACKING_SP = 0.36f
private const val MUSIC_GENRE_CARD_BORDER_ALPHA = 0.08f
private const val MUSIC_GENRE_TRACK_HAIRLINE_ALPHA = 0.06f

/** Secondary detail route has no tab bar, so only the navigation-bar inset clears the list. */
@Composable
private fun musicGenreListBottomInset(): Dp =
    MusicGenreListBottomGap +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `music_genre` detail surface (source:
 * `apps/mobile/app/(tabs)/music/genre/[genreId].tsx`, `music_detail_layout.tsx`,
 * `music_sections.tsx` and `music_track_row.tsx`).
 *
 * The source detail header (`Рок` / `3 треков`) lives in the app chrome. The
 * shell has no music data plane: the screen renders the genre-flow card, the
 * three-chip subgenre strip and two fixture collections with the shared
 * three-track fixture; an empty collection list falls back to the source
 * `Треков пока нет.` hint. Subgenre navigation, playback and the load-error
 * state are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/music_genre.json`: `top_bar` 0..17 is the chrome host,
 * `flow` 22..46 is the 120 dp flow card, `subgenres` 48..54 is the 35 dp chip
 * row and `empty` 55..155 is the collection viewport down to the frame end.
 * Every box spans the full frame width and carries its box id as a test tag,
 * which is exposed to UIAutomator as the resource id.
 */
@Composable
internal fun MusicGenreScreen(modifier: Modifier) {
    val boxes = FloraShellMusicGenreGrid
    val collections = musicGenreFixtureCollections
    val bottomInset = musicGenreListBottomInset()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.FLOW_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FLOW_HEIGHT))
                .testTag(FloraShellMusicGenreTags.FLOW)
                .padding(horizontal = MusicGenreHorizontalPadding),
        ) {
            MusicGenreFlowCard()
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SUBGENRES_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SUBGENRES_HEIGHT))
                .testTag(FloraShellMusicGenreTags.SUBGENRES)
                .padding(horizontal = MusicGenreHorizontalPadding),
            contentAlignment = Alignment.CenterStart,
        ) {
            MusicGenreSubgenreRow()
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicGenreTags.EMPTY),
        ) {
            if (collections.isEmpty()) {
                MusicGenreEmptyHint(musicGenreEmptyMessageRes())
            } else {
                MusicGenreCollections(collections, bottomInset)
            }
        }
    }
}

/** Source `MusicFlowCard`: art, title/subtitle and the round play control. */
@Composable
private fun MusicGenreFlowCard() {
    val shape = RoundedCornerShape(MusicGenreFlowRadius)
    Row(
        modifier = Modifier
            .fillMaxSize()
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(MUSIC_GENRE_CARD_BORDER_ALPHA), shape)
            .padding(MusicGenreFlowPadding),
        horizontalArrangement = Arrangement.spacedBy(MusicGenreFlowGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(MusicGenreFlowArt)
                .clip(RoundedCornerShape(MusicGenreFlowArtRadius))
                .background(FloraChrome.Colors.WhiteTemplate),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.Sparkles,
                contentDescription = null,
                modifier = Modifier.size(MusicGenreFlowArtIcon),
                tint = FloraChrome.Colors.Bg,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = stringResource(R.string.flora_shell_music_genre_flow_title_rock),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = MusicGenreFlowTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_GENRE_FLOW_TITLE_TRACKING_SP.sp,
                lineHeight = MusicGenreFlowTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(MusicGenreFlowSubtitleGap))
            Text(
                text = stringResource(R.string.flora_shell_music_genre_flow_subtitle),
                color = FloraChrome.Colors.Gray,
                fontSize = MusicGenreFlowSubtitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_GENRE_FLOW_SUBTITLE_TRACKING_SP.sp,
                lineHeight = MusicGenreFlowSubtitleLine,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        MusicGenrePlayButton()
    }
}

@Composable
private fun MusicGenrePlayButton() {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(MusicGenreFlowPlay)
            .clip(CircleShape)
            .background(FloraChrome.Colors.WhiteTemplate)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = {},
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = FloraMusicIcons.Play,
            contentDescription = null,
            modifier = Modifier.size(MusicGenreFlowPlayIcon),
            tint = FloraChrome.Colors.Bg,
        )
    }
}

/** Source horizontal chip strip: outlined pills, press opacity 0.72, no underline. */
@Composable
private fun MusicGenreSubgenreRow() {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(MusicGenreChipHeight)
            .horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(MusicGenreChipGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        musicGenreFixtureSubgenres.forEach { subgenreRes ->
            MusicGenreChip(subgenreRes)
        }
    }
}

@Composable
private fun MusicGenreChip(labelRes: Int) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val shape = RoundedCornerShape(MusicGenreChipRadius)
    Box(
        modifier = Modifier
            .height(MusicGenreChipHeight)
            .clip(shape)
            .border(1.dp, FloraChrome.Colors.GreenDark, shape)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = {},
            )
            .padding(horizontal = MusicGenreChipPaddingHorizontal),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = stringResource(labelRes),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = MusicGenreChipTextSize,
            fontWeight = FontWeight.Light,
            letterSpacing = MUSIC_GENRE_CHIP_TRACKING_SP.sp,
            maxLines = 1,
        )
    }
}

/** Source `ScrollView` of collection `MusicTracksList` sections. */
@Composable
private fun MusicGenreCollections(
    collections: List<FloraMusicGenreCollection>,
    bottomInset: Dp,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = MusicGenreListTop, bottom = bottomInset),
        verticalArrangement = Arrangement.spacedBy(MusicGenreCollectionGap),
    ) {
        collections.forEach { collection ->
            item(key = collection.id) {
                MusicGenreCollectionSection(collection)
            }
        }
    }
}

@Composable
private fun MusicGenreCollectionSection(collection: FloraMusicGenreCollection) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Text(
            text = stringResource(collection.titleRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = MusicGenreHorizontalPadding),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = MusicGenreSectionTitleSize,
            fontWeight = FontWeight.Light,
            letterSpacing = MUSIC_GENRE_SECTION_TITLE_TRACKING_SP.sp,
        )
        Spacer(modifier = Modifier.height(MusicGenreSectionGap))
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(FloraChrome.Colors.Surface),
        ) {
            collection.tracks.forEachIndexed { index, track ->
                MusicGenreTrackRow(track)
                if (index < collection.tracks.lastIndex) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(1.dp)
                            .background(
                                FloraChrome.Colors.overlay(MUSIC_GENRE_TRACK_HAIRLINE_ALPHA),
                            ),
                    )
                }
            }
        }
    }
}

@Composable
private fun MusicGenreTrackRow(track: FloraMusicTrack) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = MusicGenreTrackMinHeight)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = {},
            )
            .padding(
                horizontal = MusicGenreTrackPaddingHorizontal,
                vertical = MusicGenreTrackPaddingVertical,
            ),
        horizontalArrangement = Arrangement.spacedBy(MusicGenreTrackGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(MusicGenreTrackCover)
                .clip(RoundedCornerShape(MusicGenreTrackCoverRadius))
                .background(FloraChrome.Colors.GreenDark),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.MusicNote,
                contentDescription = null,
                modifier = Modifier.size(MusicGenreTrackCoverIcon),
                tint = FloraChrome.Colors.WhiteTemplate,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = stringResource(track.titleRes),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = MusicGenreTrackTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_GENRE_TRACK_TITLE_TRACKING_SP.sp,
                lineHeight = MusicGenreTrackTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(MusicGenreTrackArtistGap))
            Text(
                text = stringResource(track.artistRes),
                color = FloraChrome.Colors.Gray,
                fontSize = MusicGenreTrackArtistSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_GENRE_TRACK_ARTIST_TRACKING_SP.sp,
                lineHeight = MusicGenreTrackArtistLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(
            text = musicDurationText(track.durationMs),
            modifier = Modifier.widthIn(min = MusicGenreTrackDurationMinWidth),
            color = FloraChrome.Colors.Gray,
            fontSize = MusicGenreTrackArtistSize,
            fontWeight = FontWeight.Light,
            textAlign = TextAlign.End,
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, horizontal 30, line 22. */
@Composable
private fun MusicGenreEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(
                top = MusicGenreEmptyTop,
                start = MusicGenreEmptyHorizontal,
                end = MusicGenreEmptyHorizontal,
            ),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier.fillMaxWidth(),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = MusicGenreEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
