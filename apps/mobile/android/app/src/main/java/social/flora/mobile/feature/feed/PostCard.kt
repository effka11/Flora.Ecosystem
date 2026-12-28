package social.flora.mobile.feature.feed

import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.mobile.feature.common.stripLeadingAt
import social.flora.mobile.media.FloraImageStore
import social.flora.mobile.media.rememberAvatarBitmap
import social.flora.mobile.media.rememberPostImageBitmap
import social.flora.ui.Ionicon
import social.flora.ui.floraClickable
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `resolveDefaultAvatarColor` resolves to the same substrate circle in every theme. */
private val DefaultAvatarColor = Color(0xFF303132)

/** RN `floraFeedPost.textLineHeight` = 1.7 * kegl(15) = 25.5 dp -> 77 px at k=5. */
private const val PostTextLineHeightDp = 25.5f

/** RN `ExpandablePostText` toggle text line height `sPx(18)`. */
private const val ToggleLineHeightDp = 18f

/** RN `floraFeedPost.nicknamePaintShiftY` = -((20 - 15) / 2). */
internal const val AuthorTranslateYDp = -2.5f

/**
 * Compose text baseline compensation measured against RN on SM-S931B: RN
 * `ReactTextView` splits leading differently from Compose paragraph layout.
 */
internal const val AuthorCompensationDp = 4f / 3f
private const val PostTextCompensationDp = 0f
private const val ToggleCompensationDp = 1f / 3f
private const val ActionCountCompensationDp = 0f
private const val TimeCompensationDp = 0f

/** RN `floraFeedPost.moreMenuTop` (-15 dp) + `moreBtnNudgeY` (+8 dp). */
private const val MoreVisualTopDp = -7f

/**
 * RN `PostCard` replica (`components/post_card.tsx`): community/author header,
 * expandable 15/25.5 post text, media placeholder (dynamic content D7),
 * heart/comment/repost actions with compact counts and the relative time.
 * [singleImageRatio] drives the RN single-photo geometry; [onImageClick]
 * receives the image index of a tapped media cell.
 */
@Composable
internal fun FeedPostCard(
    post: FeedPost,
    engagement: FeedEngagementSnapshot,
    nowMs: Long,
    strings: FloraStrings,
    modifier: Modifier = Modifier,
    likePending: Boolean = false,
    repostPending: Boolean = false,
    moreMenuOpen: Boolean = false,
    commentsOpen: Boolean = false,
    singleImageRatio: Float? = null,
    imageStore: FloraImageStore? = null,
    textCollapsedLines: Int? = null,
    onImageClick: ((Int) -> Unit)? = null,
    onToggleLike: () -> Unit = {},
    onToggleRepost: () -> Unit = {},
    onToggleComments: () -> Unit = {},
    onMoreClick: ((Rect) -> Unit)? = null,
    comments: (@Composable (Boolean) -> Unit)? = null,
) {
    val palette = LocalFloraPalette.current
    val hasMedia = post.imageUuids.isNotEmpty() || post.videoUuid != null
    val authorLabel = remember(post) { feedAuthorLabel(post) }
    val showHandle = remember(post) { feedShowHandle(post) }
    val handleText = remember(post.authorUsername) { feedFormatAtHandle(post.authorUsername) }
    val initials = remember(post) { feedAvatarInitials(post) }
    val avatarUuid = remember(post) { feedAvatarUuid(post) }
    val timeLabel = remember(post.createdAt, nowMs) { formatFeedTime(post.createdAt, nowMs) }

    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = sPx(15).dp,
                    end = sPx(15).dp,
                    top = sPx(30).dp,
                    bottom = sPx(32).dp,
                ),
        ) {
            FeedAvatar(initials, avatarUuid = avatarUuid, imageStore = imageStore)
            // RN cardRow gap 20 dp + contentColumn marginLeft contentNudgeX -5 dp.
            Spacer(Modifier.width(sPx(15).dp))
            Column(modifier = Modifier.weight(1f)) {
                FeedPostHeader(
                    authorLabel = authorLabel,
                    showHandle = showHandle,
                    handleText = handleText,
                    strings = strings,
                    moreMenuOpen = moreMenuOpen,
                    onMoreClick = onMoreClick,
                )
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = sPx(5).dp, end = sPx(10).dp),
                ) {
                    if (post.text.isNotBlank()) {
                        FeedExpandablePostText(
                            postUuid = post.postUuid,
                            text = post.text,
                            hasMedia = hasMedia,
                            collapsedLinesOverride = textCollapsedLines,
                            strings = strings,
                            modifier = Modifier.feedVerticalMargins(
                                top = (-5.25f).dp,
                                bottom = sPx(15).dp,
                            ),
                        )
                    }
                    if (post.imageUuids.isNotEmpty()) {
                        FeedPostMedia(
                            imageUuids = post.imageUuids,
                            singleImageRatio = singleImageRatio,
                            imageStore = imageStore,
                            contentDescription = strings.get("mobile.feed.photo_a11y"),
                            onImageClick = onImageClick,
                            modifier = Modifier.padding(bottom = sPx(15).dp),
                        )
                    }
                    if (post.videoUuid != null) {
                        FeedVideoPill(
                            status = post.videoStatus ?: "ready",
                            strings = strings,
                        )
                    }
                    FeedActionsBar(
                        post = post,
                        engagement = engagement,
                        timeLabel = timeLabel,
                        strings = strings,
                        likePending = likePending,
                        repostPending = repostPending,
                        commentsOpen = commentsOpen,
                        onToggleLike = onToggleLike,
                        onToggleRepost = onToggleRepost,
                        onToggleComments = onToggleComments,
                    )
                    comments?.invoke(commentsOpen)
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.08f)),
        )
    }
}

