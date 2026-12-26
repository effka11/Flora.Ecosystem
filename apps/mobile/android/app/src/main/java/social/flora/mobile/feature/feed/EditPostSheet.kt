package social.flora.mobile.feature.feed

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/**
 * RN `EditPostSheet` (`components/feed/edit_post_sheet.tsx`) text scope: a
 * full-screen `palette.bg` sheet with the close / title / save header, the
 * author row, a clamped multiline text field, a read-only media preview, the
 * length counter and the save error. Media picking/upload, the emoji panel
 * and the compose toolbar belong to the compose wave.
 */
@Composable
internal fun EditPostSheet(
    post: FeedPost,
    statusTop: Dp,
    navBottom: Dp,
    strings: FloraStrings,
    onDismiss: () -> Unit,
    onSave: suspend (String) -> String?,
    onSaved: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = LocalFloraGrid.current
    val scope = rememberCoroutineScope()
    var text by remember(post.postUuid) { mutableStateOf(post.text) }
    var error by remember(post.postUuid) { mutableStateOf<String?>(null) }
    var saving by remember(post.postUuid) { mutableStateOf(false) }
    val hasMedia = post.imageUuids.isNotEmpty() || post.videoUuid != null
    val dirty = text.trim() != post.text.trim()
    val canSave = dirty && !saving && (text.trim().isNotEmpty() || hasMedia)
    val closeLabel = strings.get("mobile.common.close")
    val saveLabel = strings.get("mobile.common.save")
    val placeholder = strings.get("mobile.feed.edit.post_text")

    fun close() {
        if (!saving) onDismiss()
    }

    fun save() {
        if (!canSave) return
        saving = true
        error = null
        scope.launch {
            val saved = runCatching { onSave(text) }.getOrNull()
            if (saved == null) {
                error = strings.get("mobile.feed.edit.save_error")
                saving = false
            } else {
                onSaved()
            }
        }
    }

    BackHandler { close() }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = {},
            ),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(top = statusTop),
        ) {
            EditPostHeader(
                canSave = canSave,
                saving = saving,
                title = strings.get("mobile.feed.edit.title"),
                closeLabel = closeLabel,
                saveLabel = saveLabel,
                onClose = { close() },
                onSave = { save() },
            )
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .verticalScroll(rememberScrollState())
                    .padding(bottom = grid.cells(3)),
            ) {
                EditPostCardBody(
                    post = post,
                    text = text,
                    placeholder = placeholder,
                    error = error,
                    onTextChange = { value ->
                        text = clampFeedPostContent(value)
                        error = null
                    },
                )
            }
            Spacer(Modifier.height(maxOf(navBottom, sPx(8).dp)))
        }
    }
}

