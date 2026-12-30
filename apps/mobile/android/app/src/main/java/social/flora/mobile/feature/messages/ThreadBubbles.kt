package social.flora.mobile.feature.messages

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Build
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.FloraPalette
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.media.FloraImageStore
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle
import kotlin.math.ceil
import kotlin.math.roundToInt

/** RN `ReactTextView` metrics: typeface weight, tracking, line boxes in px. */
internal class ThreadTextMeasurer(val densityScale: Float) {
    // `TextPaint` exposes its own `density` field (defaults to 1), so the paint
    // text sizes use the renamed outer scale explicitly.
    private val bodyPaint: TextPaint = TextPaint(
        Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG,
    ).apply {
        typeface = threadBodyTypeface()
        textSize = THREAD_BUBBLE_FONT_SIZE * densityScale
        letterSpacing = 0.45f / THREAD_BUBBLE_FONT_SIZE.toFloat()
    }
    private val timePaint: TextPaint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = Typeface.create(Typeface.SANS_SERIF, Typeface.NORMAL)
        textSize = THREAD_BUBBLE_TIME_FONT_SIZE * densityScale
        letterSpacing = 0f
    }

    /** Wraps body like RN StaticLayout and returns visual line text + widths in dp. */
    @SuppressLint("WrongConstant") // Layout.BREAK_STRATEGY_* equals LineBreaker.BREAK_STRATEGY_* (API 29 annotation).
    fun measureBodyLines(text: String, maxWidthDp: Float): List<ThreadMeasuredLine> {
        if (text.isEmpty()) return emptyList()
        val maxWidthPx = (maxWidthDp * densityScale).roundToInt().coerceAtLeast(1)
        val layout = StaticLayout.Builder.obtain(text, 0, text.length, bodyPaint, maxWidthPx)
            .setAlignment(Layout.Alignment.ALIGN_NORMAL)
            .setIncludePad(false)
            .setLineSpacing(0f, 1f)
            .setBreakStrategy(Layout.BREAK_STRATEGY_HIGH_QUALITY)
            .setHyphenationFrequency(Layout.HYPHENATION_FREQUENCY_NONE)
            .build()
        val out = ArrayList<ThreadMeasuredLine>(layout.lineCount)
        for (index in 0 until layout.lineCount) {
            val start = layout.getLineStart(index)
            val end = layout.getLineEnd(index)
            val lineText = text.substring(start, end).trimEnd()
            // RN `FontMetricsUtil` reports `getLineMax` for newline-terminated
            // lines (the trailing newline is part of the line box) and
            // `getLineWidth` otherwise; Yoga then ceils the text node to a
            // whole physical pixel.
            val widthPx = if (end > start && text[end - 1] == '\n') {
                layout.getLineMax(index)
            } else {
                layout.getLineWidth(index)
            }
            out.add(ThreadMeasuredLine(lineText, ceilPx(widthPx) / densityScale))
        }
        return out
    }

    /** Single-line time label width in dp (RN `onTextLayout` first line width). */
    fun measureTimeWidthDp(label: String): Float {
        if (label.isEmpty()) return 0f
        return ceilPx(Layout.getDesiredWidth(label, timePaint)) / densityScale
    }

    private fun ceilPx(valuePx: Float): Int = ceil(valuePx.toDouble() - 1e-3).toInt()

    private fun threadBodyTypeface(): Typeface = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
        Typeface.create(Typeface.SANS_SERIF, 300, false)
    } else {
        Typeface.create("sans-serif-light", Typeface.NORMAL)
    }
}

@Composable
internal fun rememberThreadTextMeasurer(): ThreadTextMeasurer {
    val density = LocalDensity.current.density
    return remember(density) { ThreadTextMeasurer(density) }
}

