package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraCommunitiesIcons
import social.flora.mobile.shell.chrome.floraAvatarInitials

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

/** Trailing membership control of a community row; `None` is the owner row. */
internal enum class FloraCommunityRowAction {
    None,
    Join,
    Leave,
}

/** One fixture row of the `communities` list. */
internal data class FloraCommunityRow(
    val nameRes: Int,
    val memberCount: Int,
    val action: FloraCommunityRowAction,
)

/** `Рекомендации` fixture: the owner row and two guest rows offering a join. */
internal val communitiesRecommendedFixture: List<FloraCommunityRow> = listOf(
    FloraCommunityRow(
        nameRes = R.string.flora_shell_communities_fixture_tishina,
        memberCount = 12,
        action = FloraCommunityRowAction.None,
    ),
    FloraCommunityRow(
        nameRes = R.string.flora_shell_communities_fixture_voskhod,
        memberCount = 100,
        action = FloraCommunityRowAction.Join,
    ),
    FloraCommunityRow(
        nameRes = R.string.flora_shell_communities_fixture_sad,
        memberCount = 7,
        action = FloraCommunityRowAction.Join,
    ),
)

/** `Подписки` fixture: the same communities as a member, offering a leave. */
internal val communitiesSubscriptionsFixture: List<FloraCommunityRow> = listOf(
    FloraCommunityRow(
        nameRes = R.string.flora_shell_communities_fixture_voskhod,
        memberCount = 100,
        action = FloraCommunityRowAction.Leave,
    ),
    FloraCommunityRow(
        nameRes = R.string.flora_shell_communities_fixture_sad,
        memberCount = 7,
        action = FloraCommunityRowAction.Leave,
    ),
)

/** Search corpus: both pane fixtures in source order, before deduplication. */
internal val allCommunityFixtureRows: List<FloraCommunityRow> =
    communitiesRecommendedFixture + communitiesSubscriptionsFixture

/**
 * Rows the surface renders, mirroring `rowActionsFor` and the search branch of
 * `apps/mobile/app/(tabs)/communities/index.tsx`, reduced to the fixture.
 *
 * A blank query keeps the selected pane fixture. A non-empty query searches the
 * union of both panes, deduplicated by name and matched case-insensitively
 * against the community name. The source search hits a remote endpoint; the
 * shell has no data plane, so the match runs locally over [allRows].
 */
internal fun communitiesVisibleRows(
    tab: FloraCommunityTab,
    allRows: List<FloraCommunityRow>,
    searchQuery: String,
    nameOf: (Int) -> String,
): List<FloraCommunityRow> {
    if (!communitiesHasSearch(searchQuery)) {
        return when (tab) {
            FloraCommunityTab.Recommended -> communitiesRecommendedFixture
            FloraCommunityTab.Subscriptions -> communitiesSubscriptionsFixture
        }
    }
    val query = searchQuery.trim().lowercase()
    return allRows
        .distinctBy { row -> row.nameRes }
        .filter { row -> nameOf(row.nameRes).lowercase().contains(query) }
}

/**
 * Russian noun form of `участник` for [count]: `1 участник`, `2 участника`,
 * `5 участников`, `11 участников`, `21 участник`.
 */
internal fun communitiesMembersWordRes(count: Int): Int {
    val mod100 = count % 100
    val mod10 = count % 10
    return when {
        mod100 in 11..14 -> R.string.flora_shell_communities_members_many
        mod10 == 1 -> R.string.flora_shell_communities_members_one
        mod10 in 2..4 -> R.string.flora_shell_communities_members_few
        else -> R.string.flora_shell_communities_members_many
    }
}

/** Declared boxes of `design/layout/mobile/communities.json`, in fine cells. */
internal object FloraShellCommunitiesGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val SEARCH_TOP = 18
    const val SEARCH_HEIGHT = 7
    const val SEARCH_GAP = SEARCH_TOP - CONTENT_TOP

    const val EMPTY_TOP = 25
    const val EMPTY_HEIGHT = 131
    const val EMPTY_GAP = EMPTY_TOP - (SEARCH_TOP + SEARCH_HEIGHT)
}

/** Box ids of `design/layout/mobile/communities.json` exposed as Compose test tags. */
internal object FloraShellCommunitiesTags {
    const val SEARCH = "search"
    const val EMPTY = "empty"
}

private val CommunitiesSearchInset = 15.dp
private val CommunitiesRowPadding = 15.dp
private val CommunitiesRowGap = 15.dp
private val CommunitiesRowTextGap = 5.dp
private val CommunitiesActionSize = 34.dp
private val CommunitiesActionRadius = 17.dp
private val CommunitiesActionIcon = 18.dp
private val CommunitiesNameLine = 20.sp
private val CommunitiesMembersLine = 20.sp
private val CommunitiesEmptyTop = 45.dp
private val CommunitiesEmptyHorizontal = 30.dp
private val CommunitiesEmptyLine = 22.sp
private const val COMMUNITIES_ROW_HAIRLINE_ALPHA = 0.06f
private const val COMMUNITIES_ACTION_FILL_ALPHA = 0.08f

