package social.flora.mobile.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraPost
import social.flora.mobile.shell.chrome.FloraPostCard

/** Declared boxes of `design/layout/mobile/profile_username.json`, in fine cells. */
internal object FloraShellProfileUsernameGrid {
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

/** Box ids of `design/layout/mobile/profile_username.json` exposed as Compose test tags. */
internal object FloraShellProfileUsernameTags {
    const val HEADER = "header"
    const val EMPTY = "empty"
}

/** Other-profile fixture posts; the shell has no profile data plane. */
internal fun profileUsernameFixturePosts(
    displayName: String,
    handle: String = PROFILE_FIXTURE_HANDLE,
): List<FloraPost> = listOf(
    FloraPost(
        displayName = displayName,
        username = handle,
        time = "12 мин",
        text = "Записал короткий разбор нового альбома.",
    ),
    FloraPost(
        displayName = displayName,
        username = handle,
        time = "3 ч",
        text = "Вчерашний закат на набережной — фото в комментариях.",
    ),
    FloraPost(
        displayName = displayName,
        username = handle,
        time = "2 д",
        text = "Ищу единомышленников для небольшого книжного клуба.",
    ),
)

/** Source `ListEmptyComponent` key, non-null only when the list is empty. */
internal fun profileUsernameEmptyMessageRes(visiblePosts: List<FloraPost>): Int? =
    if (visiblePosts.isEmpty()) R.string.flora_shell_profile_username_empty else null

@Composable
private fun profileUsernameListBottomInset(): Dp =
    30.dp + WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `profile_username` (another user's profile) surface (source:
 * `apps/mobile/app/(tabs)/profile/[username].tsx` and
 * `components/profile/profile_card_actions.tsx`).
 *
 * The debug shell has no profile data plane, so the source fallbacks are the
 * honest content: the `Профиль` display name, `@username` handle, zero follower
 * and following counters, the source `Написать` and `Подписаться` actions
 * (inert), three source-like fixture posts and the source posts empty text when
 * the pure `visiblePosts` list is empty. The avatar photo, online dot, details
 * modal, subscription calls, write navigation and profile editing are residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/profile_username.json`: `top_bar` 0..17 is the
 * transparent chrome host, `header` 18..82 is the profile card, and `empty`
 * 83..155 is the posts viewport down to the frame end. Box ids double as test
 * tags, exposed to UIAutomator as resource ids.
 */
@Composable
internal fun ProfileUsernameScreen(modifier: Modifier) {
    val boxes = FloraShellProfileUsernameGrid
    val displayName = stringResource(R.string.flora_shell_profile_username_bar_title)
    val visiblePosts = profileVisiblePosts(profileUsernameFixturePosts(displayName = displayName))
    val emptyMessageRes = profileUsernameEmptyMessageRes(visiblePosts)

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.HEADER_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.HEADER_HEIGHT))
                .testTag(FloraShellProfileUsernameTags.HEADER),
        ) {
            FloraProfileCard(
                displayName = displayName,
                handle = PROFILE_FIXTURE_HANDLE,
                stats = stringResource(R.string.flora_shell_profile_username_stats),
                variant = FloraProfileActionVariant.Other,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellProfileUsernameTags.EMPTY),
        ) {
            if (emptyMessageRes != null) {
                FloraProfileEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = profileUsernameListBottomInset()),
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
