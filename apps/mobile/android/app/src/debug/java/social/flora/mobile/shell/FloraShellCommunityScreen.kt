package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraPost
import social.flora.mobile.shell.chrome.FloraPostCard
import social.flora.mobile.shell.chrome.floraAvatarInitials

/** Declared boxes of `design/layout/mobile/community.json`, in fine cells. */
internal object FloraShellCommunityGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val HEADER_TOP = 18
    const val HEADER_HEIGHT = 65
    const val HEADER_GAP = HEADER_TOP - CONTENT_TOP

    const val EMPTY_TOP = 83
    const val EMPTY_HEIGHT = 73
    const val EMPTY_GAP = EMPTY_TOP - (HEADER_TOP + HEADER_HEIGHT)
}

/** Box ids of `design/layout/mobile/community.json` exposed as Compose test tags. */
internal object FloraShellCommunityTags {
    const val HEADER = "header"
    const val EMPTY = "empty"
}

/** Visible strings of the `community` surface, in render order. */
internal object FloraShellCommunityStrings {
    val name = R.string.flora_shell_community_name
    val privateBadge = R.string.flora_shell_community_private_badge
    val members = R.string.flora_shell_community_members
    val subscribe = R.string.flora_shell_community_subscribe
    val empty = R.string.flora_shell_community_empty

    val ALL: List<Int> = listOf(name, privateBadge, members, subscribe, empty)
}

/**
 * Source `CommunityCardActions` subscribe control: the debug shell has no
 * community data plane, so the source subscribe action stays disabled.
 */
internal const val COMMUNITY_SUBSCRIBE_ENABLED = false

/** The debug community fixture is private, so the source `Закрытое` badge renders. */
internal const val COMMUNITY_FIXTURE_IS_PRIVATE = true

/** Community fixture posts: distinct source-like texts, every counter zero. */
internal val communityFixturePosts: List<FloraPost> = listOf(
    FloraPost(
        displayName = "Ника",
        username = "@nika",
        time = "5 мин",
        text = "Открываю сообщество: здесь будем делиться тихими находками.",
    ),
    FloraPost(
        displayName = "Тимур",
        username = "@timur",
        time = "2 ч",
        text = "Собрал подборку книг на выходные — добавляйте свои.",
    ),
    FloraPost(
        displayName = "Вера",
        username = "@vera",
        time = "3 д",
        text = "Спасибо всем, кто присоединился к обсуждению.",
    ),
)

private val CommunityCoverHeight = 105.dp
private val CommunityCoverRadius = 12.dp
private val CommunityAvatarSize = 98.dp
private val CommunityAvatarRing = 4.dp
private val CommunityHeaderTop = 15.dp
private val CommunityCoverToInfo = 71.dp
private val CommunityInfoInset = 15.dp
private val CommunityNameNudge = 10.dp
private val CommunitySubscribeHeight = 40.dp
private val CommunitySubscribeRadius = 10.dp
private val CommunitySubscribeHorizontal = 20.dp

