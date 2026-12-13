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
import social.flora.mobile.R

/** Tabs of the `communities` surface, in `COMMUNITY_TABS` order. */
internal enum class FloraCommunityTab(val labelRes: Int) {
    Recommended(R.string.flora_shell_communities_tab_recommended),
    Subscriptions(R.string.flora_shell_communities_tab_subscriptions),
}

/** Source `hasSearch = search.trim().length > 0`. */
internal fun communitiesHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/**
 * Source `emptyMessage(activeTab, hasSearch)`: a non-empty search wins over the
 * selected tab; otherwise the tab picks its own empty text.
 */
internal fun communitiesEmptyMessageRes(
    tab: FloraCommunityTab,
    hasSearch: Boolean,
): Int = when {
    hasSearch -> R.string.flora_shell_communities_empty_search
    tab == FloraCommunityTab.Subscriptions ->
        R.string.flora_shell_communities_empty_subscriptions
    else -> R.string.flora_shell_communities_empty_recommended
}

/** Declared boxes of `design/layout/mobile/communities.json`, in fine cells. */
internal object FloraShellCommunitiesGrid {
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

/**
 * Debug `communities` surface (source:
 * `apps/mobile/app/(tabs)/communities/index.tsx`).
 *
 * The debug shell has no communities data plane, so the source empty state of
 * the selected tab is the honest content; local search text switches every tab
 * to the source search-empty text. Rows, create and join actions are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/communities.json`: every box is a whole number of fine
 * cells and carries its box id as a test tag, which is exposed to UIAutomator
 * as the resource id.
 */
@Composable
internal fun CommunitiesScreen(modifier: Modifier) {
    val boxes = FloraShellCommunitiesGrid
    var selectedIndex by rememberSaveable { mutableIntStateOf(0) }
    var search by rememberSaveable { mutableStateOf("") }
    val tab = FloraCommunityTab.entries[selectedIndex]
    val emptyMessageRes = communitiesEmptyMessageRes(tab, communitiesHasSearch(search))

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
                .testTag("search"),
            placeholder = {
                Text(stringResource(R.string.flora_shell_communities_search_placeholder))
            },
            singleLine = true,
        )

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TABS_GAP)))

        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TABS_HEIGHT))
                .testTag("tabs"),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraCommunityTab.entries.forEachIndexed { index, tab ->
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
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = if (isSelected) {
                            FontWeight.SemiBold
                        } else {
                            FontWeight.Normal
                        },
                        color = if (isSelected) {
                            MaterialTheme.colorScheme.onSurface
                        } else {
                            MaterialTheme.colorScheme.secondary
                        },
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                    )
                }
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag("empty"),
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
