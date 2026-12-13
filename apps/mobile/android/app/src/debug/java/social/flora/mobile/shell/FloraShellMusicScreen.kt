package social.flora.mobile.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.selectable
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.sp
import social.flora.mobile.R

/** Tabs of the `music` surface, in the `MusicBrowseTab` order of `music_tab_bar.tsx`. */
internal enum class FloraMusicTab(val labelRes: Int) {
    Recommendations(R.string.flora_shell_music_tab_recommendations),
    MyMusic(R.string.flora_shell_music_tab_my),
}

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
    if (hasSearch) return R.string.flora_shell_music_empty_search
    return when (tab) {
        FloraMusicTab.Recommendations, FloraMusicTab.MyMusic ->
            R.string.flora_shell_music_empty_tracks
    }
}

/** Declared boxes of `design/layout/mobile/music.json`, in fine cells. */
internal object FloraShellMusicGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val SEARCH_TOP = 22
    const val SEARCH_HEIGHT = 15
    const val SEARCH_GAP = SEARCH_TOP - CONTENT_TOP

    const val TABS_TOP = 40
    const val TABS_HEIGHT = 12
    const val TABS_GAP = TABS_TOP - (SEARCH_TOP + SEARCH_HEIGHT)

    const val EMPTY_TOP = 55
    const val EMPTY_HEIGHT = 24
    const val EMPTY_GAP = EMPTY_TOP - (TABS_TOP + TABS_HEIGHT)
}

/** Box ids of `design/layout/mobile/music.json` exposed as Compose test tags. */
internal object FloraShellMusicTags {
    const val SEARCH = "search"
    const val TABS = "tabs"
    const val EMPTY = "empty"
}

/**
 * Debug `music` surface (source: `apps/mobile/app/(tabs)/music/index.tsx` and
 * `apps/mobile/components/music/music_sections.tsx`).
 *
 * The debug shell has no music data plane, so the source empty states are the
 * honest content; local search text switches every tab to the source
 * search-empty text. Track rows, playlists, the pager and the add-track modal
 * are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/music.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. The two labels share
 * one 64-cell row, so they use the compact Material style at the same grid
 * geometry as the `feed` and `people` surfaces.
 */
@Composable
internal fun MusicScreen(modifier: Modifier) {
    val boxes = FloraShellMusicGrid
    var selectedIndex by rememberSaveable { mutableIntStateOf(0) }
    var search by rememberSaveable { mutableStateOf("") }
    val tab = FloraMusicTab.entries[selectedIndex]
    val emptyMessageRes = musicEmptyMessageRes(tab, musicHasSearch(search))

    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        OutlinedTextField(
            value = search,
            onValueChange = { search = it },
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellMusicTags.SEARCH),
            placeholder = {
                Text(stringResource(R.string.flora_shell_music_search_placeholder))
            },
            singleLine = true,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TABS_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TABS_HEIGHT))
                .testTag(FloraShellMusicTags.TABS),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraMusicTab.entries.forEachIndexed { index, tab ->
                val isSelected = index == selectedIndex
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .selectable(
                            selected = isSelected,
                            role = Role.Tab,
                            onClick = { selectedIndex = index },
                        ),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = stringResource(tab.labelRes),
                        style = MaterialTheme.typography.labelSmall,
                        fontWeight = if (isSelected) {
                            FontWeight.SemiBold
                        } else {
                            FontWeight.Normal
                        },
                        letterSpacing = 0.sp,
                        color = if (isSelected) {
                            MaterialTheme.colorScheme.onSurface
                        } else {
                            MaterialTheme.colorScheme.secondary
                        },
                        textAlign = TextAlign.Center,
                        maxLines = 1,
                    )
                }
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMusicTags.EMPTY),
            contentAlignment = Alignment.TopCenter,
        ) {
            Text(
                text = stringResource(emptyMessageRes),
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
