package social.flora.mobile.feature.feed

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.rnTextStyle

/**
 * RN `FeedPostComments` (`components/feed/feed_post_comments.tsx`): recursive
 * comment rows, loading/empty/error states and the multiline composer with the
 * 1000-char limit and greenLight send button. Fixture mode keeps the list
 * local and deterministic without touching the network.
 */
@Composable
internal fun FeedCommentsPanel(
    postUuid: String,
    open: Boolean,
    isFixture: Boolean,
    viewerUsername: String?,
    api: FeedApi,
    nowMs: Long,
    strings: FloraStrings,
    onCommentAdded: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    var items by remember(postUuid) { mutableStateOf<List<FeedComment>>(emptyList()) }
    var loading by remember(postUuid) { mutableStateOf(false) }
    var error by remember(postUuid) { mutableStateOf(false) }
    var loadedOnce by remember(postUuid) { mutableStateOf(false) }
    var draft by remember(postUuid) { mutableStateOf("") }
    var submitting by remember(postUuid) { mutableStateOf(false) }
    var submitError by remember(postUuid) { mutableStateOf(false) }

    LaunchedEffect(open, postUuid) {
        if (!open) return@LaunchedEffect
        if (isFixture) {
            loading = false
            error = false
            loadedOnce = true
            return@LaunchedEffect
        }
        loading = !loadedOnce
        error = false
        val list = api.comments(postUuid)
        if (list == null) {
            error = true
            loading = false
        } else {
            items = list
            loading = false
            loadedOnce = true
        }
    }

    if (!open) return

    fun submit() {
        if (submitting) return
        val content = submitCommentText(draft) ?: return
        submitting = true
        submitError = false
        scope.launch {
            val created = if (isFixture) {
                buildFixtureFeedComment(
                    postUuid = postUuid,
                    content = content,
                    nowMs = nowMs,
                    viewerUsername = viewerUsername,
                    ordinal = items.size + 1,
                )
            } else {
                api.addComment(postUuid, content)
            }
            if (created == null) {
                submitError = true
                submitting = false
            } else {
                items = items + created
                draft = ""
                submitting = false
                onCommentAdded(postUuid)
            }
        }
    }

    val emptyStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.39,
    )
    val errorStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.error,
        letterSpacing = 0.39,
    )

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = sPx(10).dp),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.08f)),
        )
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(10).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            if (loading) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(vertical = sPx(15).dp),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator(
                        color = palette.greenLight,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(sPx(20).dp),
                    )
                }
            }
            if (error) {
                Text(
                    text = strings.get("mobile.feed.comments.load_error"),
                    style = errorStyle,
                )
            }
            if (!loading && !error && items.isEmpty()) {
                Text(
                    text = strings.get("mobile.feed.comments.empty"),
                    style = emptyStyle,
                )
            }
            items.forEach { comment ->
                FeedCommentRow(comment = comment, nested = false, nowMs = nowMs)
            }
            CommentComposer(
                draft = draft,
                submitting = submitting,
                placeholder = strings.get("mobile.feed.comments.placeholder"),
                sendLabel = strings.get("mobile.common.send"),
                onDraftChange = { value ->
                    draft = value.take(MAX_COMMENT_LENGTH)
                    submitError = false
                },
                onSubmit = { submit() },
            )
            if (submitError) {
                Text(
                    text = strings.get("mobile.feed.comments.submit_error"),
                    style = errorStyle,
                )
            }
        }
    }
}

