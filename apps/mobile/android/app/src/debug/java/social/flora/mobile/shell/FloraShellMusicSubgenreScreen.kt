package social.flora.mobile.shell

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
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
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

/** One collection section of the subgenre page (`MusicTracksList` of `music_sections.tsx`). */
internal data class FloraMusicSubgenreCollection(
    val id: String,
    val titleRes: Int,
    val tracks: List<FloraMusicTrack>,
)

private val musicSubgenreMorningTrack = FloraMusicTrack(
    titleRes = R.string.flora_shell_music_subgenre_fixture_track_morning_title,
    artistRes = R.string.flora_shell_music_subgenre_fixture_track_morning_artist,
    durationMs = 192_000,
)

private val musicSubgenreTrackPool: List<FloraMusicTrack> =
    musicFixtureTracks + musicSubgenreMorningTrack

private fun musicSubgenreFixtureTrack(titleRes: Int): FloraMusicTrack =
    musicSubgenreTrackPool.first { it.titleRes == titleRes }

/** Fixture subgenre of `music_subgenre`; its title also feeds the detail header. */
internal val musicSubgenreFixtureTitleRes: Int = R.string.flora_shell_music_detail_subgenre_title

/** Fixture genre of the subgenre; its title is the detail header subtitle. */
internal val musicSubgenreFixtureGenreRes: Int = R.string.flora_shell_music_detail_subgenre_subtitle

/** Source `MusicFlowCard` title for the fixture subgenre: `${title}: поток`. */
internal val musicSubgenreFlowTitleRes: Int = R.string.flora_shell_music_subgenre_flow_title_punk

/** Source `MusicFlowCard` subtitle for `music_subgenre`. */
internal val musicSubgenreFlowSubtitleRes: Int = R.string.flora_shell_music_subgenre_flow_subtitle

/**
 * Two source-like collections with two tracks each: `Популярное в поджанре`
 * and `Новое`. The first three rows are the shared music-hub fixture; the
 * fourth row (`Утренний свет`) completes the second collection.
 */
internal val musicSubgenreFixtureCollections: List<FloraMusicSubgenreCollection> = listOf(
    FloraMusicSubgenreCollection(
        id = "popular",
        titleRes = R.string.flora_shell_music_subgenre_collection_popular,
        tracks = listOf(
            musicSubgenreFixtureTrack(R.string.flora_shell_music_fixture_track_night_title),
            musicSubgenreFixtureTrack(R.string.flora_shell_music_fixture_track_rain_title),
        ),
    ),
    FloraMusicSubgenreCollection(
        id = "new",
        titleRes = R.string.flora_shell_music_subgenre_collection_new,
        tracks = listOf(
            musicSubgenreFixtureTrack(R.string.flora_shell_music_fixture_track_north_title),
            musicSubgenreFixtureTrack(
                R.string.flora_shell_music_subgenre_fixture_track_morning_title,
            ),
        ),
    ),
)

/** All fixture tracks of the subgenre page in collection order (4 tracks). */
internal val musicSubgenreFixtureTracks: List<FloraMusicTrack> =
    musicSubgenreFixtureCollections.flatMap { it.tracks }

/** Source `MusicTracksList` empty text shown when the subgenre has no collections. */
internal fun musicSubgenreEmptyMessageRes(): Int = R.string.flora_shell_music_subgenre_empty

/** Empty branch of the collection viewport: no sections when the list is empty. */
internal fun musicSubgenreShowsEmpty(collections: List<FloraMusicSubgenreCollection>): Boolean =
    collections.isEmpty()

/** Declared boxes of `design/layout/mobile/music_subgenre.json`, in fine cells. */
internal object FloraShellMusicSubgenreGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val FLOW_TOP = 22
    const val FLOW_HEIGHT = 24
    const val FLOW_GAP = FLOW_TOP - CONTENT_TOP

    const val EMPTY_TOP = 48
    const val EMPTY_HEIGHT = 108
    const val EMPTY_GAP = EMPTY_TOP - (FLOW_TOP + FLOW_HEIGHT)
}

/** Box ids of `design/layout/mobile/music_subgenre.json` exposed as Compose test tags. */
internal object FloraShellMusicSubgenreTags {
    const val FLOW = "flow"
    const val EMPTY = "empty"
}