@Composable
private fun FeedPostHeader(
    authorLabel: String,
    showHandle: Boolean,
    handleText: String,
    strings: FloraStrings,
    moreMenuOpen: Boolean,
    onMoreClick: ((Rect) -> Unit)?,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val authorStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
        includeFontPadding = false,
    )
    val handleStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 20,
        includeFontPadding = false,
    )
    val authorShiftPx = with(density) {
        (AuthorTranslateYDp + AuthorCompensationDp).dp.toPx()
    }
    val lineHeightPx = with(density) { sPx(20).dp.toPx() }
    val moreBounds = remember { FeedTriggerBounds() }
    val moreInteraction = remember { MutableInteractionSource() }
    val morePressed by moreInteraction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(sPx(45).dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(5).dp, end = sPx(45).dp),
        ) {
            Row(
                modifier = Modifier
                    .floraClickable(
                        role = Role.Button,
                        onClick = {},
                    )
                    .semantics { contentDescription = authorLabel },
                verticalAlignment = Alignment.Top,
            ) {
                Text(
                    text = authorLabel,
                    modifier = Modifier
                        .feedAuthorLineShift(authorShiftPx, lineHeightPx)
                        .rnTrimTrailingTrackingPx(),
                    style = authorStyle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (showHandle) {
                    Spacer(Modifier.width(sPx(13).dp))
                    Text(
                        text = handleText,
                        modifier = Modifier.feedAuthorLineShift(authorShiftPx, lineHeightPx),
                        style = handleStyle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        Box(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset(y = MoreVisualTopDp.dp)
                .size(sPx(45).dp)
                .onGloballyPositioned { coordinates ->
                    moreBounds.rect = coordinates.boundsInRoot()
                }
                .clip(RoundedCornerShape(sPx(6).dp))
                .background(if (morePressed) palette.overlay(0.08f) else Color.Transparent)
                .floraClickable(
                    interaction = moreInteraction,
                    role = Role.Button,
                    onClick = { onMoreClick?.invoke(moreBounds.rect) },
                )
                .semantics {
                    contentDescription = strings.get(
                        if (moreMenuOpen) "mobile.feed.post_more.menu_close" else "mobile.feed.post_more.menu",
                    )
                },
            contentAlignment = Alignment.Center,
        ) {
            if (moreMenuOpen) {
                Ionicon(
                    name = "close-outline",
                    size = sPx(24).sp,
                    color = palette.gray,
                )
            } else {
                FeedMoreGlyph(color = palette.gray)
            }
        }
    }
}

/** Mutable holder for the ⋮ trigger bounds in root px (updated on scroll). */
private class FeedTriggerBounds {
    var rect: Rect = Rect.Zero
}

/** RN `ChromeMoreIcon`: three dots r=1.35 in a 24 dp viewport. */
@Composable
private fun FeedMoreGlyph(color: Color) {
    Canvas(modifier = Modifier.size(sPx(24).dp)) {
        val scale = size.minDimension / 24f
        val radius = 1.35f * scale
        drawCircle(color, radius, Offset(12f * scale, 6.5f * scale))
        drawCircle(color, radius, Offset(12f * scale, 12f * scale))
        drawCircle(color, radius, Offset(12f * scale, 17.5f * scale))
    }
}

/** RN `FloraAvatar` (photo or default art): 45 dp graphite circle, hairline ring, initials. */
@Composable
internal fun FeedAvatar(
    initials: String,
    avatarSizeDp: Int? = null,
    avatarUuid: String? = null,
    imageStore: FloraImageStore? = null,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val sizeDp = avatarSizeDp ?: sPx(45)
    val borderPx = with(density) { 1.dp.toPx() }
    val initialsSize = maxOf(kegl(12), (sizeDp * 0.36f).roundToInt())
    var textWidth by remember(initials) { mutableIntStateOf(-1) }
    val bitmap = rememberAvatarBitmap(imageStore, avatarUuid)
    Box(modifier = Modifier.size(sizeDp.dp)) {
        if (bitmap != null) {
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .size(sizeDp.dp)
                    .clip(CircleShape),
            )
        } else {
            Box(
                modifier = Modifier
                    .size(sizeDp.dp)
                    .drawBehind {
                        val outerRadius = size.minDimension / 2f - 0.5f
                        drawCircle(color = DefaultAvatarColor, radius = outerRadius)
                        drawCircle(
                            color = palette.overlay(0.08f),
                            radius = outerRadius - borderPx / 2f,
                            style = Stroke(width = borderPx),
                        )
                    },
            ) {
                Text(
                    text = initials,
                    modifier = Modifier.layout { measurable, constraints ->
                        val placeable = measurable.measure(constraints)
                        val boxWidth = constraints.maxWidth
                        val boxHeight = constraints.maxHeight
                        // RN centers the glyph box on integer pixels: floor((box - width) / 2).
                        val measuredWidth = if (textWidth < 0) placeable.width else textWidth
                        layout(boxWidth, boxHeight) {
                            placeable.place(
                                (boxWidth - measuredWidth) / 2,
                                (boxHeight - placeable.height) / 2,
                            )
                        }
                    },
                    style = rnTextStyle(
                        fontSize = initialsSize,
                        weight = FontWeight.Light,
                        color = palette.greenLight,
                        letterSpacing = 0.48,
                    ),
                    maxLines = 1,
                    onTextLayout = { result ->
                        val width = result.getLineRight(0).roundToInt().coerceAtLeast(0)
                        if (width != textWidth) textWidth = width
                    },
                )
            }
        }
    }
}

/**
 * RN `ExpandablePostText`: collapsed line budget (4 with media, 8 text-only),
 * word-trimmed `...` preview, 25 dp gapped `Показать полностью` toggle and the
 * exact 25.5 dp (77 px) line boxes.
 */
@Composable
private fun FeedExpandablePostText(
    postUuid: String,
    text: String,
    hasMedia: Boolean,
    strings: FloraStrings,
    modifier: Modifier = Modifier,
    collapsedLinesOverride: Int? = null,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val textMeasurer = rememberTextMeasurer()
    val widthPx = with(density) { sPx(260).dp.roundToPx() }
    val lineHeightPx = with(density) { (PostTextLineHeightDp * density.density).roundToInt() }
    val lineHeightSp = with(density) { lineHeightPx.toSp() }
    val toggleLineHeightPx = with(density) {
        (ToggleLineHeightDp * density.density).roundToInt()
    }
    val toggleLineHeightSp = with(density) { toggleLineHeightPx.toSp() }
    val textStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.grayLight,
        letterSpacing = 0.45,
        includeFontPadding = false,
        lineHeightStyle = LineHeightStyle(
            LineHeightStyle.Alignment.Center,
            LineHeightStyle.Trim.None,
        ),
    ).copy(lineHeight = lineHeightSp)
    val toggleStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = palette.greenLight,
        letterSpacing = 0.42,
        includeFontPadding = false,
        lineHeightStyle = LineHeightStyle(
            LineHeightStyle.Alignment.Center,
            LineHeightStyle.Trim.None,
        ),
    ).copy(lineHeight = toggleLineHeightSp)
    val postShiftPx = with(density) { PostTextCompensationDp.dp.toPx() }
    val toggleShiftPx = with(density) { ToggleCompensationDp.dp.toPx() }

    val layoutText = remember(text) { trimTrailingEmptyPostLines(text) }
    val collapsedLines = collapsedLinesOverride ?: if (hasMedia) 4 else 8
    val fullLayout = remember(layoutText, widthPx, textStyle) {
        textMeasurer.measure(
            text = layoutText,
            style = textStyle,
            constraints = Constraints(maxWidth = widthPx),
            maxLines = Int.MAX_VALUE,
        )
    }
    val lineEnds = remember(fullLayout) {
        (0 until fullLayout.lineCount).map { fullLayout.getLineEnd(it) }
    }
    val expandable = lineEnds.size > collapsedLines
    var expanded by remember(postUuid) { mutableStateOf(false) }
    val collapsedText = remember(layoutText, lineEnds, collapsedLines) {
        truncatePostText(layoutText, lineEnds, collapsedLines)
    }
    val displayText = if (expanded || collapsedText == null) layoutText else collapsedText
    val displayLayout = if (expanded || collapsedText == null) {
        fullLayout
    } else {
        remember(displayText, widthPx, textStyle) {
            textMeasurer.measure(
                text = displayText,
                style = textStyle,
                constraints = Constraints(maxWidth = widthPx),
                maxLines = Int.MAX_VALUE,
            )
        }
    }
    val clipHeightPx = displayLayout.lineCount * lineHeightPx

    Column(modifier = modifier) {
        Text(
            text = displayText,
            modifier = Modifier
                .fillMaxWidth()
                .graphicsLayer { translationY = postShiftPx }
                .layout { measurable, constraints ->
                    val placeable = measurable.measure(constraints)
                    layout(placeable.width, clipHeightPx) { placeable.place(0, 0) }
                },
            style = textStyle,
        )
        if (expandable) {
            Box(
                modifier = Modifier
                    .padding(top = sPx(25).dp)
                    .floraClickable(
                        role = Role.Button,
                        onClick = { expanded = !expanded }
                    )
                    .semantics {
                        contentDescription = strings.get(
                            if (expanded) "mobile.feed.collapse_a11y" else "mobile.feed.expand_a11y",
                        )
                    },
            ) {
                Text(
                    text = strings.get(if (expanded) "mobile.feed.collapse" else "mobile.feed.expand"),
                    modifier = Modifier
                        .graphicsLayer { translationY = toggleShiftPx }
                        .layout { measurable, constraints ->
                            val placeable = measurable.measure(constraints)
                            layout(placeable.width, toggleLineHeightPx) { placeable.place(0, 0) }
                        },
                    style = toggleStyle,
                    maxLines = 1,
                )
            }
        }
    }
}

