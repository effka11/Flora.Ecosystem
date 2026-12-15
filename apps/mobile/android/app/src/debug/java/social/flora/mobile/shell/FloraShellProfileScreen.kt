package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraPost
import social.flora.mobile.shell.chrome.FloraPostCard
import social.flora.mobile.shell.chrome.FloraProfileIcons
import social.flora.mobile.shell.chrome.floraAvatarInitials

/** Declared boxes of `design/layout/mobile/profile.json`, in fine cells. */
internal object FloraShellProfileGrid {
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

/** Box ids of `design/layout/mobile/profile.json` exposed as Compose test tags. */
internal object FloraShellProfileTags {
    const val HEADER = "header"
    const val EMPTY = "empty"
}

/** Shared fallback handle of both profile fixtures (`@{username || "username"}`). */
internal const val PROFILE_FIXTURE_HANDLE = "@username"

/** Own-profile fixture posts; the shell has no profile data plane. */
internal fun profileFixturePosts(
    displayName: String,
    handle: String = PROFILE_FIXTURE_HANDLE,
): List<FloraPost> = listOf(
    FloraPost(
        displayName = displayName,
        username = handle,
        time = "5 мин",
        text = "Сегодня впервые за долгое время выключил уведомления и просто гулял.",
    ),
    FloraPost(
        displayName = displayName,
        username = handle,
        time = "2 ч",
        text = "Собрал подборку любимых фильмов — покажу в выходные.",
    ),
    FloraPost(
        displayName = displayName,
        username = handle,
        time = "1 д",
        text = "Flora становится уютнее, когда в ленте только люди, которых читаешь.",
    ),
)

/**
 * Rows the profile list renders. The source list is the fetched profile post
 * page; the shell has no data plane, so the fixture is the whole list and an
 * empty input still yields an empty list for the source empty state.
 */
internal fun profileVisiblePosts(posts: List<FloraPost>): List<FloraPost> = posts

/** Source `ListEmptyComponent` key, non-null only when the list is empty. */
internal fun profileEmptyMessageRes(visiblePosts: List<FloraPost>): Int? =
    if (visiblePosts.isEmpty()) R.string.flora_shell_profile_empty else null

internal enum class FloraProfileActionVariant {
    Own,
    Other,
}

/**
 * Source `ProfileCardHeader` (`components/profile/profile_card_header.tsx`)
 * with the `floraProfile` metrics: 105 dp cover, 98 dp avatar with a 4 dp `bg`
 * ring and the source action row. The debug shell has no data plane, so the
 * avatar photo, online dot, status strip, details modal and action targets are
 * inert/residual; both the own and other variants share the geometry.
 */
@Composable
internal fun FloraProfileCard(
    displayName: String,
    handle: String,
    stats: String,
    variant: FloraProfileActionVariant,
    modifier: Modifier = Modifier,
) {
    Box(modifier = modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .padding(
                    start = ProfileCardSideInset,
                    end = ProfileCardSideInset,
                    top = ProfileCardCoverTop,
                )
                .fillMaxWidth()
                .height(ProfileCardCoverHeight)
                .background(
                    color = FloraChrome.Colors.GreenDark,
                    shape = RoundedCornerShape(ProfileCardCoverRadius),
                ),
        )

        Box(
            modifier = Modifier
                .offset(x = ProfileCardAvatarStart, y = ProfileCardAvatarTop)
                .size(ProfileCardAvatarSize)
                .clip(CircleShape)
                .background(FloraChrome.Colors.Bg)
                .padding(ProfileCardAvatarRing),
            contentAlignment = Alignment.Center,
        ) {
            FloraAvatar(
                initials = floraAvatarInitials(displayName),
                size = ProfileCardAvatarPhotoSize,
            )
        }

        Column(modifier = Modifier.fillMaxWidth()) {
            Spacer(modifier = Modifier.height(ProfileCardInfoTop))
            Spacer(modifier = Modifier.height(ProfileCardAvatarSize))
            Spacer(modifier = Modifier.height(ProfileCardNameTop))

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = ProfileCardTextStart, end = ProfileCardTextEnd),
                verticalAlignment = Alignment.Bottom,
            ) {
                Row(
                    modifier = Modifier.weight(1f, fill = false),
                    verticalAlignment = Alignment.Bottom,
                ) {
                    Text(
                        text = displayName,
                        modifier = Modifier.weight(1f, fill = false),
                        color = FloraChrome.Colors.WhiteTemplate,
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = 0.6.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(modifier = Modifier.width(ProfileCardNameGap))
                    Text(
                        text = handle,
                        color = FloraChrome.Colors.Gray,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = 0.45.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }

            Spacer(modifier = Modifier.height(ProfileCardStatsTop))

            Text(
                text = stats,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = ProfileCardTextStart, end = ProfileCardTextEnd),
                color = FloraChrome.Colors.Gray,
                fontSize = 14.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = 0.42.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )

            Spacer(modifier = Modifier.height(ProfileCardActionsTop))

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = ProfileCardTextStart, end = ProfileCardActionsEnd)
                    .height(ProfileCardActionHeight),
            ) {
                Row(
                    modifier = Modifier.align(Alignment.CenterStart),
                    horizontalArrangement = Arrangement.spacedBy(ProfileCardActionGap),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    when (variant) {
                        FloraProfileActionVariant.Own -> {
                            ProfileActionButton(
                                label = stringResource(R.string.flora_shell_profile_edit),
                            )
                        }

                        FloraProfileActionVariant.Other -> {
                            ProfileActionButton(
                                label = stringResource(R.string.flora_shell_profile_write),
                            )
                            ProfileFollowButton(
                                contentDescription = stringResource(
                                    R.string.flora_shell_profile_username_follow,
                                ),
                            )
                        }
                    }
                }

                ProfileDetailsButton(
                    contentDescription = stringResource(R.string.flora_shell_profile_details),
                    modifier = Modifier.align(Alignment.CenterEnd),
                )
            }
        }

        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(ProfileCardHairline)
                .background(FloraChrome.Colors.overlay(PROFILE_CARD_HAIRLINE_ALPHA)),
        )
    }
}