@Composable
internal fun ThreadMessageRowItem(
    row: ThreadRow,
    peer: ThreadPeer,
    copy: ThreadCopy,
    language: String,
    nowMillis: Long,
    screenWidthDp: Float,
    measurer: ThreadTextMeasurer,
    imageStore: FloraImageStore? = null,
    playingVoiceId: String? = null,
    onBubbleClick: (ThreadMessage) -> Unit = {},
    onVoicePlay: (ThreadMessage) -> Unit = {},
    onBubbleRect: (String, Rect) -> Unit = { _, _ -> },
) {
    val palette = LocalFloraPalette.current
    val message = row.message
    val body = threadBubbleBody(message, copy)
    val hasCaption = threadBubbleHasCaption(message, copy)
    val delivery = threadDeliveryState(message)
    val baseTimeLabel = remember(message.createdAt, nowMillis, language, copy.yesterday) {
        formatThreadBubbleTime(
            iso = message.createdAt,
            nowMillis = nowMillis,
            language = language,
            yesterdayLabel = copy.yesterday,
        )
    }
    val timeLabel = if (message.edited) "$baseTimeLabel · ${copy.editedLabel}" else baseTimeLabel
    val timeWidthDp = remember(timeLabel, measurer) { measurer.measureTimeWidthDp(timeLabel) }
    val hasReplyQuote = message.replyTo != null
    val singlePhotoBitmap = rememberThreadImageBitmap(
        imageStore = imageStore,
        block = if (message.kind == ThreadMessageKind.PHOTO) {
            message.images.singleOrNull()
        } else {
            null
        },
    )
    val layout = remember(
        message,
        screenWidthDp,
        body,
        hasCaption,
        timeWidthDp,
        delivery,
        hasReplyQuote,
        measurer,
        singlePhotoBitmap?.width,
        singlePhotoBitmap?.height,
    ) {
        val ctx = ThreadBubbleContext(
            screenWidthDp = screenWidthDp,
            isFromMe = message.isFromMe,
            showPeerAvatar = false,
            isPeerIndented = !message.isFromMe,
        )
        val hasReceipt = delivery != null
        when {
            message.kind == ThreadMessageKind.PHOTO && message.images.size >= 2 -> {
                val captionLines = if (hasCaption) {
                    measurer.measureBodyLines(body, ctx.maxPhotoCaptionInnerDp)
                } else {
                    null
                }
                layoutThreadCollageBubble(
                    ctx = ctx,
                    imageCount = message.images.size,
                    captionLines = captionLines,
                    timeLabelWidthDp = timeWidthDp,
                    hasReceipt = hasReceipt,
                    hasReplyQuote = hasReplyQuote,
                )
            }

            message.kind == ThreadMessageKind.PHOTO && message.hasImages -> {
                val captionLines = if (hasCaption) {
                    measurer.measureBodyLines(body, ctx.maxPhotoCaptionInnerDp)
                } else {
                    null
                }
                layoutThreadPhotoBubble(
                    ctx = ctx,
                    imageRatio = singlePhotoBitmap?.let { bitmap ->
                        if (bitmap.height > 0) {
                            bitmap.width.toFloat() / bitmap.height.toFloat()
                        } else {
                            message.photoRatio
                        }
                    } ?: message.photoRatio,
                    captionLines = captionLines,
                    timeLabelWidthDp = timeWidthDp,
                    hasReceipt = hasReceipt,
                    hasReplyQuote = hasReplyQuote,
                )
            }

            message.kind == ThreadMessageKind.VOICE && message.hasVoice -> {
                val captionLines = if (hasCaption) {
                    measurer.measureBodyLines(body, ctx.maxVoiceCaptionInnerDp)
                } else {
                    null
                }
                layoutThreadVoiceBubble(
                    ctx = ctx,
                    captionLines = captionLines,
                    timeLabelWidthDp = timeWidthDp,
                    hasReceipt = hasReceipt,
                    hasReplyQuote = hasReplyQuote,
                )
            }

            else -> {
                val lines = if (hasCaption) {
                    measurer.measureBodyLines(body, ctx.maxTextBubbleInnerWidthDp)
                } else {
                    emptyList()
                }
                layoutThreadTextBubble(
                    ctx = ctx,
                    lines = lines,
                    timeLabelWidthDp = timeWidthDp,
                    hasReceipt = hasReceipt,
                    hasReplyQuote = hasReplyQuote,
                )
            }
        }
    }
    val placements = remember(layout) { resolveThreadBubblePlacements(layout) }
    val peerDisplayName = threadPeerDisplayName(peer, copy.peerFallback)
    val peerInitials = remember(peerDisplayName, peer.username) {
        feedProfileInitials(peerDisplayName, peer.username)
    }
    val bubble: @Composable () -> Unit = {
        ThreadBubble(
            message = message,
            layout = layout,
            placements = placements,
            delivery = delivery,
            timeLabel = timeLabel,
            palette = palette,
            copy = copy,
            imageStore = imageStore,
            singleImageBitmap = singlePhotoBitmap,
            playingVoice = playingVoiceId == message.id,
            onMenu = { onBubbleClick(message) },
            onVoicePlay = { onVoicePlay(message) },
            onRect = { rect -> onBubbleRect(message.id, rect) },
        )
    }

    Column(modifier = Modifier.fillMaxWidth()) {
        if (message.isFromMe) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = THREAD_GRID_DP.dp),
                contentAlignment = Alignment.TopEnd,
            ) {
                bubble()
            }
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = THREAD_GRID_DP.dp),
                verticalAlignment = Alignment.Bottom,
            ) {
                Box(modifier = Modifier.size(THREAD_PEER_AVATAR_DP.dp)) {
                    if (row is ThreadRow.Peer && row.isGroupTail) {
                        FeedAvatar(
                            initials = peerInitials,
                            avatarSizeDp = THREAD_PEER_AVATAR_DP.roundToInt(),
                            avatarUuid = peer.avatarUuid?.takeIf { !peer.accountBlocked },
                            imageStore = imageStore,
                        )
                    }
                }
                Spacer(Modifier.width(THREAD_GRID_DP.dp))
                Box(
                    modifier = Modifier.weight(1f),
                    contentAlignment = Alignment.TopStart,
                ) {
                    bubble()
                }
            }
        }
        Spacer(Modifier.height(THREAD_BUBBLE_ROW_GAP_DP.dp))
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ThreadBubble(
    message: ThreadMessage,
    layout: ThreadBubbleLayout,
    placements: ThreadBubblePlacements,
    delivery: ThreadDeliveryState?,
    timeLabel: String,
    palette: FloraPalette,
    copy: ThreadCopy,
    imageStore: FloraImageStore?,
    singleImageBitmap: Bitmap?,
    playingVoice: Boolean,
    onMenu: () -> Unit,
    onVoicePlay: () -> Unit,
    onRect: (Rect) -> Unit,
) {
    val strings = LocalFloraStrings.current
    val shape = remember(message.isFromMe) { threadBubbleShape(message.isFromMe) }
    val isPhotoMessage = message.kind == ThreadMessageKind.PHOTO && message.hasImages
    val isPhotoOnly = isPhotoMessage && layout.lines.isEmpty()
    val isCollageCaption = layout.isCollage && layout.lines.isNotEmpty()
    val isBarePhoto = isPhotoMessage && (layout.lines.isEmpty() || layout.isCollage)
    val bubbleColor = if (message.isFromMe) palette.greenDark else palette.messagesBubbleThemBg
    val bodyColor = if (message.isFromMe) palette.whiteTemplate else palette.messagesBubbleThemText
    val timeColor = if (message.isFromMe) {
        palette.whiteTemplate.copy(alpha = THREAD_BUBBLE_TIME_OPACITY)
    } else {
        palette.messagesBubbleThemTime.copy(alpha = THREAD_BUBBLE_TIME_OPACITY)
    }
    val a11y = buildString {
        append(timeLabel)
        if (message.isFromMe && delivery != null) {
            append(", ")
            append(
                when (delivery) {
                    ThreadDeliveryState.READ -> copy.receiptRead
                    ThreadDeliveryState.SENT -> copy.receiptSent
                    ThreadDeliveryState.SENDING -> copy.receiptSending
                    ThreadDeliveryState.FAILED -> copy.failedSend
                },
            )
        }
    }
    val baseModifier = Modifier
        .width(layout.widthDp.dp)
        .height(layout.heightDp.dp)
        .then(
            if (isBarePhoto) {
                Modifier
            } else {
                Modifier.shadow(elevation = 1.dp, shape = shape, clip = false)
            },
        )
        .clip(if (isCollageCaption) RoundedCornerShape(0.dp) else shape)
        .background(if (isBarePhoto) Color.Transparent else bubbleColor)
        .onGloballyPositioned { onRect(it.boundsInRoot()) }
        .semantics { contentDescription = a11y }
        .combinedClickable(
            interactionSource = null,
            indication = null,
            role = Role.Button,
            onClick = onMenu,
            onLongClick = onMenu,
        )
    Box(modifier = baseModifier) {
        val quoteHeight = layout.replyQuoteHeightDp
        val quoteY = when {
            layout.isVoiceOnly -> THREAD_VOICE_ONLY_PADDING_V_DP
            isPhotoMessage -> 0f
            message.kind == ThreadMessageKind.VOICE -> 6f
            else -> THREAD_BUBBLE_PADDING_V_DP
        }
        val reply = message.replyTo
        if (reply != null) {
            ThreadReplyQuote(
                reply = reply,
                isFromMe = message.isFromMe,
                strings = strings,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 15.dp)
                    .padding(top = quoteY.dp),
            )
        }
        if (isPhotoMessage) {
            val mediaModifier = Modifier
                .fillMaxWidth()
                .height(layout.imageHeightDp.dp)
                .offset(y = quoteHeight.dp)
                .then(
                    if (isCollageCaption) {
                        Modifier.clip(
                            RoundedCornerShape(
                                topStart = sPx(12).dp,
                                topEnd = sPx(12).dp,
                            ),
                        )
                    } else {
                        Modifier
                    },
                )
            Box(modifier = mediaModifier) {
                if (layout.isCollage) {
                    ThreadImageCollage(
                        widthDp = layout.widthDp,
                        imageCount = message.images.size,
                        images = message.images,
                        imageStore = imageStore,
                        contentDescription = copy.photo,
                    )
                } else {
                    if (singleImageBitmap != null) {
                        Image(
                            bitmap = singleImageBitmap.asImageBitmap(),
                            contentDescription = copy.photo,
                            contentScale = ContentScale.Crop,
                            modifier = Modifier.matchParentSize(),
                        )
                    } else {
                        Box(
                            modifier = Modifier
                                .matchParentSize()
                                .background(palette.overlay(0.08f)),
                        )
                    }
                }
            }
            if (isCollageCaption) {
                Box(
                    modifier = Modifier
                        .offset(y = (quoteHeight + layout.imageHeightDp).dp)
                        .fillMaxWidth()
                        .height(layout.captionHeightDp.dp)
                        .clip(threadPhotoCaptionShape(message.isFromMe))
                        .background(bubbleColor),
                )
            }
            if (isPhotoOnly) {
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomEnd)
                        .padding(end = 10.dp, bottom = 10.dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(Color.Black.copy(alpha = 0.45f))
                        .padding(horizontal = 10.dp, vertical = 1.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = timeLabel,
                            style = rnTextStyle(
                                fontSize = THREAD_BUBBLE_TIME_FONT_SIZE,
                                weight = FontWeight.Normal,
                                color = Color(0xFFF2F4F6).copy(alpha = 0.96f),
                                lineHeight = 18,
                                includeFontPadding = false,
                            ),
                            maxLines = 1,
                            softWrap = false,
                        )
                        if (delivery != null) {
                            ThreadReadReceipt(
                                state = delivery,
                                modifier = Modifier.padding(start = 2.dp),
                            )
                        }
                    }
                }
            }
        }
        if (layout.isVoiceOnly) {
            ThreadVoiceMessageCard(
                durationMs = message.voiceDurationMs ?: 0L,
                waveform = message.voiceWaveform,
                isFromMe = message.isFromMe,
                playing = playingVoice,
                strings = strings,
                onTogglePlay = onVoicePlay,
                timeLabel = timeLabel,
                receipt = delivery,
                showTime = true,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 15.dp)
                    .padding(top = (quoteHeight + THREAD_VOICE_ONLY_PADDING_V_DP).dp),
            )
        } else if (message.kind == ThreadMessageKind.VOICE) {
            ThreadVoiceMessageCard(
                durationMs = message.voiceDurationMs ?: 0L,
                waveform = message.voiceWaveform,
                isFromMe = message.isFromMe,
                playing = playingVoice,
                strings = strings,
                onTogglePlay = onVoicePlay,
                showTime = false,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 15.dp)
                    .padding(top = (quoteHeight + 6f).dp),
            )
        }
        if (!layout.isVoiceOnly && !isPhotoOnly) {
            placements.lines.forEach { line ->
                ThreadBodyLineText(
                    text = line.text,
                    color = bodyColor,
                    modifier = Modifier.offset(x = line.xDp.dp, y = line.yDp.dp),
                )
            }
            if (timeLabel.isNotEmpty()) {
                ThreadTimeText(
                    text = timeLabel,
                    color = timeColor,
                    modifier = Modifier.offset(
                        x = placements.timeXDp.dp,
                        y = (placements.metaRowTopDp + placements.timeShiftYDp).dp,
                    ),
                )
            }
            val receiptX = placements.receiptXDp
            if (delivery != null && receiptX != null) {
                ThreadReadReceipt(
                    state = delivery,
                    modifier = Modifier.offset(
                        x = receiptX.dp,
                        y = (placements.metaRowTopDp + (THREAD_META_MIN_HEIGHT_DP - THREAD_RECEIPT_HEIGHT_DP) / 2f).dp,
                    ),
                )
            }
        }
    }
}

