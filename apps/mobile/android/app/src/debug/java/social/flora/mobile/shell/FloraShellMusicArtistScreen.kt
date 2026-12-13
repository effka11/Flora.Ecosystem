package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.mobile.R

/** Declared boxes of `design/layout/mobile/music_artist.json`, in fine cells. */
internal object FloraShellMusicArtistGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val HERO_TOP = 22
    const val HERO_HEIGHT = 28
    const val HERO_GAP = HERO_TOP - CONTENT_TOP

    const val HEADING_TOP = 53
    const val HEADING_HEIGHT = 12
    const val HEADING_GAP = HEADING_TOP - (HERO_TOP + HERO_HEIGHT)

    const val EMPTY_TOP = 68
    const val EMPTY_HEIGHT = 24
    const val EMPTY_GAP = EMPTY_TOP - (HEADING_TOP + HEADING_HEIGHT)
}

/** Box ids of `design/layout/mobile/music_artist.json` exposed as Compose test tags. */
internal object FloraShellMusicArtistTags {
    const val HERO = "hero"
    const val HEADING = "heading"
    const val EMPTY = "empty"
}

/**
 * Source play-all `Pressable` state (`disabled = tracks.length === 0`): the
 * debug shell has no track data plane, so the control stays disabled.
 */
internal const val MUSIC_ARTIST_LISTEN_ENABLED = false

/**
 * Debug `music_artist` detail surface (source:
 * `apps/mobile/app/(tabs)/music/artist/[artistUuid].tsx`).
 *
 * The debug shell has no music data plane, so the source title fallback
 * `Исполнитель` is the top bar and hero title, the play-all control is disabled
 * as the source disables it for an empty track list, and the source tracks
 * empty text is the honest content. Track rows, playback and the load-error
 * state are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/music_artist.json`: every box is a whole number of fine
 * cells and carries its box id as a test tag, which is exposed to UIAutomator
 * as the resource id.
 */
@Composable
internal fun MusicArtistScreen(modifier: Modifier) {
    val boxes = FloraShellMusicArtistGrid

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HERO_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HERO_HEIGHT))
                .testTag(FloraShellMusicArtistTags.HERO)
                .border(
                    width = 1.dp,
                    color = MaterialTheme.colorScheme.outline,
                    shape = RoundedCornerShape(FloraShellGrid.cells(2)),
                )
                .padding(horizontal = FloraShellGrid.cells(3)),
            contentAlignment = Alignment.CenterStart,
        ) {
            Row(
                horizontalArrangement = Arrangement.spacedBy(FloraShellGrid.cells(3)),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .size(FloraShellGrid.cells(18))
                        .clip(CircleShape)
                        .background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.12f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        imageVector = Icons.Filled.Person,
                        contentDescription = null,
                        modifier = Modifier.size(FloraShellGrid.cells(7)),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }

                Column {
                    Text(
                        text = stringResource(R.string.flora_shell_music_artist_bar_title),
                        style = MaterialTheme.typography.titleLarge,
                    )
                    Spacer(modifier = Modifier.height(FloraShellGrid.cells(2)))
                    OutlinedButton(
                        onClick = {},
                        enabled = MUSIC_ARTIST_LISTEN_ENABLED,
                    ) {
                        Text(stringResource(R.string.flora_shell_music_artist_listen))
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADING_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADING_HEIGHT))
                .testTag(FloraShellMusicArtistTags.HEADING),
            contentAlignment = Alignment.TopStart,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_music_artist_tracks),
                style = MaterialTheme.typography.titleMedium,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicArtistTags.EMPTY),
            contentAlignment = Alignment.TopCenter,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_music_artist_empty),
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = FloraShellGrid.cells(2)),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.secondary,
                textAlign = TextAlign.Center,
            )
        }
    }
}