/**
 * Debug `community` surface (source:
 * `apps/mobile/app/(tabs)/communities/[slug].tsx`,
 * `components/communities/community_card_header.tsx` and
 * `components/post_card.tsx`).
 *
 * The debug shell has no community data plane, so the source fallbacks are the
 * honest content: the `Сообщество` community name, zero members, the disabled
 * subscribe action and the source `Закрытое` badge for a private community. The
 * post list renders fixture posts through [FloraPostCard], and the source
 * posts-empty text stays the empty state. Membership calls, the owner
 * compose/settings actions and the modal are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/community.json`: `top_bar` 0..17 is the transparent
 * chrome host, `header` 18..82 is the community card and `empty` 83..155 is the
 * post list viewport, so both content boxes span the full frame width. Box ids
 * double as test tags, which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun CommunityScreen(modifier: Modifier) {
    val boxes = FloraShellCommunityGrid
    val bottomInset = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADER_GAP)))

        CommunityHeaderCard()

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellCommunityTags.EMPTY),
        ) {
            if (communityFixturePosts.isEmpty()) {
                Text(
                    text = stringResource(FloraShellCommunityStrings.empty),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 15.dp, vertical = 30.dp),
                    color = FloraChrome.Colors.Gray,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = 0.42.sp,
                )
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = bottomInset),
                ) {
                    items(
                        items = communityFixturePosts,
                        key = { post -> post.username + "\u0000" + post.text },
                    ) { post ->
                        FloraPostCard(post)
                    }
                }
            }
        }
    }
}

/** Source `CommunityCardHeader`: cover, overlapping avatar, name, stats, action. */
@Composable
private fun CommunityHeaderCard() {
    val name = stringResource(FloraShellCommunityStrings.name)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(FloraShellGrid.cells(FloraShellCommunityGrid.HEADER_HEIGHT))
            .testTag(FloraShellCommunityTags.HEADER),
    ) {
        Box(
            modifier = Modifier
                .padding(
                    start = CommunityHeaderTop,
                    end = CommunityHeaderTop,
                    top = CommunityHeaderTop,
                )
                .fillMaxWidth()
                .height(CommunityCoverHeight)
                .clip(RoundedCornerShape(CommunityCoverRadius))
                .background(FloraChrome.Colors.GreenDark),
        )
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(
                    start = CommunityInfoInset,
                    end = CommunityInfoInset,
                    top = CommunityCoverToInfo,
                    bottom = CommunityInfoInset,
                ),
        ) {
            Box(
                modifier = Modifier
                    .padding(start = CommunityNameNudge)
                    .background(FloraChrome.Colors.Bg, CircleShape)
                    .padding(CommunityAvatarRing),
            ) {
                FloraAvatar(
                    initials = floraAvatarInitials(name),
                    size = CommunityAvatarSize,
                )
            }
            Spacer(modifier = Modifier.height(5.dp))
            Row(
                modifier = Modifier.padding(start = CommunityNameNudge),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = name,
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = 20.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = 0.6.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                if (COMMUNITY_FIXTURE_IS_PRIVATE) {
                    CommunityPrivateBadge()
                }
            }
            Spacer(modifier = Modifier.height(5.dp))
            Text(
                text = stringResource(FloraShellCommunityStrings.members),
                modifier = Modifier.padding(start = CommunityNameNudge),
                color = FloraChrome.Colors.Gray,
                fontSize = 14.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = 0.42.sp,
            )
            Spacer(modifier = Modifier.height(15.dp))
            CommunitySubscribeAction()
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

/** Source `privateBadge`: 12 sp, `overlay(0.35)` border, radius 5, padding 10/2. */
@Composable
private fun CommunityPrivateBadge() {
    Box(
        modifier = Modifier
            .border(
                width = 1.dp,
                color = FloraChrome.Colors.overlay(0.35f),
                shape = RoundedCornerShape(5.dp),
            )
            .padding(horizontal = 10.dp, vertical = 2.dp),
    ) {
        Text(
            text = stringResource(FloraShellCommunityStrings.privateBadge),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = 12.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 0.36.sp,
            maxLines = 1,
        )
    }
}

/** Source `Подписаться` button: 40 dp, `overlay(0.4)` border, radius 10. */
@Composable
private fun CommunitySubscribeAction() {
    Box(
        modifier = Modifier
            .padding(start = CommunityNameNudge)
            .height(CommunitySubscribeHeight)
            .border(
                width = 1.dp,
                color = FloraChrome.Colors.overlay(0.4f),
                shape = RoundedCornerShape(CommunitySubscribeRadius),
            )
            .clickable(
                enabled = COMMUNITY_SUBSCRIBE_ENABLED,
                role = Role.Button,
                onClick = {},
            )
            .padding(horizontal = CommunitySubscribeHorizontal),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = stringResource(FloraShellCommunityStrings.subscribe),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            maxLines = 1,
        )
    }
}