private val MusicSubgenreHorizontalPadding = 15.dp
private val MusicSubgenreFlowPadding = 15.dp
private val MusicSubgenreFlowRadius = 18.dp
private val MusicSubgenreFlowGap = 15.dp
private val MusicSubgenreFlowArt = 54.dp
private val MusicSubgenreFlowArtRadius = 18.dp
private val MusicSubgenreFlowArtIcon = 26.dp
private val MusicSubgenreFlowPlay = 44.dp
private val MusicSubgenreFlowPlayIcon = 20.dp
private val MusicSubgenreFlowTitleSize = 19.sp
private val MusicSubgenreFlowTitleLine = 24.sp
private val MusicSubgenreFlowSubtitleSize = 13.sp
private val MusicSubgenreFlowSubtitleLine = 18.sp
private val MusicSubgenreFlowSubtitleGap = 5.dp
private val MusicSubgenreListTop = 15.dp
private val MusicSubgenreListBottomGap = 15.dp
private val MusicSubgenreCollectionGap = 15.dp
private val MusicSubgenreSectionGap = 10.dp
private val MusicSubgenreSectionTitleSize = 18.sp
private val MusicSubgenreTrackMinHeight = 64.dp
private val MusicSubgenreTrackPaddingHorizontal = 15.dp
private val MusicSubgenreTrackPaddingVertical = 10.dp
private val MusicSubgenreTrackGap = 12.dp
private val MusicSubgenreTrackCover = 42.dp
private val MusicSubgenreTrackCoverRadius = 12.dp
private val MusicSubgenreTrackCoverIcon = 18.dp
private val MusicSubgenreTrackTitleSize = 15.sp
private val MusicSubgenreTrackTitleLine = 20.sp
private val MusicSubgenreTrackArtistSize = 12.sp
private val MusicSubgenreTrackArtistLine = 16.sp
private val MusicSubgenreTrackArtistGap = 2.dp
private val MusicSubgenreTrackDurationMinWidth = 38.dp
private val MusicSubgenreEmptyTop = 45.dp
private val MusicSubgenreEmptyHorizontal = 30.dp
private val MusicSubgenreEmptyLine = 22.sp
private const val MUSIC_SUBGENRE_SECTION_TITLE_TRACKING_SP = 0.54f
private const val MUSIC_SUBGENRE_FLOW_TITLE_TRACKING_SP = 0.57f
private const val MUSIC_SUBGENRE_FLOW_SUBTITLE_TRACKING_SP = 0.39f
private const val MUSIC_SUBGENRE_TRACK_TITLE_TRACKING_SP = 0.45f
private const val MUSIC_SUBGENRE_TRACK_ARTIST_TRACKING_SP = 0.36f
private const val MUSIC_SUBGENRE_CARD_BORDER_ALPHA = 0.08f
private const val MUSIC_SUBGENRE_TRACK_HAIRLINE_ALPHA = 0.06f