@Composable
private fun EditPostHeader(
    canSave: Boolean,
    saving: Boolean,
    title: String,
    closeLabel: String,
    saveLabel: String,
    onClose: () -> Unit,
    onSave: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = LocalFloraGrid.current
    val closeInteraction = remember { MutableInteractionSource() }
    val closePressed by closeInteraction.collectIsPressedAsState()
    val saveInteraction = remember { MutableInteractionSource() }
    val savePressed by saveInteraction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = grid.cells(3))
            .padding(top = grid.cells(3), bottom = grid.kDp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier
                .size(grid.cells(9))
                .graphicsLayer { alpha = if (closePressed) 0.72f else 1f }
                .clickable(
                    interactionSource = closeInteraction,
                    indication = null,
                    role = Role.Button,
                    onClick = onClose,
                )
                .semantics { contentDescription = closeLabel },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(name = "close", size = sPx(24).sp, color = palette.gray)
        }
        Text(
            text = title,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 18,
                weight = FontWeight.Light,
                color = palette.whiteTemplate,
                letterSpacing = 0.6,
                textAlign = TextAlign.Center,
            ),
            textAlign = TextAlign.Center,
            maxLines = 1,
        )
        Box(
            modifier = Modifier
                .width(sPx(88).dp)
                .heightIn(min = grid.cells(9))
                .graphicsLayer {
                    alpha = when {
                        !canSave -> 0.4f
                        savePressed -> 0.72f
                        else -> 1f
                    }
                }
                .clickable(
                    enabled = canSave,
                    interactionSource = saveInteraction,
                    indication = null,
                    role = Role.Button,
                    onClick = onSave,
                )
                .semantics { contentDescription = saveLabel },
            contentAlignment = Alignment.CenterEnd,
        ) {
            Text(
                text = if (saving) "…" else saveLabel,
                style = rnTextStyle(
                    fontSize = 16,
                    weight = FontWeight.Normal,
                    color = palette.greenLight,
                    letterSpacing = 0.4,
                ),
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun EditPostCardBody(
    post: FeedPost,
    text: String,
    placeholder: String,
    error: String?,
    onTextChange: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = LocalFloraGrid.current
    val authorLabel = remember(post) { feedAuthorLabel(post) }
    val showHandle = remember(post) { feedShowHandle(post) }
    val handleText = remember(post.authorUsername) { feedFormatAtHandle(post.authorUsername) }
    val initials = remember(post) { feedAvatarInitials(post) }
    val authorStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
        includeFontPadding = false,
    )
    val handleStyle = authorStyle.copy(color = palette.gray)
    val inputLineHeight = 1.7f * kegl(15)
    val inputStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.grayLight,
        letterSpacing = 0.45,
        includeFontPadding = false,
    ).copy(lineHeight = inputLineHeight.sp)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(
                start = grid.cells(3),
                end = grid.cells(3),
                top = grid.cells(6),
                bottom = grid.cells(6) + sPx(2).dp,
            ),
    ) {
        FeedAvatar(initials)
        Spacer(Modifier.width(sPx(15).dp))
        Column(modifier = Modifier.weight(1f)) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(grid.cells(9)),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = grid.kDp),
                    verticalAlignment = Alignment.Top,
                ) {
                    Text(
                        text = authorLabel,
                        modifier = Modifier.weight(1f, fill = false),
                        style = authorStyle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (showHandle) {
                        Spacer(Modifier.width(grid.cells(3) - sPx(2).dp))
                        Text(
                            text = handleText,
                            style = handleStyle,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = grid.kDp, end = grid.kDp * 2),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(bottom = grid.cells(3)),
                ) {
                    BasicTextField(
                        value = text,
                        onValueChange = onTextChange,
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = (inputLineHeight * 4f).dp),
                        textStyle = inputStyle,
                        singleLine = false,
                        cursorBrush = SolidColor(palette.greenLight),
                        decorationBox = { innerTextField ->
                            Box(modifier = Modifier.fillMaxWidth()) {
                                if (text.isEmpty()) {
                                    Text(
                                        text = placeholder,
                                        style = inputStyle.copy(color = palette.gray),
                                    )
                                }
                                innerTextField()
                            }
                        },
                    )
                }
                EditPostMediaPreview(post = post)
                Text(
                    text = "${text.length}/$MAX_POST_CONTENT_LENGTH",
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = grid.kDp),
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        textAlign = TextAlign.End,
                    ),
                    textAlign = TextAlign.End,
                )
                if (error != null) {
                    Text(
                        text = error,
                        modifier = Modifier.padding(top = grid.kDp),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.error,
                        ),
                    )
                }
            }
        }
    }
}

/** Read-only RN `ComposeMediaPreview` geometry: 75 dp thumbs, 10 dp gap and radius. */
@Composable
private fun EditPostMediaPreview(post: FeedPost) {
    if (post.imageUuids.isEmpty() && post.videoUuid == null) return
    val palette = LocalFloraPalette.current
    val grid = LocalFloraGrid.current
    val thumbSize = grid.cells(15)
    val thumbShape = RoundedCornerShape(grid.kDp * 2)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(vertical = grid.kDp),
        horizontalArrangement = Arrangement.spacedBy(grid.kDp * 2),
    ) {
        repeat(post.imageUuids.size) {
            Box(
                modifier = Modifier
                    .size(thumbSize)
                    .clip(thumbShape)
                    .background(palette.surface),
            )
        }
        if (post.videoUuid != null) {
            Column(
                modifier = Modifier
                    .size(thumbSize)
                    .clip(thumbShape)
                    .border(1.dp, palette.overlay(0.08f), thumbShape),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Ionicon(name = "videocam", size = sPx(28).sp, color = palette.greenLight)
                Spacer(Modifier.height(sPx(4).dp))
                Text(
                    text = LocalFloraStrings.current.get("mobile.common.video"),
                    style = rnTextStyle(
                        fontSize = 11,
                        weight = FontWeight.Light,
                        color = palette.gray,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}