@Composable
private fun FeedCommentRow(
    comment: FeedComment,
    nested: Boolean,
    nowMs: Long,
) {
    val palette = LocalFloraPalette.current
    val author = remember(comment) {
        feedProfileDisplayName(comment.authorDisplayName, comment.authorUsername)
    }
    val handle = remember(comment.authorUsername) { feedFormatAtHandle(comment.authorUsername) }
    val initials = remember(comment) {
        feedProfileInitials(comment.authorDisplayName, comment.authorUsername)
    }
    val timeLabel = remember(comment.createdAt, nowMs) {
        formatCommentRelativeTime(comment.createdAt, nowMs)
    }
    val authorStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.42,
    )
    val handleStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.39,
    )
    val timeStyle = rnTextStyle(
        fontSize = 12,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.36,
    )
    val textStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = palette.grayLight,
        letterSpacing = 0.42,
        lineHeight = 22,
    )
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .then(
                if (nested) {
                    Modifier.padding(start = sPx(20).dp, top = sPx(10).dp)
                } else {
                    Modifier
                },
            ),
        verticalAlignment = Alignment.Top,
    ) {
        FeedAvatar(
            initials = initials,
            avatarSizeDp = if (nested) sPx(28) else sPx(32),
        )
        Spacer(Modifier.width(sPx(10).dp))
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
                verticalAlignment = Alignment.Top,
            ) {
                Text(
                    text = author,
                    modifier = Modifier
                        .weight(1f, fill = false)
                        .alignByBaseline(),
                    style = authorStyle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = handle,
                    modifier = Modifier.alignByBaseline(),
                    style = handleStyle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (timeLabel.isNotEmpty()) {
                    Text(
                        text = timeLabel,
                        modifier = Modifier.alignByBaseline(),
                        style = timeStyle,
                        maxLines = 1,
                    )
                }
            }
            Text(
                text = comment.content,
                style = textStyle,
            )
            comment.replies.forEach { reply ->
                FeedCommentRow(comment = reply, nested = true, nowMs = nowMs)
            }
        }
    }
}

@Composable
private fun CommentComposer(
    draft: String,
    submitting: Boolean,
    placeholder: String,
    sendLabel: String,
    onDraftChange: (String) -> Unit,
    onSubmit: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val sendInteraction = remember { MutableInteractionSource() }
    val sendPressed by sendInteraction.collectIsPressedAsState()
    val inputStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = palette.grayLight,
        letterSpacing = 0.42,
    )
    val inputShape = RoundedCornerShape(sPx(10).dp)
    val buttonShape = RoundedCornerShape(sPx(10).dp)
    val canSend = submitCommentText(draft) != null && !submitting
    val buttonAlpha = when {
        sendPressed && canSend -> 0.72f
        !canSend -> 0.45f
        else -> 1f
    }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = sPx(5).dp),
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
        verticalAlignment = Alignment.Bottom,
    ) {
        BasicTextField(
            value = draft,
            onValueChange = onDraftChange,
            enabled = !submitting,
            modifier = Modifier
                .weight(1f)
                .heightIn(min = sPx(40).dp, max = sPx(120).dp)
                .clip(inputShape)
                .border(1.dp, palette.overlay(0.22f), inputShape)
                .padding(horizontal = sPx(10).dp, vertical = sPx(10).dp),
            textStyle = inputStyle,
            singleLine = false,
            cursorBrush = SolidColor(palette.greenLight),
            decorationBox = { innerTextField ->
                Box(contentAlignment = Alignment.TopStart) {
                    if (draft.isEmpty()) {
                        Text(
                            text = placeholder,
                            style = inputStyle.copy(color = palette.gray),
                            maxLines = 2,
                        )
                    }
                    innerTextField()
                }
            },
        )
        Box(
            modifier = Modifier
                .graphicsLayer { alpha = buttonAlpha }
                .heightIn(min = sPx(40).dp)
                .clip(buttonShape)
                .border(1.dp, palette.overlay(0.35f), buttonShape)
                .background(palette.overlay(0.1f))
                .clickable(
                    enabled = canSend,
                    interactionSource = sendInteraction,
                    indication = null,
                    role = Role.Button,
                    onClick = onSubmit,
                )
                .semantics { contentDescription = sendLabel }
                .padding(horizontal = sPx(15).dp),
            contentAlignment = Alignment.Center,
        ) {
            if (submitting) {
                CircularProgressIndicator(
                    color = palette.greenLight,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(sPx(20).dp),
                )
            } else {
                Text(
                    text = sendLabel,
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Light,
                        color = palette.greenLight,
                        letterSpacing = 0.39,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}
