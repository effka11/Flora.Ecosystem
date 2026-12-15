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
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraChromeIcons
import social.flora.mobile.shell.chrome.FloraMusicIcons

/** Static fixture tracks of `music_artist` in source order; every row credits `Аврора`. */
internal val musicArtistFixtureTracks: List<FloraMusicTrack> = listOf(
    FloraMusicTrack(
        titleRes = R.string.flora_shell_music_artist_fixture_track_night,
        artistRes = R.string.flora_shell_music_artist_fixture_artist,
        durationMs = 225_000,
    ),
    FloraMusicTrack(
        titleRes = R.string.flora_shell_music_artist_fixture_track_rain,
        artistRes = R.string.flora_shell_music_artist_fixture_artist,
        durationMs = 241_000,
    ),
    FloraMusicTrack(
        titleRes = R.string.flora_shell_music_artist_fixture_track_north,
        artistRes = R.string.flora_shell_music_artist_fixture_artist,
        durationMs = 178_000,
    ),
)

/**
 * Source `MusicTracksList` empty state: an empty track list renders
 * `Треков пока нет.`; any track row wins over the empty text.
 */
internal fun musicArtistEmptyMessageRes(tracks: List<FloraMusicTrack>): Int? =
    if (tracks.isEmpty()) R.string.flora_shell_music_artist_empty else null

/** Source header and hero subtitle `${artist.tracksCount} треков` (no pluralization). */
internal fun musicArtistSubtitleText(count: Int): String = "$count треков"

/** Declared boxes of `design/layout/mobile/music_artist.json`, in fine cells. */
internal object FloraShellMusicArtistGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val HERO_TOP = 22
    const val HERO_HEIGHT = 24
    const val HERO_GAP = HERO_TOP - CONTENT_TOP

    const val HEADING_TOP = 48
    const val HEADING_HEIGHT = 7
    const val HEADING_GAP = HEADING_TOP - (HERO_TOP + HERO_HEIGHT)

    const val EMPTY_TOP = 55
    const val EMPTY_HEIGHT = 101
    const val EMPTY_GAP = EMPTY_TOP - (HEADING_TOP + HEADING_HEIGHT)
}

/** Box ids of `design/layout/mobile/music_artist.json` exposed as Compose test tags. */
internal object FloraShellMusicArtistTags {
    const val HERO = "hero"
    const val HEADING = "heading"
    const val EMPTY = "empty"
}

private val ArtistHorizontalInset = 15.dp
private val ArtistHeroRadius = 18.dp
private val ArtistHeroPaddingHorizontal = 15.dp

// The source card padding is 15 dp, which gives 122 dp around the 92 dp cover;
// the frozen hero box is 120 dp, so 13 dp keeps the cover inside.
private val ArtistHeroPaddingVertical = 13.dp
private val ArtistHeroGap = 15.dp
private val ArtistHeroCover = 92.dp
private val ArtistHeroCoverIcon = 34.dp
private val ArtistHeroMetaGap = 5.dp
private val ArtistHeroTitleSize = 20.sp
private val ArtistHeroTitleLine = 26.sp
private const val ARTIST_HERO_TITLE_TRACKING_SP = 0.6f
private val ArtistHeroSubtitleSize = 13.sp
private val ArtistHeroSubtitleLine = 18.sp
private const val ARTIST_HERO_SUBTITLE_TRACKING_SP = 0.39f
private val ArtistListenHeight = 36.dp
private val ArtistListenRadius = 999.dp
private val ArtistListenPaddingHorizontal = 15.dp
private val ArtistListenGap = 5.dp
private val ArtistListenIcon = 16.dp
private val ArtistListenTextSize = 15.sp
private const val ARTIST_HERO_BORDER_ALPHA = 0.08f
private val ArtistHeadingSize = 18.sp
private const val ARTIST_HEADING_TRACKING_SP = 0.54f
private val ArtistTrackMinHeight = 64.dp
private val ArtistTrackPaddingHorizontal = 15.dp
private val ArtistTrackPaddingVertical = 10.dp
private val ArtistTrackGap = 12.dp
private val ArtistTrackCover = 42.dp
private val ArtistTrackCoverRadius = 12.dp
private val ArtistTrackCoverIcon = 18.dp
private val ArtistTrackTitleLine = 20.sp
private val ArtistTrackArtistSize = 12.sp
private val ArtistTrackArtistLine = 16.sp
private val ArtistTrackArtistGap = 2.dp
private const val ARTIST_TRACK_TITLE_TRACKING_SP = 0.45f
private const val ARTIST_TRACK_ARTIST_TRACKING_SP = 0.36f
private val ArtistTrackDurationMinWidth = 38.dp
private const val ARTIST_TRACK_HAIRLINE_ALPHA = 0.06f
private val ArtistEmptyTop = 45.dp
private val ArtistEmptyHorizontal = 30.dp
private val ArtistEmptyLine = 22.sp
private val ArtistListBottomPadding = 15.dp

