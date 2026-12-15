package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellGrid
import social.flora.mobile.shell.FloraShellScreen

/** Title resource of the fixture music detail header; null outside the four detail screens. */
internal fun musicDetailTitleRes(screen: FloraShellScreen): Int? = when (screen) {
    FloraShellScreen.MusicArtist -> R.string.flora_shell_music_detail_artist_title
    FloraShellScreen.MusicPlaylist -> R.string.flora_shell_music_detail_playlist_title
    FloraShellScreen.MusicGenre -> R.string.flora_shell_music_detail_genre_title
    FloraShellScreen.MusicSubgenre -> R.string.flora_shell_music_detail_subgenre_title
    else -> null
}

/** Subtitle resource of the fixture music detail header; null outside the four detail screens. */
internal fun musicDetailSubtitleRes(screen: FloraShellScreen): Int? = when (screen) {
    FloraShellScreen.MusicArtist -> R.string.flora_shell_music_detail_artist_subtitle
    FloraShellScreen.MusicPlaylist -> R.string.flora_shell_music_detail_playlist_subtitle
    FloraShellScreen.MusicGenre -> R.string.flora_shell_music_detail_genre_subtitle
    FloraShellScreen.MusicSubgenre -> R.string.flora_shell_music_detail_subgenre_subtitle
    else -> null
}

/** The source playlist header renders the delete slot only when `canDelete` holds. */
internal fun musicDetailHasDeleteAction(screen: FloraShellScreen): Boolean =
    screen == FloraShellScreen.MusicPlaylist

/**
 * Source `MusicDetailLayout` header (`components/music/music_detail_layout.tsx`):
 * inside the 17-cell chrome host, the 38 dp back circle, the title/subtitle
 * column and the playlist-only delete slot form a 38 dp row with a 10 dp gap,
 * closed by a 1 dp `overlay(0.08)` divider at the host bottom edge. The status
 * bar inset on the device eats more than the nominal 15 dp, so the row uses a
 * compact 3 dp top/bottom padding and a 22/14 sp title/subtitle pair to fit the
 * whole title block inside the frozen 85 dp host without clipping.
 *
 * The debug shell has no music data plane, so the titles/subtitles are the
 * source-like fixtures pinned in `strings_wave187_music_detail.xml`; the back
 * action returns to the previous shell screen and the delete slot is inert.
 */
@Composable
internal fun FloraDetailHeader(
    screen: FloraShellScreen,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val titleRes = musicDetailTitleRes(screen)
    val subtitleRes = musicDetailSubtitleRes(screen)
    val title = if (titleRes != null) stringResource(titleRes) else ""
    val subtitle = if (subtitleRes != null) stringResource(subtitleRes) else null

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(FloraShellGrid.cells(FloraShellGrid.TOP_BAR_HEIGHT))
            .background(FloraChrome.Colors.Bg),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .statusBarsPadding()
                .padding(start = 15.dp, end = 15.dp, top = 3.dp, bottom = 3.dp)
                .height(38.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            DetailIconButton(
                icon = FloraDetailIcons.Back,
                contentDescription = stringResource(R.string.flora_shell_music_detail_back),
                iconSize = FloraChrome.Metrics.ICON_DP.dp,
                tint = FloraChrome.Colors.WhiteTemplate,
                onClick = onBack,
                modifier = Modifier.border(
                    width = 1.dp,
                    color = FloraChrome.Colors.GreenDark,
                    shape = CircleShape,
                ),
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = 19.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = 0.57.sp,
                    lineHeight = 22.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (subtitle != null) {
                    Text(
                        text = subtitle,
                        modifier = Modifier.padding(top = 1.dp),
                        color = FloraChrome.Colors.Gray,
                        fontSize = 12.sp,
                        fontWeight = FontWeight.Normal,
                        lineHeight = 14.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (musicDetailHasDeleteAction(screen)) {
                DetailIconButton(
                    icon = FloraDetailIcons.Trash,
                    contentDescription = stringResource(R.string.flora_shell_music_detail_delete),
                    iconSize = 18.dp,
                    tint = FloraChrome.Colors.Gray,
                    onClick = {},
                )
            }
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.overlay(0.08f)),
        )
    }
}

@Composable
private fun DetailIconButton(
    icon: ImageVector,
    contentDescription: String,
    iconSize: Dp,
    tint: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(38.dp)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .then(modifier)
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            modifier = Modifier.size(iconSize),
            tint = tint,
        )
    }
}
