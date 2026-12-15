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

/** One fixture playlist detail of the `music_playlist` surface. */
internal data class FloraMusicPlaylistDetail(
    val titleRes: Int,
    val trackCount: Int,
    val tracks: List<FloraMusicTrack>,
)

/**
 * Static fixture of `apps/mobile/app/(tabs)/music/playlist/[playlistId].tsx`:
 * the `playlist-favorites` playlist (`Избранное`, one track). The debug shell
 * has no music data plane, so the detail renders this fixture without API calls.
 */
internal val musicPlaylistFixture: FloraMusicPlaylistDetail = FloraMusicPlaylistDetail(
    titleRes = R.string.flora_shell_music_fixture_playlist_favorites,
    trackCount = 1,
    tracks = listOf(
        FloraMusicTrack(
            titleRes = R.string.flora_shell_music_fixture_track_night_title,
            artistRes = R.string.flora_shell_music_fixture_track_night_artist,
            durationMs = 225_000,
        ),
    ),
)

/** Source subtitle literal: `${playlist.trackCount} треков`, without pluralization. */
internal fun musicPlaylistSubtitle(count: Int): String = "$count треков"

/**
 * Source `MusicTracksList` empty branch: an empty track list shows the source
 * `Треков пока нет.` hint; a non-empty list renders the rows.
 */
internal fun musicPlaylistEmptyMessageRes(tracks: List<FloraMusicTrack>): Int? =
    if (tracks.isEmpty()) FloraShellMusicPlaylistStrings.EMPTY else null