/**
 * Debug `music_artist` detail surface (source:
 * `apps/mobile/app/(tabs)/music/artist/[artistUuid].tsx`,
 * `components/music/music_detail_layout.tsx`,
 * `components/music/music_sections.tsx` and
 * `components/music/music_track_row.tsx`).
 *
 * The detail header is rendered by the app chrome. The debug shell has no
 * music data plane, so three static fixture rows stand in for the artist
 * tracks, the hero card mirrors the source artist card and the play pill stays
 * inert. Playback, the load-error state and the real track API are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/music_artist.json`: `top_bar` 0..17 is the chrome host,
 * `hero` 22..45 and `heading` 48..54 are full-width boxes whose 15 dp side
 * padding sits inside the tagged box, and `empty` 55..155 is the track-list
 * viewport down to the frame end. Box ids double as test tags, which are
 * exposed to UIAutomator as resource ids.
 */
@Composable
internal fun MusicArtistScreen(modifier: Modifier) {
    val boxes = FloraShellMusicArtistGrid
    val tracks = musicArtistFixtureTracks
    val emptyMessageRes = musicArtistEmptyMessageRes(tracks)
    val bottomInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HERO_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HERO_HEIGHT))
                .testTag(FloraShellMusicArtistTags.HERO)
                .padding(horizontal = ArtistHorizontalInset),
        ) {
            MusicArtistHero()
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADING_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADING_HEIGHT))
                .testTag(FloraShellMusicArtistTags.HEADING)
                .padding(horizontal = ArtistHorizontalInset),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_music_artist_tracks),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = ArtistHeadingSize,
                fontWeight = FontWeight.Light,
                letterSpacing = ARTIST_HEADING_TRACKING_SP.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicArtistTags.EMPTY),
        ) {
            if (emptyMessageRes != null) {
                MusicArtistEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = bottomInset + ArtistListBottomPadding),
                ) {
                    items(
                        items = tracks,
                        key = { track -> track.titleRes },
                    ) { track ->
                        MusicArtistTrackRow(track)
                    }
                }
            }
        }
    }
}

/** Source hero card: surface, 18 dp radius, 1 dp overlay border, cover and meta. */
@Composable
private fun MusicArtistHero() {
    val shape = RoundedCornerShape(ArtistHeroRadius)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .fillMaxHeight()
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(ARTIST_HERO_BORDER_ALPHA), shape)
            .padding(
                horizontal = ArtistHeroPaddingHorizontal,
                vertical = ArtistHeroPaddingVertical,
            ),
        horizontalArrangement = Arrangement.spacedBy(ArtistHeroGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(ArtistHeroCover)
                .clip(CircleShape)
                .background(FloraChrome.Colors.WhiteTemplate),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraChromeIcons.Profile,
                contentDescription = null,
                modifier = Modifier.size(ArtistHeroCoverIcon),
                tint = FloraChrome.Colors.Bg,
            )
        }
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(ArtistHeroMetaGap),
        ) {
            Text(
                text = stringResource(R.string.flora_shell_music_artist_fixture_artist),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = ArtistHeroTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = ARTIST_HERO_TITLE_TRACKING_SP.sp,
                lineHeight = ArtistHeroTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = musicArtistSubtitleText(musicArtistFixtureTracks.size),
                color = FloraChrome.Colors.Gray,
                fontSize = ArtistHeroSubtitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = ARTIST_HERO_SUBTITLE_TRACKING_SP.sp,
                lineHeight = ArtistHeroSubtitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            MusicArtistListenPill()
        }
    }
}