private fun threadBubbleShape(isFromMe: Boolean): RoundedCornerShape = if (isFromMe) {
    RoundedCornerShape(
        topStart = THREAD_BUBBLE_RADIUS_DP.dp,
        topEnd = THREAD_BUBBLE_RADIUS_DP.dp,
        bottomEnd = THREAD_BUBBLE_TAIL_RADIUS_DP.dp,
        bottomStart = THREAD_BUBBLE_RADIUS_DP.dp,
    )
} else {
    RoundedCornerShape(
        topStart = THREAD_BUBBLE_RADIUS_DP.dp,
        topEnd = THREAD_BUBBLE_RADIUS_DP.dp,
        bottomEnd = THREAD_BUBBLE_RADIUS_DP.dp,
        bottomStart = THREAD_BUBBLE_TAIL_RADIUS_DP.dp,
    )
}

/** Collage caption block: square top seam, bubble coloured bottom + tail. */
private fun threadPhotoCaptionShape(isFromMe: Boolean): RoundedCornerShape = if (isFromMe) {
    RoundedCornerShape(
        topStart = 0.dp,
        topEnd = 0.dp,
        bottomEnd = THREAD_BUBBLE_TAIL_RADIUS_DP.dp,
        bottomStart = THREAD_BUBBLE_RADIUS_DP.dp,
    )
} else {
    RoundedCornerShape(
        topStart = 0.dp,
        topEnd = 0.dp,
        bottomEnd = THREAD_BUBBLE_RADIUS_DP.dp,
        bottomStart = THREAD_BUBBLE_TAIL_RADIUS_DP.dp,
    )
}