/**
 * RN `FeedPostImages` placeholder: a single photo sized from its ratio
 * (`computeSingleImageSize`), a 2-cell collage (127×210 dp cells, 5 dp gap)
 * or the default 260×260 dp block for other counts. Real FRC decode is P3
 * media scope; every cell is a button opening the lightbox at its index.
 */
@Composable
private fun FeedPostMedia(
    imageUuids: List<String>,
    singleImageRatio: Float?,
    imageStore: FloraImageStore?,
    contentDescription: String,
    onImageClick: ((Int) -> Unit)?,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val cellShape = RoundedCornerShape(sPx(10).dp)
    if (imageUuids.size == 2) {
        val gapDp = FeedFixture.AfterScrollMediaCollageGapDp
        val bitmaps = imageUuids.map { uuid -> rememberPostImageBitmap(imageStore, uuid) }
        BoxWithConstraints(modifier = modifier.fillMaxWidth()) {
            val cellWidthDp = feedCollageCellWidthDp(
                totalWidthDp = maxWidth.value,
                columns = 2,
                gapDp = gapDp,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(gapDp.dp)) {
                repeat(2) { index ->
                    FeedMediaCell(
                        widthDp = cellWidthDp,
                        heightDp = FeedFixture.AfterScrollMediaCollageCellHeightDp,
                        shape = cellShape,
                        color = palette.overlay(0.05f),
                        contentDescription = contentDescription,
                        bitmap = bitmaps.getOrNull(index),
                        onClick = onImageClick?.let { click -> { click(index) } },
                    )
                }
            }
        }
        return
    }
    val bitmap = rememberPostImageBitmap(imageStore, imageUuids.firstOrNull())
    val effectiveRatio = singleImageRatio ?: bitmap?.let { loaded ->
        if (loaded.height > 0) loaded.width.toFloat() / loaded.height.toFloat() else null
    }
    BoxWithConstraints(modifier = modifier.fillMaxWidth()) {
        val size = feedSingleImageSizeDp(
            containerWidthDp = maxWidth.value,
            ratio = effectiveRatio,
            density = density.density,
        )
        FeedMediaCell(
            widthDp = size.widthDp,
            heightDp = size.heightDp,
            shape = cellShape,
            color = palette.overlay(0.05f),
            contentDescription = contentDescription,
            bitmap = bitmap,
            onClick = onImageClick?.let { click -> { click(0) } },
        )
    }
}

