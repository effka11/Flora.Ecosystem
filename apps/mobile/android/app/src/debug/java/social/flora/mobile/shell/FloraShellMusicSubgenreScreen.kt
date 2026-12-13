package social.flora.mobile.shell

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.mobile.R

/** Declared boxes of `design/layout/mobile/music_subgenre.json`, in fine cells. */
internal object FloraShellMusicSubgenreGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val FLOW_TOP = 22
    const val FLOW_HEIGHT = 24
    const val FLOW_GAP = FLOW_TOP - CONTENT_TOP

    const val EMPTY_TOP = 49
    const val EMPTY_HEIGHT = 24
    const val EMPTY_GAP = EMPTY_TOP - (FLOW_TOP + FLOW_HEIGHT)
}

/** Box ids of `design/layout/mobile/music_subgenre.json` exposed as Compose test tags. */
internal object FloraShellMusicSubgenreTags {
    const val FLOW = "flow"
    const val EMPTY = "empty"
}

/**
 * Debug `music_subgenre` detail surface (source:
 * `apps/mobile/app/(tabs)/music/genre/[genreId]/[subgenreId].tsx`).
 *
 * The debug shell has no music data plane, so the source title fallback
 * `Поджанр` is the top bar title and the subgenre-flow card is the honest
 * content; the source tracks empty text stands in for every collection list.
 * Subgenre collections and playback are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/music_subgenre.json`: every box is a whole number of
 * fine cells and carries its box id as a test tag, which is exposed to
 * UIAutomator as the resource id.
 */
@Composable
internal fun MusicSubgenreScreen(modifier: Modifier) {
    val boxes = FloraShellMusicSubgenreGrid

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.FLOW_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.FLOW_HEIGHT))
                .testTag(FloraShellMusicSubgenreTags.FLOW)
                .border(
                    width = 1.dp,
                    color = MaterialTheme.colorScheme.outline,
                    shape = RoundedCornerShape(FloraShellGrid.cells(2)),
                )
                .padding(horizontal = FloraShellGrid.cells(2)),
            contentAlignment = Alignment.CenterStart,
        ) {
            Column {
                Text(
                    text = stringResource(R.string.flora_shell_music_subgenre_flow_title),
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    text = stringResource(R.string.flora_shell_music_subgenre_flow_subtitle),
                    modifier = Modifier.padding(top = FloraShellGrid.cells(1)),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.secondary,
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicSubgenreTags.EMPTY),
            contentAlignment = Alignment.TopCenter,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_music_subgenre_empty),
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