/** Source play-all pill: accent pill, play glyph and `Слушать`, inert in the shell. */
@Composable
private fun MusicArtistListenPill() {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .height(ArtistListenHeight)
            .clip(RoundedCornerShape(ArtistListenRadius))
            .background(FloraChrome.Colors.WhiteTemplate)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = {},
            )
            .padding(horizontal = ArtistListenPaddingHorizontal),
        horizontalArrangement = Arrangement.spacedBy(ArtistListenGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = FloraMusicIcons.Play,
            contentDescription = null,
            modifier = Modifier.size(ArtistListenIcon),
            tint = FloraChrome.Colors.Bg,
        )
        Text(
            text = stringResource(R.string.flora_shell_music_artist_listen),
            color = FloraChrome.Colors.Bg,
            fontSize = ArtistListenTextSize,
            fontWeight = FontWeight.Normal,
        )
    }
}

/** Source `MusicTrackRow`: 64 dp row with 42 dp cover, title/artist meta and duration. */
@Composable
private fun MusicArtistTrackRow(track: FloraMusicTrack) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(FloraChrome.Colors.Surface),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = ArtistTrackMinHeight)
                .graphicsLayer {
                    alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
                }
                .clickable(
                    interactionSource = interactionSource,
                    indication = null,
                    onClick = {},
                )
                .padding(
                    horizontal = ArtistTrackPaddingHorizontal,
                    vertical = ArtistTrackPaddingVertical,
                ),
            horizontalArrangement = Arrangement.spacedBy(ArtistTrackGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(ArtistTrackCover)
                    .clip(RoundedCornerShape(ArtistTrackCoverRadius))
                    .background(FloraChrome.Colors.GreenDark),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = FloraMusicIcons.MusicNote,
                    contentDescription = null,
                    modifier = Modifier.size(ArtistTrackCoverIcon),
                    tint = FloraChrome.Colors.WhiteTemplate,
                )
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = stringResource(track.titleRes),
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = ARTIST_TRACK_TITLE_TRACKING_SP.sp,
                    lineHeight = ArtistTrackTitleLine,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(modifier = Modifier.height(ArtistTrackArtistGap))
                Text(
                    text = stringResource(track.artistRes),
                    color = FloraChrome.Colors.Gray,
                    fontSize = ArtistTrackArtistSize,
                    fontWeight = FontWeight.Light,
                    letterSpacing = ARTIST_TRACK_ARTIST_TRACKING_SP.sp,
                    lineHeight = ArtistTrackArtistLine,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = musicDurationText(track.durationMs),
                modifier = Modifier.widthIn(min = ArtistTrackDurationMinWidth),
                color = FloraChrome.Colors.Gray,
                fontSize = ArtistTrackArtistSize,
                fontWeight = FontWeight.Light,
                textAlign = TextAlign.End,
                maxLines = 1,
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(FloraChrome.Colors.overlay(ARTIST_TRACK_HAIRLINE_ALPHA)),
        )
    }
}

/** Source `emptyHint`: gray 15/300/0.45, centered, `marginTop 45`, horizontal 30. */
@Composable
private fun MusicArtistEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = ArtistEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ArtistEmptyHorizontal),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = ArtistEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
