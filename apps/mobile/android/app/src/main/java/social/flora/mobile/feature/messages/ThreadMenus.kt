package social.flora.mobile.feature.messages

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.Ionicon
import social.flora.ui.LocalFloraReduceMotion
import social.flora.ui.rnTextStyle
import social.flora.ui.shouldSkipFloraMotion

internal const val THREAD_GROUP_MAX_MEMBERS: Int = 128

private val ThreadMenuDanger: Color = Color(0xFFF6A8A8)
private val ThreadReportScrim: Color = Color.Black.copy(alpha = 0.55f)

// ---------------------------------------------------------------------------
// RN `chat_more_menu.tsx`
// ---------------------------------------------------------------------------

@Composable
internal fun ThreadChatMoreMenu(
    isGroup: Boolean,
    isMuted: Boolean,
    isArchived: Boolean,
    strings: FloraStrings,
    onClose: () -> Unit,
    onSearch: () -> Unit,
    onMedia: () -> Unit,
    onPinned: () -> Unit,
    onMuteForever: () -> Unit,
    onMuteTemporary: () -> Unit,
    onUnmute: () -> Unit,
    onSafetyNumber: () -> Unit,
    onArchive: () -> Unit,
    onUnarchive: () -> Unit,
    onDelete: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val shape = RoundedCornerShape(sPx(12).dp)
    var muteSubmenuOpen by remember { mutableStateOf(false) }
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(Color.Black.copy(alpha = 0.01f))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onClose,
                )
                .semantics { contentDescription = strings.get("mobile.chat.menu.close") },
        )
        Column(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(
                    end = sPx(THREAD_CHAT_MENU_END_DP.toInt()).dp,
                    top = statusTop + sPx(THREAD_CHAT_MENU_TOP_OFFSET_DP.toInt()).dp,
                )
                .widthIn(
                    min = sPx(THREAD_CHAT_MENU_MIN_WIDTH_DP.toInt()).dp,
                    max = sPx(THREAD_CHAT_MENU_MAX_WIDTH_DP.toInt()).dp,
                )
                .width(IntrinsicSize.Max)
                .shadow(
                    elevation = 12.dp,
                    shape = shape,
                    clip = false,
                    ambientColor = Color.Black,
                    spotColor = Color.Black,
                )
                .clip(shape)
                .background(palette.bg)
                .border(1.dp, palette.overlay(0.06f), shape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(THREAD_MENU_PANEL_PADDING_DP.dp),
        ) {
            if (isGroup) {
                ThreadChatMenuRow(
                    icon = "archive-outline",
                    label = strings.get(
                        if (isArchived) "mobile.chat.menu.unarchive" else "mobile.chat.menu.archive",
                    ),
                    onClick = {
                        onClose()
                        if (isArchived) onUnarchive() else onArchive()
                    },
                )
                ThreadChatMenuRow(
                    icon = "exit-outline",
                    label = strings.get("mobile.chat.menu.exit_group"),
                    danger = true,
                    onClick = {
                        onClose()
                        onDelete()
                    },
                )
            } else {
                ThreadChatMenuRow(
                    icon = "search-outline",
                    label = strings.get("mobile.chat.menu.search"),
                    onClick = {
                        onClose()
                        onSearch()
                    },
                )
                ThreadChatMenuRow(
                    icon = "images-outline",
                    label = strings.get("mobile.chat.menu.media"),
                    onClick = {
                        onClose()
                        onMedia()
                    },
                )
                ThreadChatMenuRow(
                    icon = "bookmark-outline",
                    label = strings.get("mobile.chat.menu.pinned"),
                    onClick = {
                        onClose()
                        onPinned()
                    },
                )
                ThreadChatMenuRow(
                    icon = "volume-mute-outline",
                    label = strings.get("mobile.chat.menu.mute"),
                    chevron = true,
                    active = muteSubmenuOpen,
                    onClick = { muteSubmenuOpen = !muteSubmenuOpen },
                )
                if (muteSubmenuOpen) {
                    Column(
                        modifier = Modifier
                            .padding(start = sPx(39).dp, bottom = sPx(5).dp),
                        verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                    ) {
                        ThreadChatSubmenuRow(
                            label = strings.get("mobile.chat.menu.mute_forever"),
                            onClick = {
                                onClose()
                                onMuteForever()
                            },
                        )
                        ThreadChatSubmenuRow(
                            label = strings.get("mobile.chat.menu.mute_temporary"),
                            onClick = {
                                onClose()
                                onMuteTemporary()
                            },
                        )
                        ThreadChatSubmenuRow(
                            label = strings.get("mobile.chat.menu.unmute"),
                            disabled = !threadMuteUnmuteEnabled(isMuted),
                            onClick = {
                                if (isMuted) {
                                    onClose()
                                    onUnmute()
                                }
                            },
                        )
                        ThreadChatSubmenuRow(
                            label = strings.get("mobile.chat.menu.settings"),
                            onClick = onClose,
                        )
                    }
                }
                ThreadChatMenuRow(
                    icon = "shield-checkmark-outline",
                    label = strings.get("mobile.chat.menu.safety"),
                    onClick = {
                        onClose()
                        onSafetyNumber()
                    },
                )
                ThreadChatMenuRow(
                    icon = "trash-outline",
                    label = strings.get("mobile.chat.menu.delete_chat"),
                    danger = true,
                    onClick = {
                        onClose()
                        onDelete()
                    },
                )
            }
        }
    }
}

