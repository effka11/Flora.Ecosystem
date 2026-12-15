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
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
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
import java.util.Locale
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraCommunitiesIcons
import social.flora.mobile.shell.chrome.floraAvatarInitials

/** Tabs of the `people` surface, in `PEOPLE_TABS` order. */
internal enum class FloraPeopleTab(val labelRes: Int) {
    Recommended(R.string.flora_shell_people_tab_recommended),
    Friends(R.string.flora_shell_people_tab_friends),
    Followers(R.string.flora_shell_people_tab_followers),
    Following(R.string.flora_shell_people_tab_following),
}

/** Source `hasSearch = search.trim().length > 0`. */
internal fun peopleHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/**
 * Source `emptyMessage(activeTab, hasSearch)`: a non-empty search wins over the
 * selected tab; otherwise the tab picks its own empty text.
 */
internal fun peopleEmptyMessageRes(
    tab: FloraPeopleTab,
    hasSearch: Boolean,
): Int = when {
    hasSearch -> R.string.flora_shell_people_empty_search
    tab == FloraPeopleTab.Recommended -> R.string.flora_shell_people_empty_recommended
    tab == FloraPeopleTab.Friends -> R.string.flora_shell_people_empty_friends
    tab == FloraPeopleTab.Followers -> R.string.flora_shell_people_empty_followers
    else -> R.string.flora_shell_people_empty_following
}

/** One fixture row of the `people` list. */
internal data class FloraPerson(
    val displayNameRes: Int,
    val usernameRes: Int,
    val followerCount: Int,
    val following: Boolean,
    val online: Boolean,
)

private val auroraFixture = FloraPerson(
    displayNameRes = R.string.flora_shell_people_fixture_aurora,
    usernameRes = R.string.flora_shell_people_username_aurora,
    followerCount = 1234,
    following = false,
    online = true,
)

private val vetrovFixture = FloraPerson(
    displayNameRes = R.string.flora_shell_people_fixture_vetrov,
    usernameRes = R.string.flora_shell_people_username_vetrov,
    followerCount = 348,
    following = true,
    online = false,
)

private val miraFixture = FloraPerson(
    displayNameRes = R.string.flora_shell_people_fixture_mira,
    usernameRes = R.string.flora_shell_people_username_mira,
    followerCount = 87,
    following = false,
    online = false,
)

private val levFixture = FloraPerson(
    displayNameRes = R.string.flora_shell_people_fixture_lev,
    usernameRes = R.string.flora_shell_people_username_lev,
    followerCount = 12,
    following = true,
    online = true,
)

/** `Рекомендации` fixture: four source-like people. */
internal val peopleRecommendedFixture: List<FloraPerson> = listOf(
    auroraFixture,
    vetrovFixture,
    miraFixture,
    levFixture,
)

/** `Друзья` fixture: the source mutual friends. */
internal val peopleFriendsFixture: List<FloraPerson> = listOf(vetrovFixture, levFixture)

/** `Подписчики` fixture. */
internal val peopleFollowersFixture: List<FloraPerson> = listOf(auroraFixture, miraFixture)

/** `Подписки` fixture. */
internal val peopleFollowingFixture: List<FloraPerson> = listOf(vetrovFixture, levFixture)

/** Search corpus: every pane fixture in source order, before deduplication. */
internal val allPeopleFixture: List<FloraPerson> =
    peopleRecommendedFixture + peopleFriendsFixture + peopleFollowersFixture + peopleFollowingFixture

/**
 * Rows the surface renders, mirroring the search branch of
 * `apps/mobile/app/(tabs)/people.tsx`, reduced to the fixture.
 *
 * A blank query keeps the selected tab fixture. A non-empty query searches the
 * union of all tab fixtures, deduplicated by username and matched
 * case-insensitively against the display name and the username with or without
 * the leading `@`. The source search hits a remote endpoint; the shell has no
 * data plane, so the match runs locally over [allUsers].
 */
internal fun peopleVisibleUsers(
    tab: FloraPeopleTab,
    allUsers: List<FloraPerson>,
    searchQuery: String,
    displayNameOf: (Int) -> String,
    usernameOf: (Int) -> String,
): List<FloraPerson> {
    if (!peopleHasSearch(searchQuery)) {
        return when (tab) {
            FloraPeopleTab.Recommended -> peopleRecommendedFixture
            FloraPeopleTab.Friends -> peopleFriendsFixture
            FloraPeopleTab.Followers -> peopleFollowersFixture
            FloraPeopleTab.Following -> peopleFollowingFixture
        }
    }
    val query = searchQuery.trim().lowercase()
    val bareQuery = query.removePrefix("@")
    return allUsers
        .distinctBy { user -> user.usernameRes }
        .filter { user ->
            val displayName = displayNameOf(user.displayNameRes).lowercase()
            val rawUsername = usernameOf(user.usernameRes).lowercase()
            val bareUsername = rawUsername.removePrefix("@")
            displayName.contains(query) ||
                rawUsername.contains(query) ||
                (bareQuery.isNotEmpty() && bareUsername.contains(bareQuery))
        }
}