/** Secondary detail route has no tab bar, so only the navigation-bar inset clears the list. */
@Composable
private fun musicSubgenreListBottomInset(): Dp =
    MusicSubgenreListBottomGap +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `music_subgenre` detail surface (source:
 * `apps/mobile/app/(tabs)/music/genre/[genreId]/[subgenreId].tsx`,
 * `music_detail_layout.tsx`, `music_sections.tsx` and `music_track_row.tsx`).
 *
 * The source detail header (`Панк` / `Рок`) lives in the app chrome. The
 * shell has no music data plane: the screen renders the subgenre-flow card and
 * two fixture collections of two tracks each; an empty collection list falls
 * back to the source `Треков пока нет.` hint. Playback, subgenre navigation and
 * the load-error state are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/music_subgenre.json`: `top_bar` 0..17 is the chrome
 * host, `flow` 22..46 is the 120 dp flow card and `empty` 48..155 is the
 * collection viewport down to the frame end. Every box spans the full frame
 * width and carries its box id as a test tag, which is exposed to UIAutomator
 * as the resource id.
 */
@Composable
internal fun MusicSubgenreScreen(modifier: Modifier) {
    val boxes = FloraShellMusicSubgenreGrid
    val collections = musicSubgenreFixtureCollections
    val bottomInset = musicSubgenreListBottomInset()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.FLOW_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FLOW_HEIGHT))
                .testTag(FloraShellMusicSubgenreTags.FLOW)
                .padding(horizontal = MusicSubgenreHorizontalPadding),
        ) {
            MusicSubgenreFlowCard()
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicSubgenreTags.EMPTY),
        ) {
            if (musicSubgenreShowsEmpty(collections)) {
                MusicSubgenreEmptyHint(musicSubgenreEmptyMessageRes())
            } else {
                MusicSubgenreCollections(collections, bottomInset)
            }
        }
    }
}

/** Source `MusicFlowCard`: art, title/subtitle and the round play control. */
@Composable
private fun MusicSubgenreFlowCard() {
    val shape = RoundedCornerShape(MusicSubgenreFlowRadius)
    Row(
        modifier = Modifier
            .fillMaxSize()
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(MUSIC_SUBGENRE_CARD_BORDER_ALPHA), shape)
            .padding(MusicSubgenreFlowPadding),
        horizontalArrangement = Arrangement.spacedBy(MusicSubgenreFlowGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(MusicSubgenreFlowArt)
                .clip(RoundedCornerShape(MusicSubgenreFlowArtRadius))
                .background(FloraChrome.Colors.WhiteTemplate),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.Sparkles,
                contentDescription = null,
                modifier = Modifier.size(MusicSubgenreFlowArtIcon),
                tint = FloraChrome.Colors.Bg,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = stringResource(musicSubgenreFlowTitleRes),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = MusicSubgenreFlowTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_SUBGENRE_FLOW_TITLE_TRACKING_SP.sp,
                lineHeight = MusicSubgenreFlowTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(MusicSubgenreFlowSubtitleGap))
            Text(
                text = stringResource(musicSubgenreFlowSubtitleRes),
                color = FloraChrome.Colors.Gray,
                fontSize = MusicSubgenreFlowSubtitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_SUBGENRE_FLOW_SUBTITLE_TRACKING_SP.sp,
                lineHeight = MusicSubgenreFlowSubtitleLine,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        MusicSubgenrePlayButton()
    }
}

@Composable
private fun MusicSubgenrePlayButton() {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(MusicSubgenreFlowPlay)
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
            modifier = Modifier.size(MusicSubgenreFlowPlayIcon),
            tint = FloraChrome.Colors.Bg,
        )
    }
}

/** Source `ScrollView` of collection `MusicTracksList` sections. */
@Composable
private fun MusicSubgenreCollections(
    collections: List<FloraMusicSubgenreCollection>,
    bottomInset: Dp,
) {
    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(top = MusicSubgenreListTop, bottom = bottomInset),
        verticalArrangement = Arrangement.spacedBy(MusicSubgenreCollectionGap),
    ) {
        collections.forEach { collection ->
            item(key = collection.id) {
                MusicSubgenreCollectionSection(collection)
            }
        }
    }
}

@Composable
private fun MusicSubgenreCollectionSection(collection: FloraMusicSubgenreCollection) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Text(
            text = stringResource(collection.titleRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = MusicSubgenreHorizontalPadding),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = MusicSubgenreSectionTitleSize,
            fontWeight = FontWeight.Light,
            letterSpacing = MUSIC_SUBGENRE_SECTION_TITLE_TRACKING_SP.sp,
        )
        Spacer(modifier = Modifier.height(MusicSubgenreSectionGap))
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .background(FloraChrome.Colors.Surface),
        ) {
            collection.tracks.forEachIndexed { index, track ->
                MusicSubgenreTrackRow(track)
                if (index < collection.tracks.lastIndex) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(1.dp)
                            .background(
                                FloraChrome.Colors.overlay(MUSIC_SUBGENRE_TRACK_HAIRLINE_ALPHA),
                            ),
                    )
                }
            }
        }
    }
}

@Composable
private fun MusicSubgenreTrackRow(track: FloraMusicTrack) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = MusicSubgenreTrackMinHeight)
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
                horizontal = MusicSubgenreTrackPaddingHorizontal,
                vertical = MusicSubgenreTrackPaddingVertical,
            ),
        horizontalArrangement = Arrangement.spacedBy(MusicSubgenreTrackGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(MusicSubgenreTrackCover)
                .clip(RoundedCornerShape(MusicSubgenreTrackCoverRadius))
                .background(FloraChrome.Colors.GreenDark),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.MusicNote,
                contentDescription = null,
                modifier = Modifier.size(MusicSubgenreTrackCoverIcon),
                tint = FloraChrome.Colors.WhiteTemplate,
            )
        }
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = stringResource(track.titleRes),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = MusicSubgenreTrackTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_SUBGENRE_TRACK_TITLE_TRACKING_SP.sp,
                lineHeight = MusicSubgenreTrackTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(modifier = Modifier.height(MusicSubgenreTrackArtistGap))
            Text(
                text = stringResource(track.artistRes),
                color = FloraChrome.Colors.Gray,
                fontSize = MusicSubgenreTrackArtistSize,
                fontWeight = FontWeight.Light,
                letterSpacing = MUSIC_SUBGENRE_TRACK_ARTIST_TRACKING_SP.sp,
                lineHeight = MusicSubgenreTrackArtistLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Text(
            text = musicDurationText(track.durationMs),
            modifier = Modifier.widthIn(min = MusicSubgenreTrackDurationMinWidth),
            color = FloraChrome.Colors.Gray,
            fontSize = MusicSubgenreTrackArtistSize,
            fontWeight = FontWeight.Light,
            textAlign = TextAlign.End,
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, horizontal 30, line 22. */
@Composable
private fun MusicSubgenreEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(
                top = MusicSubgenreEmptyTop,
                start = MusicSubgenreEmptyHorizontal,
                end = MusicSubgenreEmptyHorizontal,
            ),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier.fillMaxWidth(),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = MusicSubgenreEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