@Composable
private fun ThreadChatMenuRow(
    icon: String,
    label: String,
    onClick: () -> Unit,
    danger: Boolean = false,
    chevron: Boolean = false,
    active: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(THREAD_MENU_ROW_HEIGHT_DP.dp)
            .clip(RoundedCornerShape(sPx(8).dp))
            .background(
                if (active || pressed) palette.overlay(0.06f) else Color.Transparent,
            )
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(10).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(modifier = Modifier.size(sPx(24).dp), contentAlignment = Alignment.Center) {
            Ionicon(
                name = icon,
                size = sPx(18).sp,
                color = if (danger) ThreadMenuDanger else palette.gray,
            )
        }
        Text(
            text = label,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = if (danger) ThreadMenuDanger else palette.overlay(0.9f),
                letterSpacing = 0.42,
                includeFontPadding = false,
            ),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (chevron) {
            Text(
                text = ">",
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Normal,
                    color = palette.gray,
                    includeFontPadding = false,
                ),
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun ThreadChatSubmenuRow(
    label: String,
    onClick: () -> Unit,
    disabled: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(sPx(8).dp))
            .clickable(
                enabled = !disabled,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(10).dp, vertical = 7.5.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = palette.overlay(if (disabled) 0.45f else 0.9f),
                letterSpacing = 0.42,
                includeFontPadding = false,
            ),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

// ---------------------------------------------------------------------------
// RN `message_bubble_more_menu.tsx`
// ---------------------------------------------------------------------------

/** RN `MENU_PANEL_EMERGE_X_PX` (0.5 × fine grid) in the panel's dp units. */
internal const val THREAD_MENU_EMERGE_X_DP: Float = THREAD_MENU_GAP_DP * 0.5f

/** RN `MENU_PANEL_EMERGE_Y_PX` (fine grid + 3) in the panel's dp units. */
internal const val THREAD_MENU_EMERGE_Y_DP: Float = THREAD_MENU_GAP_DP + 3f

/** RN `resolveMenuPanelMotion` entry offset and normalized transform origin. */
data class ThreadBubbleMenuMotion(
    val emergeXDp: Float,
    val emergeYDp: Float,
    val originX: Float,
    val originY: Float,
)

fun threadBubbleMenuMotion(
    placement: ThreadMenuPlacement,
    isFromMe: Boolean,
): ThreadBubbleMenuMotion {
    val emergeX = if (isFromMe) THREAD_MENU_EMERGE_X_DP else -THREAD_MENU_EMERGE_X_DP
    val emergeY = if (placement == ThreadMenuPlacement.BELOW) {
        -THREAD_MENU_EMERGE_Y_DP
    } else {
        THREAD_MENU_EMERGE_Y_DP
    }
    return ThreadBubbleMenuMotion(
        emergeXDp = emergeX,
        emergeYDp = emergeY,
        originX = if (isFromMe) 1f else 0f,
        originY = if (placement == ThreadMenuPlacement.BELOW) 0f else 1f,
    )
}

/** RN panel scale `MENU_SCALE_FROM + (1 − MENU_SCALE_FROM) × progress`. */
fun threadBubbleMenuScale(progress: Float): Float =
    FloraMotion.MENU_SCALE_FROM +
        (1f - FloraMotion.MENU_SCALE_FROM) * progress.coerceIn(0f, 1f)

@Composable
internal fun ThreadBubbleMenuOverlay(
    target: ThreadMessage?,
    anchor: Rect?,
    feedTopPx: Float,
    feedBottomPx: Float,
    screenWidthPx: Float,
    copy: ThreadCopy,
    strings: FloraStrings,
    onClose: () -> Unit,
    onAction: (ThreadBubbleMenuId, ThreadMessage) -> Unit,
) {
    val message = target ?: return
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current.density
    val skipMotion = shouldSkipFloraMotion(LocalFloraReduceMotion.current)
    val scope = rememberCoroutineScope()
    var closing by remember { mutableStateOf(false) }
    val progress = remember { Animatable(if (skipMotion) 1f else 0f) }
    LaunchedEffect(Unit) {
        if (skipMotion) {
            progress.snapTo(1f)
        } else {
            progress.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraMotion.MENU_MOTION_MS,
                    easing = FloraEasing.AuthEnter,
                ),
            )
        }
    }
    val entries = remember(message, copy) {
        threadBubbleMenuEntries(
            isFromMe = message.isFromMe,
            canReplyCopy = threadCanCopy(message, copy),
            canReply = threadCanReply(message, copy),
            canDelete = threadCanDelete(message),
            canReport = threadCanReport(message),
        )
    }
    // Keep the panel mounted through the exit animation: callbacks that close the
    // menu are delivered once progress reaches zero (instant under reduce motion).
    fun dismiss(action: ThreadBubbleMenuId? = null) {
        if (closing) return
        closing = true
        scope.launch {
            if (skipMotion) {
                progress.snapTo(0f)
            } else {
                progress.animateTo(
                    targetValue = 0f,
                    animationSpec = tween(
                        durationMillis = FloraMotion.MENU_MOTION_MS,
                        easing = FloraEasing.Close,
                    ),
                )
            }
            if (action != null) onAction(action, message)
            onClose()
        }
    }
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = { dismiss() },
                )
                .semantics { contentDescription = strings.get("mobile.chat.menu.close") },
        )
        if (anchor != null && density > 0f) {
            val panelHeightDp = threadBubbleMenuHeightDp(entries.size)
            val offsetDp = threadBubbleMenuOffset(
                bubbleLeftDp = anchor.left / density,
                bubbleRightDp = anchor.right / density,
                bubbleTopDp = anchor.top / density,
                bubbleBottomDp = anchor.bottom / density,
                isFromMe = message.isFromMe,
                panelHeightDp = panelHeightDp,
                feedTopDp = feedTopPx / density,
                feedBottomDp = feedBottomPx / density,
                screenWidthDp = screenWidthPx / density,
            )
            val placement = threadBubbleMenuPlacement(
                bubbleMidYDp = (anchor.top + anchor.bottom) / (2f * density),
                feedTopDp = feedTopPx / density,
                feedBottomDp = feedBottomPx / density,
            )
            val motion = threadBubbleMenuMotion(placement, message.isFromMe)
            Column(
                modifier = Modifier
                    .offset {
                        IntOffset(
                            x = (offsetDp.xDp * density).roundToInt(),
                            y = (offsetDp.topDp * density).roundToInt(),
                        )
                    }
                    .width(THREAD_MENU_PANEL_WIDTH_DP.dp)
                    .graphicsLayer {
                        val p = progress.value
                        val remaining = 1f - p
                        transformOrigin = TransformOrigin(motion.originX, motion.originY)
                        translationX = motion.emergeXDp.dp.toPx() * remaining
                        translationY = motion.emergeYDp.dp.toPx() * remaining
                        val animatedScale = threadBubbleMenuScale(p)
                        scaleX = animatedScale
                        scaleY = animatedScale
                        alpha = p
                    }
                    .clip(RoundedCornerShape(sPx(12).dp))
                    .background(palette.bg)
                    .border(1.dp, palette.overlay(0.06f), RoundedCornerShape(sPx(12).dp))
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        onClick = {},
                    )
                    .padding(THREAD_MENU_PANEL_PADDING_DP.dp),
            ) {
                entries.forEach { entry ->
                    ThreadBubbleMenuRow(
                        entry = entry,
                        strings = strings,
                        onClick = {
                            if (entry.enabled) dismiss(entry.id)
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun ThreadBubbleMenuRow(
    entry: ThreadBubbleMenuEntry,
    strings: FloraStrings,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val danger = entry.id == ThreadBubbleMenuId.DELETE || entry.id == ThreadBubbleMenuId.REPORT
    val label = when (entry.id) {
        ThreadBubbleMenuId.REPLY -> strings.get("mobile.chat.message.menu.reply")
        ThreadBubbleMenuId.COPY -> strings.get("mobile.chat.message.menu.copy")
        ThreadBubbleMenuId.FORWARD -> strings.get("mobile.chat.message.menu.forward")
        ThreadBubbleMenuId.PIN -> strings.get("mobile.chat.message.menu.pin")
        ThreadBubbleMenuId.EDIT -> strings.get("mobile.chat.message.menu.edit")
        ThreadBubbleMenuId.DELETE -> strings.get("mobile.chat.message.menu.delete")
        ThreadBubbleMenuId.REPORT -> strings.get("mobile.chat.message.menu.report")
    }
    val icon = when (entry.id) {
        ThreadBubbleMenuId.REPLY -> "arrow-undo-outline"
        ThreadBubbleMenuId.COPY -> "copy-outline"
        ThreadBubbleMenuId.FORWARD -> "arrow-redo-outline"
        ThreadBubbleMenuId.PIN -> "pin-outline"
        ThreadBubbleMenuId.EDIT -> "create-outline"
        ThreadBubbleMenuId.DELETE -> "trash-outline"
        ThreadBubbleMenuId.REPORT -> "flag-outline"
    }
    val enabled = entry.enabled
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .height(THREAD_MENU_ROW_HEIGHT_DP.dp)
            .graphicsLayerAlpha(if (enabled) 1f else 0.45f)
            .clip(RoundedCornerShape(sPx(8).dp))
            .background(if (pressed && enabled) palette.overlay(0.06f) else Color.Transparent)
            .clickable(
                enabled = enabled,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(10).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(modifier = Modifier.size(sPx(24).dp), contentAlignment = Alignment.Center) {
            Ionicon(
                name = icon,
                size = sPx(18).sp,
                color = when {
                    danger -> ThreadMenuDanger
                    !enabled -> palette.overlay(0.35f)
                    else -> palette.gray
                },
            )
        }
        Text(
            text = label,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = when {
                    !enabled -> palette.overlay(0.45f)
                    danger -> ThreadMenuDanger
                    else -> palette.overlay(0.9f)
                },
                letterSpacing = 0.42,
                includeFontPadding = false,
            ),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

private fun Modifier.graphicsLayerAlpha(value: Float): Modifier =
    this.then(Modifier.graphicsLayer { alpha = value })

// ---------------------------------------------------------------------------
// RN `chat_report_message_modal.tsx`
// ---------------------------------------------------------------------------

@Composable
internal fun ThreadReportModal(
    visible: Boolean,
    category: ThreadReportCategory,
    strings: FloraStrings,
    onCategoryChange: (ThreadReportCategory) -> Unit,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
    busy: Boolean = false,
    error: String? = null,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    if (!busy) BackHandler { onDismiss() }
    val cardShape = RoundedCornerShape(sPx(15).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(ThreadReportScrim)
                .clickable(
                    enabled = !busy,
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = strings.get("mobile.common.close") },
        )
        Column(
            modifier = Modifier
                .align(Alignment.Center)
                .fillMaxWidth()
                .padding(horizontal = sPx(30).dp)
                .widthIn(max = sPx(320).dp)
                .clip(cardShape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.border, cardShape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(sPx(30).dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Box(
                modifier = Modifier
                    .size(sPx(45).dp)
                    .clip(CircleShape)
                    .background(ThreadMenuDanger.copy(alpha = 0.15f)),
                contentAlignment = Alignment.Center,
            ) {
                if (busy) {
                    CircularProgressIndicator(
                        modifier = Modifier.size(sPx(24).dp),
                        color = ThreadMenuDanger,
                        strokeWidth = 2.dp,
                    )
                } else {
                    Ionicon(
                        name = "flag-outline",
                        size = sPx(28).sp,
                        color = ThreadMenuDanger,
                    )
                }
            }
            Text(
                text = strings.get("mobile.chat.report.title"),
                modifier = Modifier.fillMaxWidth(),
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Medium,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.34,
                    lineHeight = 22,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                THREAD_REPORT_CATEGORIES.forEach { option ->
                    val selected = option == category
                    val optionShape = RoundedCornerShape(sPx(15).dp)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = sPx(45).dp)
                            .clip(optionShape)
                            .background(
                                if (selected) palette.overlay(0.06f) else Color.Transparent,
                            )
                            .clickable(
                                enabled = !busy,
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.RadioButton,
                                onClick = { onCategoryChange(option) },
                            )
                            .semantics {
                                this.selected = selected
                                contentDescription = strings.get(option.labelKey)
                            }
                            .padding(horizontal = sPx(15).dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        Box(
                            modifier = Modifier.size(sPx(15).dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Ionicon(
                                name = if (selected) "radio-button-on" else "radio-button-off",
                                size = sPx(15).sp,
                                color = if (selected) palette.greenLight else palette.gray,
                            )
                        }
                        Text(
                            text = strings.get(option.labelKey),
                            modifier = Modifier.weight(1f),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = if (selected) FontWeight.Normal else FontWeight.Light,
                                color = if (selected) palette.whiteTemplate else palette.overlay(0.9f),
                                letterSpacing = 0.42,
                                lineHeight = 20,
                            ),
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
            if (error != null) {
                Text(
                    text = error,
                    modifier = Modifier.fillMaxWidth(),
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = ThreadMenuDanger,
                        textAlign = TextAlign.Center,
                        lineHeight = 15,
                    ),
                    textAlign = TextAlign.Center,
                )
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(45).dp)
                    .graphicsLayerAlpha(if (busy) 0.7f else 1f)
                    .clip(RoundedCornerShape(999.dp))
                    .background(ThreadMenuDanger.copy(alpha = 0.18f))
                    .clickable(
                        enabled = !busy,
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onConfirm,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = strings.get(
                        if (busy) "mobile.chat.report.sending" else "mobile.common.send",
                    ),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = ThreadMenuDanger,
                        letterSpacing = 0.42,
                        lineHeight = 15,
                    ),
                    maxLines = 1,
                )
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(45).dp)
                    .clip(RoundedCornerShape(999.dp))
                    .clickable(
                        enabled = !busy,
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onDismiss,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = strings.get("mobile.common.cancel"),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        letterSpacing = 0.42,
                        lineHeight = 15,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RN `group_members_sheet.tsx`
// ---------------------------------------------------------------------------

@Composable
internal fun ThreadGroupMembersSheet(
    visible: Boolean,
    info: ThreadGroupInfo,
    initialDraftTitle: String,
    strings: FloraStrings,
    onClose: () -> Unit,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var title by remember(info) { mutableStateOf(info.title) }
    var draftTitle by remember(info, initialDraftTitle) { mutableStateOf(initialDraftTitle) }
    var members by remember(info) { mutableStateOf(info.members) }
    var addQuery by remember(info) { mutableStateOf("") }
    var errorKey by remember(info) { mutableStateOf<String?>(null) }
    BackHandler { onClose() }
    val titleDirty = threadGroupTitleDirty(draftTitle, title)
    val atCapacity = members.size >= THREAD_GROUP_MAX_MEMBERS
    val filteredAdd = remember(info.addCandidates, members, addQuery) {
        threadFilterAddCandidates(
            candidates = info.addCandidates,
            existingMemberUuids = members.map { it.userUuid },
            query = addQuery,
        )
    }
    val labelStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Normal,
        color = palette.gray,
        includeFontPadding = false,
    )
    val inputStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Normal,
        color = palette.whiteTemplate,
        includeFontPadding = false,
    )
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(
                    start = sPx(30).dp,
                    end = sPx(30).dp,
                    top = statusTop + sPx(15).dp,
                    bottom = navBottom + sPx(15).dp,
                ),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(40).dp)
                    .padding(bottom = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = strings.get("mobile.common.close"),
                    modifier = Modifier
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onClose,
                        )
                        .padding(vertical = sPx(4).dp),
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        includeFontPadding = false,
                    ),
                    maxLines = 1,
                )
                Text(
                    text = strings.format(
                        "mobile.messages.members_count",
                        "count" to members.size.toString(),
                    ),
                    style = rnTextStyle(
                        fontSize = 17,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        includeFontPadding = false,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (info.isCreator && titleDirty) {
                    Text(
                        text = strings.get("mobile.common.save"),
                        modifier = Modifier
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = {
                                    when (val result = normalizeThreadGroupTitlePatch(draftTitle)) {
                                        is ThreadGroupTitleResult.Ok -> {
                                            title = result.title
                                            draftTitle = result.title
                                            errorKey = null
                                        }
                                        is ThreadGroupTitleResult.Error -> {
                                            errorKey = result.key
                                        }
                                    }
                                },
                            )
                            .padding(vertical = sPx(4).dp),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.greenLight,
                            includeFontPadding = false,
                        ),
                        maxLines = 1,
                    )
                } else {
                    Spacer(Modifier.width(sPx(64).dp))
                }
            }
            if (info.isCreator) {
                Text(
                    text = strings.get("mobile.chat.group.members.title_label"),
                    modifier = Modifier.padding(top = sPx(5).dp, bottom = sPx(5).dp),
                    style = labelStyle,
                )
                ThreadSheetField(
                    value = draftTitle,
                    onValueChange = { next ->
                        if (next.length <= 40) {
                            draftTitle = next
                            errorKey = null
                        }
                    },
                    placeholder = "",
                    strings = strings,
                    modifier = Modifier.padding(bottom = sPx(15).dp),
                )
            } else {
                Text(
                    text = title,
                    modifier = Modifier.padding(bottom = sPx(15).dp),
                    style = rnTextStyle(
                        fontSize = 16,
                        weight = FontWeight.Normal,
                        color = palette.whiteTemplate,
                        includeFontPadding = false,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Column(
                modifier = Modifier
                    .weight(1f)
                    .verticalScroll(rememberScrollState()),
            ) {
                members.forEach { member ->
                    val label = threadMemberDisplayName(member)
                    val canKick = threadMemberCanKick(info.isCreator, member.isMe)
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = sPx(7).dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        FeedAvatar(
                            initials = remember(label, member.username) {
                                feedProfileInitials(label, member.username)
                            },
                            avatarSizeDp = sPx(40),
                        )
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                        ) {
                            Text(
                                text = label + if (member.isMe) {
                                    strings.get("mobile.chat.group.member_you_suffix")
                                } else {
                                    ""
                                },
                                style = rnTextStyle(
                                    fontSize = 15,
                                    weight = FontWeight.Light,
                                    color = palette.whiteTemplate,
                                    includeFontPadding = false,
                                ),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                text = threadMemberHandle(member),
                                style = rnTextStyle(
                                    fontSize = 13,
                                    weight = FontWeight.Normal,
                                    color = palette.gray,
                                    includeFontPadding = false,
                                ),
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (canKick) {
                            Text(
                                text = strings.get("mobile.common.delete"),
                                modifier = Modifier
                                    .clickable(
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null,
                                        role = Role.Button,
                                        onClick = {
                                            members = members.filterNot {
                                                it.userUuid == member.userUuid
                                            }
                                            errorKey = null
                                        },
                                    )
                                    .padding(vertical = sPx(4).dp),
                                style = rnTextStyle(
                                    fontSize = 13,
                                    weight = FontWeight.Normal,
                                    color = ThreadMenuDanger,
                                    includeFontPadding = false,
                                ),
                                maxLines = 1,
                            )
                        }
                    }
                }
                if (info.isCreator) {
                    Text(
                        text = strings.get("mobile.chat.group.members_add"),
                        modifier = Modifier.padding(top = sPx(5).dp, bottom = sPx(5).dp),
                        style = labelStyle,
                    )
                    ThreadSheetField(
                        value = addQuery,
                        onValueChange = { addQuery = it },
                        placeholder = if (atCapacity) {
                            strings.get("mobile.chat.group.members_full")
                        } else {
                            strings.get("mobile.chat.user_search_placeholder")
                        },
                        strings = strings,
                        enabled = !atCapacity && info.addCandidates.isNotEmpty(),
                        modifier = Modifier.padding(bottom = sPx(15).dp),
                    )
                    if (!atCapacity) {
                        filteredAdd.take(24).forEach { candidate ->
                            val label = threadMemberDisplayName(candidate)
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clip(RoundedCornerShape(sPx(8).dp))
                                    .clickable(
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null,
                                        role = Role.Button,
                                        onClick = {
                                            members = members + candidate
                                            addQuery = ""
                                            errorKey = null
                                        },
                                    )
                                    .padding(vertical = sPx(7).dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                            ) {
                                FeedAvatar(
                                    initials = remember(label, candidate.username) {
                                        feedProfileInitials(label, candidate.username)
                                    },
                                    avatarSizeDp = sPx(40),
                                )
                                Column(
                                    modifier = Modifier.weight(1f),
                                    verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                                ) {
                                    Text(
                                        text = label,
                                        style = rnTextStyle(
                                            fontSize = 15,
                                            weight = FontWeight.Light,
                                            color = palette.whiteTemplate,
                                            includeFontPadding = false,
                                        ),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Text(
                                        text = threadMemberHandle(candidate),
                                        style = rnTextStyle(
                                            fontSize = 13,
                                            weight = FontWeight.Normal,
                                            color = palette.gray,
                                            includeFontPadding = false,
                                        ),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                Ionicon(
                                    name = "add-circle-outline",
                                    size = sPx(22).sp,
                                    color = palette.greenLight,
                                )
                            }
                        }
                    }
                }
            }
            errorKey?.let { key ->
                Text(
                    text = strings.get(key),
                    modifier = Modifier.padding(top = sPx(5).dp),
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Normal,
                        color = ThreadMenuDanger,
                        includeFontPadding = false,
                    ),
                )
            }
        }
    }
}

@Composable
private fun ThreadSheetField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    strings: FloraStrings,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(10).dp)
    val textStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Normal,
        color = palette.whiteTemplate,
        includeFontPadding = false,
    )
    Box(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .background(palette.bg)
            .border(1.dp, palette.overlay(0.1f), shape)
            .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (value.isEmpty() && placeholder.isNotEmpty()) {
            Text(
                text = placeholder,
                style = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Normal,
                    color = palette.gray,
                    includeFontPadding = false,
                ),
                maxLines = 1,
            )
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            enabled = enabled,
            singleLine = true,
            textStyle = textStyle,
            cursorBrush = SolidColor(palette.greenLight),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

// ---------------------------------------------------------------------------
// RN `v2_safety_number_modal.tsx`
// ---------------------------------------------------------------------------

@Composable
internal fun ThreadSafetyNumberModal(
    visible: Boolean,
    peerDisplayName: String,
    state: ThreadSafetyViewState,
    strings: FloraStrings,
    onClose: () -> Unit,
    onVerify: () -> Unit,
    onRetry: (() -> Unit)? = null,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    BackHandler { onClose() }
    val cardShape = RoundedCornerShape(sPx(15).dp)
    val peerName = peerDisplayName.trim().ifEmpty { strings.get("mobile.chat.peer") }
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(ThreadReportScrim)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onClose,
                ),
        )
        Column(
            modifier = Modifier
                .align(Alignment.Center)
                .fillMaxWidth()
                .padding(horizontal = sPx(30).dp)
                .widthIn(max = sPx(340).dp)
                .clip(cardShape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.border, cardShape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(sPx(30).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Text(
                    text = strings.get("mobile.chat.safety.title"),
                    modifier = Modifier.weight(1f),
                    style = rnTextStyle(
                        fontSize = 17,
                        weight = FontWeight.Medium,
                        color = palette.text,
                        letterSpacing = 0.34,
                        lineHeight = 22,
                    ),
                )
                Box(
                    modifier = Modifier
                        .size(sPx(45).dp)
                        .clip(CircleShape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onClose,
                        )
                        .semantics { contentDescription = strings.get("mobile.common.close") },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = "close",
                        size = sPx(20).sp,
                        color = palette.gray,
                    )
                }
            }
            Text(
                text = peerName,
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.textSecondary,
                    letterSpacing = 0.42,
                    lineHeight = 20,
                ),
            )
            when (state) {
                ThreadSafetyViewState.Idle -> Unit
                ThreadSafetyViewState.Loading -> Text(
                    text = strings.get("mobile.chat.safety.loading"),
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Light,
                        color = palette.textMuted,
                        letterSpacing = 0.39,
                        lineHeight = 20,
                    ),
                )

                is ThreadSafetyViewState.Ready -> {
                    val codeShape = RoundedCornerShape(sPx(10).dp)
                    Text(
                        text = state.groups,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(codeShape)
                            .background(palette.surface)
                            .border(1.dp, palette.border, codeShape)
                            .padding(sPx(15).dp),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Normal,
                            color = palette.text,
                            letterSpacing = 0.6,
                            lineHeight = 25,
                            textAlign = TextAlign.Center,
                        ),
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        text = strings.get(threadSafetyStatusKey(state.status, state.verified)),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = if (state.status == ThreadSafetyStatus.CHANGED) {
                                palette.signal
                            } else {
                                palette.textMuted
                            },
                            letterSpacing = 0.39,
                            lineHeight = 20,
                        ),
                    )
                    if (!state.verified) {
                        ThreadSafetyActionButton(
                            label = strings.get("mobile.chat.safety.verify"),
                            primary = true,
                            onClick = onVerify,
                        )
                    }
                }

                is ThreadSafetyViewState.Unavailable -> {
                    Text(
                        text = strings.get(state.reason.messageKey),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.textSecondary,
                            letterSpacing = 0.42,
                            lineHeight = 20,
                        ),
                    )
                    if (onRetry != null) {
                        ThreadSafetyActionButton(
                            label = strings.get("mobile.common.retry"),
                            primary = false,
                            onClick = onRetry,
                        )
                    }
                }

                ThreadSafetyViewState.Error -> {
                    Text(
                        text = strings.get("mobile.chat.safety.error"),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.signal,
                            letterSpacing = 0.42,
                            lineHeight = 20,
                        ),
                    )
                    if (onRetry != null) {
                        ThreadSafetyActionButton(
                            label = strings.get("mobile.common.retry"),
                            primary = false,
                            onClick = onRetry,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun ThreadSafetyActionButton(
    label: String,
    primary: Boolean,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(45).dp)
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = sPx(45).dp)
            .clip(shape)
            .background(if (primary) palette.accent else Color.Transparent)
            .border(if (primary) 0.dp else 1.dp, palette.border, shape)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(30).dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = if (primary) palette.bg else palette.text,
                letterSpacing = 0.42,
                lineHeight = 15,
            ),
            maxLines = 1,
        )
    }
}