@Composable
private fun ThreadBodyLineText(
    text: String,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val shiftPx = with(density) { THREAD_BODY_TEXT_SHIFT_DP.dp.toPx() }
    Text(
        text = text,
        modifier = modifier.graphicsLayer { translationY = shiftPx },
        style = rnTextStyle(
            fontSize = THREAD_BUBBLE_FONT_SIZE,
            weight = FontWeight.Light,
            color = color,
            letterSpacing = 0.45,
            lineHeight = THREAD_BUBBLE_LINE_HEIGHT_DP.roundToInt(),
            includeFontPadding = false,
        ),
        maxLines = 1,
        softWrap = false,
    )
}

@Composable
private fun ThreadTimeText(
    text: String,
    color: Color,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    val shiftPx = with(density) { THREAD_TIME_TEXT_SHIFT_DP.dp.toPx() }
    Text(
        text = text,
        modifier = modifier.graphicsLayer { translationY = shiftPx },
        style = rnTextStyle(
            fontSize = THREAD_BUBBLE_TIME_FONT_SIZE,
            weight = FontWeight.Normal,
            color = color,
            letterSpacing = 0.0,
            lineHeight = THREAD_BUBBLE_TIME_LINE_HEIGHT_DP.roundToInt(),
            includeFontPadding = false,
        ),
        maxLines = 1,
        softWrap = false,
    )
}