@Composable
private fun ProfileActionButton(label: String) {
    Box(
        modifier = Modifier
            .height(ProfileCardActionHeight)
            .border(
                width = 1.dp,
                color = FloraChrome.Colors.overlay(0.4f),
                shape = RoundedCornerShape(ProfileCardActionRadius),
            )
            .padding(horizontal = ProfileCardActionPadding),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = 15.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 0.45.sp,
            maxLines = 1,
        )
    }
}

@Composable
private fun ProfileFollowButton(contentDescription: String) {
    Box(
        modifier = Modifier
            .size(ProfileCardActionHeight)
            .background(FloraChrome.Colors.overlay(0.08f), CircleShape)
            .border(1.dp, FloraChrome.Colors.overlay(0.4f), CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = FloraProfileIcons.PersonAdd,
            contentDescription = contentDescription,
            modifier = Modifier.size(ProfileCardFollowIcon),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
    }
}

@Composable
private fun ProfileDetailsButton(
    contentDescription: String,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .size(ProfileCardDetailsSize)
            .border(1.dp, FloraChrome.Colors.overlay(0.12f), CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = FloraProfileIcons.Details,
            contentDescription = contentDescription,
            modifier = Modifier.size(ProfileCardDetailsIcon),
            tint = FloraChrome.Colors.overlay(0.7f),
        )
    }
}

/** Source `ListEmptyComponent` text: `gray`, 14/300/0.42, padded 15 × 30. */
@Composable
internal fun FloraProfileEmptyHint(messageRes: Int) {
    Text(
        text = stringResource(messageRes),
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 15.dp, vertical = 30.dp),
        color = FloraChrome.Colors.Gray,
        fontSize = 14.sp,
        fontWeight = FontWeight.Light,
        letterSpacing = 0.42.sp,
    )
}

