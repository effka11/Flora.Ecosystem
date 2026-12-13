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

/** Tabs of the `feed` surface, in the `FeedKind` order of `feed_post_list.tsx`. */
internal enum class FloraFeedTab(val labelRes: Int) {
    Recommendations(R.string.flora_shell_feed_tab_recommendations),
    Subscriptions(R.string.flora_shell_feed_tab_subscriptions),
}

/** Source `hasSearch = search.trim().length > 0`. */
internal fun feedHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/** Selected tab of the tab row: the source `switchKind` maps each pane to its index. */
internal fun feedTabForIndex(index: Int): FloraFeedTab = FloraFeedTab.entries[index]

/**
 * Source `emptyHint` of `components/feed/feed_post_list.tsx`: a non-empty search
 * (`isListed`) wins over the selected tab; otherwise the tab picks its own empty
 * text.
 */
internal fun feedEmptyMessageRes(
    tab: FloraFeedTab,
    hasSearch: Boolean,
): Int = when {
    hasSearch -> R.string.flora_shell_feed_empty_search
    tab == FloraFeedTab.Subscriptions -> R.string.flora_shell_feed_empty_subscriptions
    else -> R.string.flora_shell_feed_empty_recommendations
}

/** Declared boxes of `design/layout/mobile/feed.json`, in fine cells. */
internal object FloraShellFeedGrid {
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

/** Box ids of `design/layout/mobile/feed.json` exposed as Compose test tags. */
internal object FloraShellFeedTags {
    const val SEARCH = "search"
    const val TABS = "tabs"
    const val EMPTY = "empty"
}

/**
 * Debug `feed` surface (source: `apps/mobile/app/(tabs)/feed/index.tsx` and
 * `apps/mobile/components/feed/feed_post_list.tsx`).
 *
 * The debug shell has no feed data plane, so the source `emptyHint` of the
 * selected `FeedKind` is the honest content; local search text switches every
 * tab to the source search-empty text. Post rows, the pager, pull-to-refresh and
 * the composer push are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/feed.json`:
 * every box is a whole number of fine cells and carries its box id as a test
 * tag, which is exposed to UIAutomator as the resource id. The two labels share
 * one 64-cell row, so they use the compact Material style at the same grid
 * geometry as the `people` surface.
 */
@Composable
internal fun FeedScreen(modifier: Modifier) {
    val boxes = FloraShellFeedGrid
    var selectedIndex by rememberSaveable { mutableIntStateOf(0) }
    var search by rememberSaveable { mutableStateOf("") }
    val tab = feedTabForIndex(selectedIndex)
    val emptyMessageRes = feedEmptyMessageRes(tab, feedHasSearch(search))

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
                .testTag(FloraShellFeedTags.SEARCH),
            placeholder = {
                Text(stringResource(R.string.flora_shell_feed_search_placeholder))
            },
            singleLine = true,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TABS_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TABS_HEIGHT))
                .testTag(FloraShellFeedTags.TABS),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraFeedTab.entries.forEachIndexed { index, tab ->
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
                .testTag(FloraShellFeedTags.EMPTY),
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