/** RN `ChatMessageReadReceipt` inside inline meta: 18×15 slot, 10 dp inset. */
@Composable
internal fun ThreadReadReceipt(
    state: ThreadDeliveryState,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val sentShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    val sentColor = Color(0xF2, 0xF4, 0xF6).copy(alpha = 0.78f)
    val slot = Modifier.size(
        width = THREAD_RECEIPT_WIDTH_DP.dp,
        height = THREAD_RECEIPT_HEIGHT_DP.dp,
    )
    when (state) {
        ThreadDeliveryState.SENDING -> Box(
            modifier = modifier
                .then(slot)
                .graphicsLayer { alpha = 0.82f },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "time-outline",
                size = THREAD_RECEIPT_SENDING_SIZE_SP.sp,
                color = sentColor,
                modifier = Modifier.graphicsLayer { translationX = sentShiftPx },
            )
        }

        ThreadDeliveryState.SENT -> Box(
            modifier = modifier
                .then(slot)
                .graphicsLayer { alpha = 0.82f },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "checkmark",
                size = THREAD_RECEIPT_CHECK_SIZE_SP.sp,
                color = sentColor,
                modifier = Modifier.graphicsLayer { translationX = sentShiftPx },
            )
        }

        ThreadDeliveryState.READ -> Box(modifier = modifier.then(slot)) {
            Ionicon(
                name = "checkmark",
                size = THREAD_RECEIPT_CHECK_SIZE_SP.sp,
                color = palette.greenLight,
                modifier = Modifier.align(Alignment.CenterStart),
            )
            Ionicon(
                name = "checkmark",
                size = THREAD_RECEIPT_CHECK_SIZE_SP.sp,
                color = palette.greenLight,
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .offset(x = THREAD_RECEIPT_READ_OFFSET_DP.dp),
            )
        }

        ThreadDeliveryState.FAILED -> Box(
            modifier = modifier.then(slot),
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "alert-circle-outline",
                size = THREAD_RECEIPT_CHECK_SIZE_SP.sp,
                color = MessagesDangerText,
            )
        }
    }
}