/**
 * Debug `communities` surface (source:
 * `apps/mobile/app/(tabs)/communities/index.tsx`).
 *
 * The debug shell has no communities data plane: the two panes render source-like
 * fixture rows, the header search filters those rows locally by name, and the
 * source empty text of the selected pane (or of the search) stays the empty
 * state. The join/leave controls are inert, the pager is gone and the create
 * sheet is residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/communities.json`: `top_bar` 0..17 is the chrome host,
 * `search` 18..24 is the single 35 dp swap row (sub-tabs or search tags), and
 * `empty` 25..155 is the list viewport, so both content boxes span the full
 * frame width. Box ids double as test tags, which are exposed to UIAutomator as
 * resource ids.
 */
@Composable
internal fun CommunitiesScreen(modifier: Modifier, searchQuery: String = "") {
    val boxes = FloraShellCommunitiesGrid
    var selectedTabIndex by rememberSaveable { mutableIntStateOf(0) }
    var selectedSearchTagIndex by rememberSaveable { mutableIntStateOf(0) }
    val tab = FloraCommunityTab.entries[selectedTabIndex]
    val hasSearch = communitiesHasSearch(searchQuery)
    val fixtureNames = mapOf(
        R.string.flora_shell_communities_fixture_tishina to
            stringResource(R.string.flora_shell_communities_fixture_tishina),
        R.string.flora_shell_communities_fixture_voskhod to
            stringResource(R.string.flora_shell_communities_fixture_voskhod),
        R.string.flora_shell_communities_fixture_sad to
            stringResource(R.string.flora_shell_communities_fixture_sad),
    )
    val rows = communitiesVisibleRows(tab, allCommunityFixtureRows, searchQuery) { nameRes ->
        fixtureNames.getValue(nameRes)
    }
    val bottomInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellCommunitiesTags.SEARCH)
                .padding(horizontal = CommunitiesSearchInset),
        ) {
            if (hasSearch) {
                FloraChipStrip(
                    chips = listOf(
                        stringResource(R.string.flora_shell_communities_search_tag_general),
                        stringResource(R.string.flora_shell_communities_search_tag_exact),
                    ),
                    selectedIndex = selectedSearchTagIndex,
                    onSelect = { selectedSearchTagIndex = it },
                )
            } else {
                FloraChipStrip(
                    chips = FloraCommunityTab.entries.map { stringResource(it.labelRes) },
                    selectedIndex = selectedTabIndex,
                    onSelect = { selectedTabIndex = it },
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellCommunitiesTags.EMPTY),
        ) {
            if (rows.isEmpty()) {
                CommunitiesEmptyHint(communitiesEmptyMessageRes(tab, hasSearch))
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = bottomInset),
                ) {
                    items(
                        items = rows,
                        key = { row -> row.nameRes },
                    ) { row ->
                        CommunityRow(row = row, name = fixtureNames.getValue(row.nameRes))
                    }
                }
            }
        }
    }
}

/** Source row: avatar 45, name, member count and the trailing membership control. */
@Composable
private fun CommunityRow(row: FloraCommunityRow, name: String) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = CommunitiesRowPadding, vertical = CommunitiesRowPadding),
            horizontalArrangement = Arrangement.spacedBy(CommunitiesRowGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraAvatar(
                initials = floraAvatarInitials(name),
                size = FloraChrome.Metrics.AVATAR_DP.dp,
            )
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = name,
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = CommunitiesNameLine,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(modifier = Modifier.height(CommunitiesRowTextGap))
                Text(
                    text = "${row.memberCount} " +
                        stringResource(communitiesMembersWordRes(row.memberCount)),
                    color = FloraChrome.Colors.Gray,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = CommunitiesMembersLine,
                    maxLines = 1,
                )
            }
            if (row.action != FloraCommunityRowAction.None) {
                MembershipAction(action = row.action)
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.overlay(COMMUNITIES_ROW_HAIRLINE_ALPHA)),
        )
    }
}

/** Inert join/leave circle: taps do nothing while the shell has no data plane. */
@Composable
private fun MembershipAction(action: FloraCommunityRowAction) {
    val isJoin = action == FloraCommunityRowAction.Join
    val descriptionRes = if (isJoin) {
        R.string.flora_shell_community_subscribe
    } else {
        R.string.flora_shell_communities_leave
    }
    Box(
        modifier = Modifier
            .size(CommunitiesActionSize)
            .clip(RoundedCornerShape(CommunitiesActionRadius))
            .background(
                FloraChrome.Colors.overlay(COMMUNITIES_ACTION_FILL_ALPHA),
            )
            .clickable(
                interactionSource = null,
                indication = null,
                role = Role.Button,
                onClick = {},
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = if (isJoin) {
                FloraCommunitiesIcons.PersonAdd
            } else {
                FloraCommunitiesIcons.PersonRemove
            },
            contentDescription = stringResource(descriptionRes),
            modifier = Modifier.size(CommunitiesActionIcon),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, 30 dp side padding. */
@Composable
private fun CommunitiesEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = CommunitiesEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = CommunitiesEmptyHorizontal),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = CommunitiesEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