/**
 * The profile list scrolls under the absolute `social.flora.mobile.shell.chrome.FloraTabBar`,
 * so its last row must be able to clear the 59 dp bar and the navigation-bar inset.
 */
@Composable
private fun profileListBottomInset(): Dp =
    (FloraChrome.Metrics.TAB_BAR_DP + FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP + 15).dp +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `profile` (own profile) surface (source:
 * `apps/mobile/app/(tabs)/profile/index.tsx` and
 * `components/profile/profile_card_header.tsx`).
 *
 * The debug shell has no profile data plane, so the source defaults are the
 * honest content: the `Профиль` display-name fallback, zero follower and
 * following counters, the source own-profile edit action (inert), three
 * source-like fixture posts and the source posts empty text when the pure
 * `visiblePosts` list is empty. The avatar photo, online dot, details modal,
 * post pagination, refresh, status and settings route are residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/profile.json`:
 * `top_bar` 0..17 is the transparent chrome host, `header` 18..82 is the
 * profile card, and `empty` 83..155 is the posts viewport down to the frame
 * end. Box ids double as test tags, exposed to UIAutomator as resource ids.
 */
@Composable
internal fun ProfileScreen(modifier: Modifier) {
    val boxes = FloraShellProfileGrid
    val displayName = stringResource(R.string.flora_shell_profile_bar_title)
    val visiblePosts = profileVisiblePosts(profileFixturePosts(displayName = displayName))
    val emptyMessageRes = profileEmptyMessageRes(visiblePosts)

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADER_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADER_HEIGHT))
                .testTag(FloraShellProfileTags.HEADER),
        ) {
            FloraProfileCard(
                displayName = displayName,
                handle = PROFILE_FIXTURE_HANDLE,
                stats = stringResource(R.string.flora_shell_profile_stats),
                variant = FloraProfileActionVariant.Own,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellProfileTags.EMPTY),
        ) {
            if (emptyMessageRes != null) {
                FloraProfileEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = profileListBottomInset()),
                ) {
                    items(
                        items = visiblePosts,
                        key = { post -> post.username + "\u0000" + post.text },
                    ) { post ->
                        FloraPostCard(post)
                    }
                }
            }
        }
    }
}

private val ProfileCardSideInset = 15.dp
private val ProfileCardCoverTop = 15.dp
private val ProfileCardCoverHeight = 105.dp
private val ProfileCardCoverRadius = 12.dp
private val ProfileCardAvatarStart = 17.dp
private val ProfileCardAvatarTop = 71.dp
private val ProfileCardAvatarSize = 98.dp
private val ProfileCardAvatarRing = 4.dp
private val ProfileCardAvatarPhotoSize = ProfileCardAvatarSize - ProfileCardAvatarRing - ProfileCardAvatarRing
private val ProfileCardInfoTop = 75.dp
private val ProfileCardNameTop = 10.dp
private val ProfileCardNameGap = 15.dp
private val ProfileCardTextStart = 25.dp
private val ProfileCardTextEnd = 70.dp
private val ProfileCardStatsTop = 7.dp
private val ProfileCardActionsTop = 15.dp
private val ProfileCardActionsEnd = 30.dp
private val ProfileCardActionGap = 15.dp
private val ProfileCardActionHeight = 40.dp
private val ProfileCardActionRadius = 10.dp
private val ProfileCardActionPadding = 20.dp
private val ProfileCardFollowIcon = 18.dp
private val ProfileCardDetailsSize = 40.dp
private val ProfileCardDetailsIcon = 20.dp
private val ProfileCardHairline = 1.dp
private const val PROFILE_CARD_HAIRLINE_ALPHA = 0.08f