@Composable
private fun FeedMediaCell(
    widthDp: Float,
    heightDp: Float,
    shape: RoundedCornerShape,
    color: Color,
    contentDescription: String,
    onClick: (() -> Unit)?,
    bitmap: Bitmap? = null,
) {
    Box(
        modifier = Modifier
            .size(width = widthDp.dp, height = heightDp.dp)
            .clip(shape)
            .background(color)
            .then(
                if (onClick != null) {
                    Modifier
                        .floraClickable(
                            role = Role.Button,
                            onClick = onClick
                        )
                        .semantics { this.contentDescription = contentDescription }
                } else {
                    Modifier
                },
            ),
    ) {
        if (bitmap != null) {
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.matchParentSize(),
            )
        }
    }
}

/** RN `PostCard` video pill placeholder for video posts. */
@Composable
private fun FeedVideoPill(status: String, strings: FloraStrings) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = Modifier
            .padding(top = sPx(10).dp, bottom = sPx(15).dp)
            .clip(RoundedCornerShape(999.dp))
            .border(1.dp, palette.overlay(0.28f), RoundedCornerShape(999.dp))
            .background(palette.overlay(0.08f))
            .padding(horizontal = sPx(11).dp, vertical = sPx(7).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(7).dp),
    ) {
        Ionicon(
            name = "play-circle-outline",
            size = sPx(16).sp,
            color = palette.greenLight,
        )
        Text(
            text = "${strings.get("mobile.common.video")} · $status",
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

@Composable
private fun FeedActionsBar(
    post: FeedPost,
    engagement: FeedEngagementSnapshot,
    timeLabel: String,
    strings: FloraStrings,
    likePending: Boolean,
    repostPending: Boolean,
    commentsOpen: Boolean,
    onToggleLike: () -> Unit,
    onToggleRepost: () -> Unit,
    onToggleComments: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val countStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.0,
        includeFontPadding = false,
    ).copy(fontFeatureSettings = "tnum")
    val timeStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.39,
        includeFontPadding = false,
    )
    val countShiftPx = with(density) { ActionCountCompensationDp.dp.toPx() }
    val timeShiftPx = with(density) { TimeCompensationDp.dp.toPx() }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = sPx(20).dp)
            .height(sPx(28).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(sPx(50).dp)) {
            FeedAction(
                icon = FeedIcons.heart(engagement.liked),
                tint = if (engagement.liked) palette.signal else palette.gray,
                count = formatCompactCount(engagement.likesCount),
                countColor = palette.gray,
                countStyle = countStyle,
                countShiftPx = countShiftPx,
                contentDescription = strings.get("mobile.feed.like_a11y"),
                enabled = !likePending,
                onClick = onToggleLike,
            )
            FeedAction(
                icon = FeedIcons.comment,
                tint = if (commentsOpen) palette.greenLight else palette.gray,
                count = formatCompactCount(post.commentCount),
                countColor = if (commentsOpen) palette.greenLight else palette.gray,
                countStyle = countStyle,
                countShiftPx = countShiftPx,
                contentDescription = strings.get("mobile.feed.comment_a11y"),
                onClick = onToggleComments,
            )
            FeedAction(
                icon = FeedIcons.repost,
                tint = if (engagement.reposted) palette.greenLight else palette.gray,
                count = formatCompactCount(engagement.repostsCount),
                countColor = if (engagement.reposted) palette.greenLight else palette.gray,
                countStyle = countStyle,
                countShiftPx = countShiftPx,
                contentDescription = strings.get("mobile.feed.repost_a11y"),
                enabled = !repostPending,
                onClick = onToggleRepost,
            )
        }
        if (timeLabel.isNotEmpty()) {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .padding(start = sPx(15).dp),
                contentAlignment = Alignment.CenterEnd,
            ) {
                Text(
                    text = timeLabel,
                    modifier = Modifier
                        .graphicsLayer { translationY = timeShiftPx }
                        .rnTrimTrailingTrackingPx(),
                    style = timeStyle,
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun FeedAction(
    icon: ImageVector,
    tint: Color,
    count: String,
    countColor: Color,
    countStyle: TextStyle,
    countShiftPx: Float,
    contentDescription: String,
    enabled: Boolean = true,
    onClick: () -> Unit,
) {
    val density = LocalDensity.current
    val countX = with(density) { sPx(23).dp.roundToPx() }
    Box(
        modifier = Modifier
            .width(sPx(18).dp)
            .height(sPx(28).dp)
            .floraClickable(
                enabled = enabled,
                role = Role.Button,
                onClick = onClick
            )
            .semantics { this.contentDescription = contentDescription },
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = tint,
            modifier = Modifier
                .size(sPx(18).dp)
                .align(Alignment.Center),
        )
        Box(
            modifier = Modifier
                .fillMaxSize()
                .layout { measurable, constraints ->
                    val placeable = measurable.measure(Constraints())
                    val y = (constraints.maxHeight - placeable.height) / 2
                    layout(constraints.maxWidth, constraints.maxHeight) {
                        placeable.place(countX, y)
                    }
                },
        ) {
            Text(
                text = count,
                modifier = Modifier.graphicsLayer { translationY = countShiftPx },
                style = countStyle.copy(color = countColor),
                maxLines = 1,
            )
        }
    }
}

/**
 * RN flex margins for a column child with a negative top margin (the post
 * text cap trim): the block is drawn at [top] while the flow keeps the reduced
 * height, matching RN's margin-top/margin-bottom pair.
 */
internal fun Modifier.feedVerticalMargins(top: androidx.compose.ui.unit.Dp, bottom: androidx.compose.ui.unit.Dp): Modifier =
    layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        val topPx = top.roundToPx()
        val bottomPx = bottom.roundToPx()
        val flowHeight = (placeable.height + topPx + bottomPx).coerceAtLeast(0)
        layout(placeable.width, flowHeight) {
            placeable.place(0, topPx)
        }
    }

