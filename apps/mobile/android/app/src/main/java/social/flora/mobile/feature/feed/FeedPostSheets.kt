package social.flora.mobile.feature.feed

import androidx.compose.runtime.Composable
import androidx.compose.ui.unit.Dp
import social.flora.i18n.FloraStrings
import social.flora.mobile.media.FloraImageStore
import social.flora.ui.FloraConfirmDialog

/** Delete confirmation for the post ⋮ menu action (feed, profile and community lists). */
@Composable
internal fun FeedDeleteConfirmDialog(
    post: FeedPost,
    strings: FloraStrings,
    onConfirm: (FeedPost) -> Unit,
    onDismiss: () -> Unit,
) {
    FloraConfirmDialog(
        title = strings.get("mobile.feed.delete.confirm_title"),
        message = strings.get("mobile.feed.delete.confirm_body"),
        confirmLabel = strings.get("mobile.common.delete"),
        onConfirm = { onConfirm(post) },
        onDismiss = onDismiss,
        cancelLabel = strings.get("mobile.common.cancel"),
        destructive = true,
    )
}

/** Delete failure alert shown when `DELETE /api/auth/posts/{id}` fails. */
@Composable
internal fun FeedDeleteErrorDialog(
    strings: FloraStrings,
    onDismiss: () -> Unit,
) {
    FeedAlertDialog(
        title = strings.get("mobile.feed.delete.error_title"),
        message = strings.get("mobile.feed.delete.error_body"),
        confirmLabel = strings.get("mobile.common.close"),
        onDismiss = onDismiss,
    )
}

/**
 * Edit sheet host shared by the feed, profile and community post lists: fixture
 * mode clamps locally and the real path calls `PATCH /api/auth/posts/{id}`.
 */
@Composable
internal fun FeedEditPostSheetHost(
    post: FeedPost?,
    api: FeedApi,
    fixtureMode: Boolean,
    statusTop: Dp,
    navBottom: Dp,
    strings: FloraStrings,
    onUpdated: (postUuid: String, content: String) -> Unit,
    onDismiss: () -> Unit,
    imageStore: FloraImageStore? = null,
) {
    val editingPost = post ?: return
    EditPostSheet(
        post = editingPost,
        statusTop = statusTop,
        navBottom = navBottom,
        strings = strings,
        onDismiss = onDismiss,
        imageStore = imageStore,
        onSave = { text ->
            if (fixtureMode) {
                val clamped = clampFeedPostContent(text)
                onUpdated(editingPost.postUuid, clamped)
                clamped
            } else {
                val updated = api.updatePost(editingPost.postUuid, text)
                if (updated != null) {
                    onUpdated(editingPost.postUuid, updated.content)
                    updated.content
                } else {
                    null
                }
            }
        },
        onSaved = onDismiss,
    )
}