/** Rendered handle of a fixture user: the source `@{user.username}`. */
internal fun peopleHandleText(username: String): String =
    "@${username.removePrefix("@")}"

/**
 * Source `formatFollowers`: `${count.toLocaleString("ru-RU")} подписчиков`.
 * The ru-RU grouping separator is a no-break space and the noun never declines.
 */
internal fun peopleFollowersText(count: Int, followersWord: String): String {
    val grouped = String.format(Locale.forLanguageTag("ru-RU"), "%,d", count)
    return "$grouped $followersWord"
}

/** Declared boxes of `design/layout/mobile/people.json`, in fine cells. */
internal object FloraShellPeopleGrid {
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

/** Box ids of `design/layout/mobile/people.json` exposed as Compose test tags. */
internal object FloraShellPeopleTags {
    const val SEARCH = "search"
    const val EMPTY = "empty"
}

private val PeopleSearchInset = 15.dp
private val PeopleRowPadding = 15.dp
private val PeopleRowGap = 15.dp
private val PeopleRowTextGap = 5.dp
private val PeopleRowTop = 29.dp
private val PeopleRowBottom = 28.dp
private val PeopleRowMainEnd = 5.dp
private val PeopleAvatarSize = FloraChrome.Metrics.AVATAR_DP.dp
private const val PEOPLE_ONLINE_DOT_AT_REF = 10f
private const val PEOPLE_ONLINE_DOT_REF_SIZE = 15f
private const val PEOPLE_ONLINE_DOT_BORDER_AT_REF = 3.5f
private val PeopleOnlineDotSize = PEOPLE_ONLINE_DOT_AT_REF.dp
private val PeopleOnlineDotBorder =
    (PEOPLE_ONLINE_DOT_BORDER_AT_REF * (PEOPLE_ONLINE_DOT_AT_REF / PEOPLE_ONLINE_DOT_REF_SIZE)).dp
private val PeopleOnlineDotNudge = 1.dp
private val PeopleActionSize = 34.dp
private val PeopleActionRadius = 17.dp
private val PeopleActionIcon = 18.dp
private val PeopleNameGap = 10.dp
private val PeopleNameLine = 20.sp
private val PeopleFollowersLine = 20.sp
private val PeopleEmptyTop = 45.dp
private val PeopleEmptyHorizontal = 30.dp
private val PeopleEmptyLine = 22.sp
private const val PEOPLE_ROW_HAIRLINE_ALPHA = 0.06f
private const val PEOPLE_ACTION_FILL_ALPHA = 0.08f

/**
 * Debug `people` surface (source: `apps/mobile/app/(tabs)/people.tsx`).
 *
 * The source search header is drawn by the shell chrome; the surface owns the
 * 35 dp swap row (four sub-tabs and the two search tags) and the list viewport.
 * The debug shell has no people data plane: the panes render source-like
 * fixture rows, the header search filters those rows locally and the source
 * `emptyMessage` of the selected pane (or of the search) stays the empty state.
 * Follow controls and profile navigation are inert; the pager, pull-to-refresh
 * and presence updates are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/people.json`:
 * `top_bar` 0..17 is the chrome host, `search` 18..24 is the single 35 dp swap
 * row (sub-tabs or search tags), and `empty` 25..155 is the list viewport, so
 * both content boxes span the full frame width. Box ids double as test tags,
 * which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun PeopleScreen(modifier: Modifier, searchQuery: String = "") {
    val boxes = FloraShellPeopleGrid
    var selectedTabIndex by rememberSaveable { mutableIntStateOf(0) }
    var selectedSearchTagIndex by rememberSaveable { mutableIntStateOf(0) }
    val tab = FloraPeopleTab.entries[selectedTabIndex]
    val hasSearch = peopleHasSearch(searchQuery)
    val displayNames = mapOf(
        R.string.flora_shell_people_fixture_aurora to
            stringResource(R.string.flora_shell_people_fixture_aurora),
        R.string.flora_shell_people_fixture_vetrov to
            stringResource(R.string.flora_shell_people_fixture_vetrov),
        R.string.flora_shell_people_fixture_mira to
            stringResource(R.string.flora_shell_people_fixture_mira),
        R.string.flora_shell_people_fixture_lev to
            stringResource(R.string.flora_shell_people_fixture_lev),
    )
    val usernames = mapOf(
        R.string.flora_shell_people_username_aurora to
            stringResource(R.string.flora_shell_people_username_aurora),
        R.string.flora_shell_people_username_vetrov to
            stringResource(R.string.flora_shell_people_username_vetrov),
        R.string.flora_shell_people_username_mira to
            stringResource(R.string.flora_shell_people_username_mira),
        R.string.flora_shell_people_username_lev to
            stringResource(R.string.flora_shell_people_username_lev),
    )
    val rows = peopleVisibleUsers(
        tab = tab,
        allUsers = allPeopleFixture,
        searchQuery = searchQuery,
        displayNameOf = { nameRes -> displayNames.getValue(nameRes) },
        usernameOf = { handleRes -> usernames.getValue(handleRes) },
    )
    val followersWord = stringResource(R.string.flora_shell_people_followers_many)
    val bottomInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellPeopleTags.SEARCH)
                .padding(horizontal = PeopleSearchInset),
        ) {
            if (hasSearch) {
                FloraChipStrip(
                    chips = listOf(
                        stringResource(R.string.flora_shell_people_search_tag_general),
                        stringResource(R.string.flora_shell_people_search_tag_exact),
                    ),
                    selectedIndex = selectedSearchTagIndex,
                    onSelect = { selectedSearchTagIndex = it },
                )
            } else {
                FloraChipStrip(
                    chips = FloraPeopleTab.entries.map { stringResource(it.labelRes) },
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
                .testTag(FloraShellPeopleTags.EMPTY),
        ) {
            if (rows.isEmpty()) {
                PeopleEmptyHint(peopleEmptyMessageRes(tab, hasSearch))
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = bottomInset),
                ) {
                    items(
                        items = rows,
                        key = { user -> user.usernameRes },
                    ) { user ->
                        PersonRow(
                            user = user,
                            displayName = displayNames.getValue(user.displayNameRes),
                            username = usernames.getValue(user.usernameRes),
                            followersWord = followersWord,
                        )
                    }
                }
            }
        }
    }
}

/** Source `PeopleRow`: avatar with presence dot, name/handle, followers and follow control. */
@Composable
private fun PersonRow(
    user: FloraPerson,
    displayName: String,
    username: String,
    followersWord: String,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .clickable(
                        interactionSource = null,
                        indication = null,
                        role = Role.Button,
                        onClick = {},
                    )
                    .padding(
                        start = PeopleRowPadding,
                        top = PeopleRowTop,
                        bottom = PeopleRowBottom,
                        end = PeopleRowMainEnd,
                    ),
                horizontalArrangement = Arrangement.spacedBy(PeopleRowGap),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(modifier = Modifier.size(PeopleAvatarSize)) {
                    FloraAvatar(
                        initials = floraAvatarInitials(displayName),
                        size = PeopleAvatarSize,
                    )
                    if (user.online) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.BottomEnd)
                                .offset(x = PeopleOnlineDotNudge, y = PeopleOnlineDotNudge)
                                .size(PeopleOnlineDotSize)
                                .background(FloraChrome.Colors.Bg, CircleShape)
                                .padding(PeopleOnlineDotBorder)
                                .background(FloraChrome.Colors.WhiteTemplate, CircleShape),
                        )
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(PeopleRowTextGap),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.Bottom,
                    ) {
                        Text(
                            text = displayName,
                            modifier = Modifier.weight(1f, fill = false),
                            color = FloraChrome.Colors.WhiteTemplate,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = PeopleNameLine,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(modifier = Modifier.width(PeopleNameGap))
                        Text(
                            text = peopleHandleText(username),
                            color = FloraChrome.Colors.Gray,
                            fontSize = FloraChrome.Type.BODY_SP.sp,
                            fontWeight = FontWeight.Light,
                            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            lineHeight = PeopleNameLine,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Text(
                        text = peopleFollowersText(user.followerCount, followersWord),
                        color = FloraChrome.Colors.Gray,
                        fontSize = FloraChrome.Type.BODY_SP.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                        lineHeight = PeopleFollowersLine,
                        maxLines = 1,
                    )
                }
            }
            Row(
                modifier = Modifier.padding(
                    end = PeopleRowPadding,
                    top = PeopleRowTop,
                    bottom = PeopleRowBottom,
                ),
                horizontalArrangement = Arrangement.spacedBy(PeopleRowTextGap),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                FollowAction(following = user.following)
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.overlay(PEOPLE_ROW_HAIRLINE_ALPHA)),
        )
    }
}

/** Inert follow/unfollow circle: taps do nothing while the shell has no data plane. */
@Composable
private fun FollowAction(following: Boolean) {
    val descriptionRes = if (following) {
        R.string.flora_shell_people_unfollow
    } else {
        R.string.flora_shell_people_follow
    }
    Box(
        modifier = Modifier
            .size(PeopleActionSize)
            .clip(RoundedCornerShape(PeopleActionRadius))
            .background(FloraChrome.Colors.overlay(PEOPLE_ACTION_FILL_ALPHA))
            .clickable(
                interactionSource = null,
                indication = null,
                role = Role.Button,
                onClick = {},
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = if (following) {
                FloraCommunitiesIcons.PersonRemove
            } else {
                FloraCommunitiesIcons.PersonAdd
            },
            contentDescription = stringResource(descriptionRes),
            modifier = Modifier.size(PeopleActionIcon),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, 30 dp side padding. */
@Composable
private fun PeopleEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = PeopleEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = PeopleEmptyHorizontal),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = PeopleEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