/** RN `feedPostAuthor.avatarUuid`: community avatar on community posts, author avatar otherwise. */
internal fun feedAvatarUuid(post: FeedPost): String? =
    if (!post.communityName.isNullOrEmpty()) {
        post.communityAvatarUuid
    } else {
        post.authorAvatarUuid?.takeIf { !post.authorAccountBlocked }
    }

/** RN `communityInitials`: two-letter fallback chain from a community name. */
internal fun feedCommunityInitials(communityName: String): String {
    val trimmed = communityName.trim()
    return when {
        trimmed.length >= 2 -> trimmed.take(2).uppercase()
        trimmed.length == 1 -> "${trimmed.uppercase()}?"
        else -> "?"
    }
}

/** RN `communityInitials` for community posts and `profileInitials` otherwise. */
internal fun feedAvatarInitials(post: FeedPost): String {
    val community = post.communityName
    if (!community.isNullOrEmpty()) return feedCommunityInitials(community)
    return feedProfileInitials(post.authorDisplayName, post.authorUsername)
}

/** RN `profileInitials`: two-letter fallback chain from display name and handle. */
internal fun feedProfileInitials(displayName: String, username: String): String {
    val display = displayName.trim()
    val handle = normalizedFeedHandle(username)
    val handleOk = isRenderableFeedHandle(username)
    return when {
        display.length >= 2 -> display.take(2).uppercase()
        display.length == 1 -> (display + if (handleOk) handle.first().toString() else "?").take(2).uppercase()
        !handleOk -> "?"
        handle.length >= 2 -> handle.take(2).uppercase()
        handle.length == 1 -> handle.first().uppercaseChar().toString() + "?"
        else -> "?"
    }
}

/** RN `profileDisplayName`: display name, then renderable handle, then «Профиль». */
internal fun feedProfileDisplayName(displayName: String, username: String): String {
    val display = displayName.trim()
    if (display.isNotEmpty()) return display
    return if (isRenderableFeedHandle(username)) {
        normalizedFeedHandle(username)
    } else {
        "Профиль"
    }
}

internal fun feedAuthorLabel(post: FeedPost): String {
    val community = post.communityName
    if (!community.isNullOrEmpty()) return community
    return feedProfileDisplayName(post.authorDisplayName, post.authorUsername)
}

internal fun feedShowHandle(post: FeedPost): Boolean = post.communityName.isNullOrEmpty()

internal fun feedFormatAtHandle(username: String): String =
    if (!isRenderableFeedHandle(username)) "@…" else "@${normalizedFeedHandle(username)}"

private fun normalizedFeedHandle(username: String): String =
    stripLeadingAt(username.trim())

private fun isRenderableFeedHandle(username: String): Boolean {
    val handle = normalizedFeedHandle(username)
    if (handle.length < 2) return false
    if (handle.all { it == '_' }) return false
    return true
}