/** Declared boxes of `design/layout/mobile/music_playlist.json`, in fine cells. */
internal object FloraShellMusicPlaylistGrid {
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

/** Box ids of `design/layout/mobile/music_playlist.json` exposed as Compose test tags. */
internal object FloraShellMusicPlaylistTags {
    const val HERO = "hero"
    const val HEADING = "heading"
    const val EMPTY = "empty"
}

/** Visible strings of the `music_playlist` surface; the dark header is chrome. */
internal object FloraShellMusicPlaylistStrings {
    val TITLE = R.string.flora_shell_music_fixture_playlist_favorites
    val SUBTITLE = R.string.flora_shell_music_playlist_hero_subtitle
    val LISTEN = R.string.flora_shell_music_playlist_listen
    val TRACKS = R.string.flora_shell_music_playlist_tracks
    val EMPTY = R.string.flora_shell_music_playlist_empty
    val TRACK_TITLE = R.string.flora_shell_music_fixture_track_night_title
    val TRACK_ARTIST = R.string.flora_shell_music_fixture_track_night_artist
}

private val PlaylistInset = 15.dp
private val PlaylistHeroRadius = 18.dp
private val PlaylistHeroPaddingHorizontal = 15.dp
private val PlaylistHeroPaddingVertical = 13.dp
private val PlaylistHeroGap = 15.dp
private val PlaylistCover = 92.dp
private val PlaylistCoverRadius = 20.dp
private val PlaylistCoverIcon = 34.dp
private val PlaylistHeroTitleLine = 26.sp
private val PlaylistHeroSubtitleLine = 18.sp
private val PlaylistHeroMetaGap = 5.dp
private val PlaylistHeroTitleSize = 20.sp
private val PlaylistHeroSubtitleSize = 13.sp
private const val PLAYLIST_HERO_TITLE_TRACKING_SP = 0.6f
private const val PLAYLIST_HERO_SUBTITLE_TRACKING_SP = 0.39f
private const val PLAYLIST_CARD_BORDER_ALPHA = 0.08f
private val PlaylistListenHeight = 36.dp
private val PlaylistListenRadius = 999.dp
private val PlaylistListenPaddingHorizontal = 15.dp
private val PlaylistListenGap = 5.dp
private val PlaylistListenIcon = 16.dp
private val PlaylistListenTextSize = 15.sp
private val PlaylistHeadingSize = 18.sp
private const val PLAYLIST_HEADING_TRACKING_SP = 0.54f
private val PlaylistEmptyTop = 45.dp
private val PlaylistEmptyHorizontal = 30.dp
private val PlaylistEmptyLine = 22.sp
private val PlaylistTrackMinHeight = 64.dp
private val PlaylistTrackPaddingHorizontal = 15.dp
private val PlaylistTrackPaddingVertical = 10.dp
private val PlaylistTrackGap = 12.dp
private val PlaylistTrackCover = 42.dp
private val PlaylistTrackCoverRadius = 12.dp
private val PlaylistTrackCoverIcon = 18.dp
private val PlaylistTrackTitleLine = 20.sp
private val PlaylistTrackArtistLine = 16.sp
private val PlaylistTrackArtistGap = 2.dp
private val PlaylistTrackTitleSize = 15.sp
private val PlaylistTrackArtistSize = 12.sp
private val PlaylistTrackDurationMinWidth = 38.dp
private const val PLAYLIST_TRACK_TITLE_TRACKING_SP = 0.45f
private const val PLAYLIST_TRACK_ARTIST_TRACKING_SP = 0.36f
private const val PLAYLIST_HAIRLINE_ALPHA = 0.06f
private val PlaylistListBottomGap = 15.dp

/**
 * The detail surface is a secondary route without the tab bar, so the list
 * only clears the navigation-bar inset plus the source 15 dp bottom gap.
 */
@Composable
private fun musicPlaylistListBottomInset(): Dp =
    PlaylistListBottomGap +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `music_playlist` detail surface (source:
 * `apps/mobile/app/(tabs)/music/playlist/[playlistId].tsx`,
 * `components/music/music_detail_layout.tsx`, `music_sections.tsx` and
 * `music_track_row.tsx`).
 *
 * The dark back header with the playlist title, count and inert delete action
 * lives in the app chrome (`FloraDetailHeader`). The shell has no music data
 * plane, so the screen renders the static `Избранное` fixture: hero card with
 * the source cover square, title, count and inert `Слушать` pill, the `Треки`
 * heading and one fixture track row (or the source `Треков пока нет.` hint for
 * an empty track list). Playback, deletion, likes and downloads are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/music_playlist.json`: every box spans the full frame
 * width and carries its box id as a test tag (exposed to UIAutomator as the
 * resource id) before its 15 dp content padding; `empty` is the track-list
 * viewport down to the frame end.
 */
@Composable
internal fun MusicPlaylistScreen(modifier: Modifier) {
    val boxes = FloraShellMusicPlaylistGrid
    val playlist = musicPlaylistFixture
    val emptyMessageRes = musicPlaylistEmptyMessageRes(playlist.tracks)
    val bottomInset = musicPlaylistListBottomInset()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HERO_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HERO_HEIGHT))
                .testTag(FloraShellMusicPlaylistTags.HERO)
                .padding(horizontal = PlaylistInset),
        ) {
            MusicPlaylistHeroCard(playlist)
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADING_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADING_HEIGHT))
                .testTag(FloraShellMusicPlaylistTags.HEADING)
                .padding(horizontal = PlaylistInset),
            contentAlignment = Alignment.CenterStart,
        ) {
            Text(
                text = stringResource(FloraShellMusicPlaylistStrings.TRACKS),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = PlaylistHeadingSize,
                fontWeight = FontWeight.Light,
                letterSpacing = PLAYLIST_HEADING_TRACKING_SP.sp,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicPlaylistTags.EMPTY),
        ) {
            if (emptyMessageRes != null) {
                MusicPlaylistEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = bottomInset),
                ) {
                    items(
                        items = playlist.tracks,
                        key = { track -> "${track.titleRes}:${track.artistRes}" },
                    ) { track ->
                        MusicPlaylistTrackRow(track)
                    }
                }
            }
        }
    }
}

/** Source `styles.hero`: surface card, border `overlay(0.08)`, cover 92 + meta column. */
@Composable
private fun MusicPlaylistHeroCard(playlist: FloraMusicPlaylistDetail) {
    val shape = RoundedCornerShape(PlaylistHeroRadius)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .fillMaxHeight()
            .clip(shape)
            .background(FloraChrome.Colors.Surface)
            .border(1.dp, FloraChrome.Colors.overlay(PLAYLIST_CARD_BORDER_ALPHA), shape)
            .padding(
                horizontal = PlaylistHeroPaddingHorizontal,
                vertical = PlaylistHeroPaddingVertical,
            ),
        horizontalArrangement = Arrangement.spacedBy(PlaylistHeroGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(PlaylistCover)
                .clip(RoundedCornerShape(PlaylistCoverRadius))
                .background(FloraChrome.Colors.GreenDark),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = FloraMusicIcons.MusicNote,
                contentDescription = null,
                modifier = Modifier.size(PlaylistCoverIcon),
                tint = FloraChrome.Colors.WhiteTemplate,
            )
        }
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(PlaylistHeroMetaGap),
        ) {
            Text(
                text = stringResource(playlist.titleRes),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = PlaylistHeroTitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = PLAYLIST_HERO_TITLE_TRACKING_SP.sp,
                lineHeight = PlaylistHeroTitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = stringResource(
                    FloraShellMusicPlaylistStrings.SUBTITLE,
                    playlist.trackCount,
                ),
                color = FloraChrome.Colors.Gray,
                fontSize = PlaylistHeroSubtitleSize,
                fontWeight = FontWeight.Light,
                letterSpacing = PLAYLIST_HERO_SUBTITLE_TRACKING_SP.sp,
                lineHeight = PlaylistHeroSubtitleLine,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            MusicPlaylistListenPill()
        }
    }
}

/** Source play-all pill: inert in the debug shell, press alpha 0.72. */
@Composable
private fun MusicPlaylistListenPill() {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .height(PlaylistListenHeight)
            .clip(RoundedCornerShape(PlaylistListenRadius))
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
            .padding(horizontal = PlaylistListenPaddingHorizontal),
        horizontalArrangement = Arrangement.spacedBy(PlaylistListenGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = FloraMusicIcons.Play,
            contentDescription = null,
            modifier = Modifier.size(PlaylistListenIcon),
            tint = FloraChrome.Colors.Bg,
        )
        Text(
            text = stringResource(FloraShellMusicPlaylistStrings.LISTEN),
            color = FloraChrome.Colors.Bg,
            fontSize = PlaylistListenTextSize,
            fontWeight = FontWeight.Normal,
        )
    }
}

/** Source `styles.emptyHint`: gray, centered, top 45, horizontal 30, line 22. */
@Composable
private fun MusicPlaylistEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(
                top = PlaylistEmptyTop,
                start = PlaylistEmptyHorizontal,
                end = PlaylistEmptyHorizontal,
            ),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier.fillMaxWidth(),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = PlaylistEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * Source `MusicTrackRow`: inert row with the 42 dp cover, title/artist lines,
 * trailing duration and the bottom hairline.
 */
@Composable
private fun MusicPlaylistTrackRow(track: FloraMusicTrack) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .defaultMinSize(minHeight = PlaylistTrackMinHeight)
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
                    horizontal = PlaylistTrackPaddingHorizontal,
                    vertical = PlaylistTrackPaddingVertical,
                ),
            horizontalArrangement = Arrangement.spacedBy(PlaylistTrackGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(PlaylistTrackCover)
                    .clip(RoundedCornerShape(PlaylistTrackCoverRadius))
                    .background(FloraChrome.Colors.GreenDark),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = FloraMusicIcons.MusicNote,
                    contentDescription = null,
                    modifier = Modifier.size(PlaylistTrackCoverIcon),
                    tint = FloraChrome.Colors.WhiteTemplate,
                )
            }
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = stringResource(track.titleRes),
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = PlaylistTrackTitleSize,
                    fontWeight = FontWeight.Light,
                    letterSpacing = PLAYLIST_TRACK_TITLE_TRACKING_SP.sp,
                    lineHeight = PlaylistTrackTitleLine,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(modifier = Modifier.height(PlaylistTrackArtistGap))
                Text(
                    text = stringResource(track.artistRes),
                    color = FloraChrome.Colors.Gray,
                    fontSize = PlaylistTrackArtistSize,
                    fontWeight = FontWeight.Light,
                    letterSpacing = PLAYLIST_TRACK_ARTIST_TRACKING_SP.sp,
                    lineHeight = PlaylistTrackArtistLine,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                text = musicDurationText(track.durationMs),
                modifier = Modifier.widthIn(min = PlaylistTrackDurationMinWidth),
                color = FloraChrome.Colors.Gray,
                fontSize = PlaylistTrackArtistSize,
                fontWeight = FontWeight.Light,
                textAlign = TextAlign.End,
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(FloraChrome.Colors.overlay(PLAYLIST_HAIRLINE_ALPHA)),
        )
    }
}
