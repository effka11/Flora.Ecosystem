package social.flora.mobile.feature.messages

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.FloraSearchSwap
import social.flora.ui.Ionicon
import social.flora.ui.LocalFloraReduceMotion
import social.flora.ui.RnChipTabs
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx
import social.flora.ui.shouldSkipFloraMotion

/** RN `FSCP_DECRYPT_ERROR_TEXT` and preview fragments in the active locale. */
internal fun messagesCopy(strings: FloraStrings): MessagesCopy = MessagesCopy(
    decrypting = strings.get("mobile.messages.decrypting"),
    noMessages = strings.get("mobile.messages.no_messages"),
    decryptUnavailable = strings.get("mobile.messages.decrypt_failed"),
    you = strings.get("mobile.common.you"),
    unknownSender = strings.get("mobile.chat.group.member_unknown"),
)

/** RN danger tint `#f6a8a8` used by destructive menu rows and group errors. */
internal val MessagesDangerText: Color = Color(0xFFF6A8A8)

/**
 * RN `Text` line box for 15/20 rows: exact `lineCount * 20 dp` and the 2 px
 * glyph shift compensating Compose's leading (parity with `CommunityRowText`).
 */
@Composable
internal fun MessagesRowText(
    text: String,
    style: TextStyle,
    maxLines: Int,
    modifier: Modifier = Modifier,
    overflow: TextOverflow = TextOverflow.Clip,
    trimTrailingTracking: Boolean = false,
) {
    var lineCount by remember(text) { mutableIntStateOf(maxLines) }
    var ellipsized by remember(text) { mutableStateOf(false) }
    val density = LocalDensity.current
    val lineHeightPx = with(density) { sPx(20).sp.toPx() }
    val shiftPx = with(density) { (-2f / 3f).dp.toPx() }
    Text(
        text = text,
        modifier = modifier
            .graphicsLayer { translationY = shiftPx }
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val exactHeight = (lineCount * lineHeightPx).toInt().coerceAtLeast(0)
                val width = if (trimTrailingTracking && !ellipsized) {
                    (placeable.width - 1).coerceAtLeast(0)
                } else {
                    placeable.width
                }
                layout(width, exactHeight) { placeable.place(0, 0) }
            },
        style = style,
        maxLines = maxLines,
        overflow = overflow,
        onTextLayout = { result ->
            lineCount = result.lineCount
            if (trimTrailingTracking) {
                val next = result.isLineEllipsized(0)
                if (next != ellipsized) ellipsized = next
            }
        },
    )
}

/** RN `TabScreenHeader` + `TabScreenSearchHeader` replica for the messages hub. */
@Composable
internal fun MessagesHeader(
    strings: FloraStrings,
    search: String,
    onSearchChange: (String) -> Unit,
    searchActive: Boolean,
    onSearchOpen: () -> Unit,
    onSearchClose: () -> Unit,
    focusToken: Int,
    searchTagIndex: Int,
    onSearchTagSelect: (Int) -> Unit,
    selectionCount: Int?,
    onSelectionClose: () -> Unit,
    onSelectionMore: () -> Unit,
    sortBy: MessagesSort,
    sortOpen: Boolean,
    onSortToggle: () -> Unit,
    folders: List<MessagesFolder>,
    activeFolder: String,
    onFolderSelect: (MessagesFolder) -> Unit,
    onFolderLongPress: (MessagesFolder) -> Unit,
    onMenu: (() -> Unit)?,
    onCreate: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val focusRequester = remember { FocusRequester() }
    val titleShiftPx = with(density) { (-1).dp.toPx() }
    val iconShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    val hasSavedQuery = search.trim().isNotEmpty()
    val searchLabel = strings.get(
        if (hasSavedQuery) "mobile.common.search_saved" else "mobile.common.search",
    )
    val placeholder = strings.get("mobile.messages.search_placeholder")

    LaunchedEffect(focusToken) {
        if (focusToken > 0 && searchActive) {
            runCatching { focusRequester.requestFocus() }
        }
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.bg),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(45).dp),
            ) {
                FloraSearchSwap(
                    searchActive = searchActive && selectionCount == null,
                    modifier = Modifier.fillMaxSize(),
                    idle = {
                        if (selectionCount != null) {
                            Row(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .padding(horizontal = sPx(15).dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                MessagesHeaderIconButton(
                                    icon = "close-outline",
                                    iconSize = 26,
                                    color = palette.gray,
                                    label = strings.get("mobile.messages.selection.cancel"),
                                    shiftXDp = -1f / 3f,
                                    shiftYDp = -1f / 3f,
                                    onClick = onSelectionClose,
                                )
                                Text(
                                    text = selectionCount.toString(),
                                    modifier = Modifier
                                        .padding(start = sPx(15).dp)
                                        .graphicsLayer { translationY = titleShiftPx },
                                    style = messagesTitleStyle(palette.whiteTemplate),
                                    maxLines = 1,
                                )
                                Spacer(Modifier.weight(1f))
                                Row(
                                    modifier = Modifier.padding(start = sPx(5).dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    MessagesHeaderIconButton(
                                        icon = null,
                                        iconSize = 24,
                                        color = palette.gray,
                                        label = strings.get("mobile.messages.selection.more"),
                                        shiftXDp = 0f,
                                        shiftYDp = 0f,
                                        onClick = onSelectionMore,
                                    ) {
                                        MessagesMoreGlyph(color = palette.gray)
                                    }
                                }
                            }
                        } else {
                            Row(
                                modifier = Modifier
                                    .fillMaxSize()
                                    .padding(horizontal = sPx(15).dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                MessagesHeaderIconButton(
                                    icon = "menu-outline",
                                    iconSize = 24,
                                    color = palette.gray,
                                    label = strings.get("mobile.common.menu"),
                                    shiftXDp = -1f / 3f,
                                    shiftYDp = -1f / 3f,
                                    onClick = { onMenu?.invoke() },
                                )
                                Text(
                                    text = strings.get("mobile.messages.title"),
                                    modifier = Modifier
                                        .padding(start = sPx(15).dp)
                                        .weight(1f)
                                        .graphicsLayer { translationY = titleShiftPx },
                                    style = messagesTitleStyle(palette.whiteTemplate),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Row(
                                    modifier = Modifier.padding(start = sPx(5).dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(4).dp),
                                ) {
                                    Box(
                                        modifier = Modifier
                                            .size(sPx(45).dp)
                                            .clickable(
                                                interactionSource = remember { MutableInteractionSource() },
                                                indication = null,
                                                role = Role.Button,
                                                onClick = onSearchOpen,
                                            )
                                            .semantics { contentDescription = searchLabel },
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        if (hasSavedQuery) {
                                            Box(
                                                modifier = Modifier
                                                    .align(Alignment.BottomStart)
                                                    .padding(start = sPx(2).dp, bottom = sPx(10).dp),
                                            ) {
                                                Ionicon(
                                                    name = "checkmark",
                                                    size = sPx(13).sp,
                                                    color = palette.greenLight,
                                                )
                                            }
                                        }
                                        Ionicon(
                                            name = "search-outline",
                                            size = sPx(22).sp,
                                            color = palette.gray,
                                            modifier = Modifier.graphicsLayer {
                                                translationX = iconShiftPx
                                                translationY = 0f
                                            },
                                        )
                                    }
                                    MessagesHeaderIconButton(
                                        icon = "add",
                                        iconSize = 24,
                                        color = palette.greenLight,
                                        label = strings.get("mobile.messages.create_action"),
                                        shiftXDp = -1f / 3f,
                                        shiftYDp = -1f / 3f,
                                        onClick = onCreate,
                                    )
                                }
                            }
                        }
                    },
                    search = {
                        Row(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = sPx(15).dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = sPx(45).dp)
                                    .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
                                    .padding(horizontal = sPx(14).dp + 1.dp, vertical = 1.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
                            ) {
                                Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
                                Box(
                                    modifier = Modifier.weight(1f).padding(start = 4.dp),
                                    contentAlignment = Alignment.CenterStart,
                                ) {
                                    if (search.isEmpty()) {
                                        Text(
                                            text = placeholder,
                                            style = rnTextStyle(
                                                fontSize = 15,
                                                weight = FontWeight.Light,
                                                color = palette.gray,
                                                letterSpacing = 0.45,
                                            ),
                                            maxLines = 1,
                                        )
                                    }
                                    BasicTextField(
                                        value = search,
                                        onValueChange = onSearchChange,
                                        singleLine = true,
                                        interactionSource = remember { MutableInteractionSource() },
                                        textStyle = rnTextStyle(
                                            fontSize = 15,
                                            weight = FontWeight.Light,
                                            color = palette.whiteTemplate,
                                            letterSpacing = 0.45,
                                        ),
                                        cursorBrush = SolidColor(palette.greenLight),
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .focusRequester(focusRequester),
                                    )
                                }
                                Box(
                                    modifier = Modifier
                                        .size(sPx(28).dp)
                                        .clickable(
                                            interactionSource = remember { MutableInteractionSource() },
                                            indication = null,
                                            role = Role.Button,
                                            onClick = onSearchClose,
                                        )
                                        .semantics {
                                            contentDescription = strings.get("mobile.common.search_clear")
                                        },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    Ionicon(
                                        name = "add",
                                        size = sPx(24).sp,
                                        color = palette.greenLight,
                                        modifier = Modifier.graphicsLayer { rotationZ = 45f },
                                    )
                                }
                            }
                        }
                    },
                )
            }
            Spacer(Modifier.height(sPx(5).dp))
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(35).dp),
            ) {
                FloraSearchSwap(
                    searchActive = searchActive && selectionCount == null,
                    modifier = Modifier.fillMaxSize(),
                    idle = {
                        Row(
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = sPx(15).dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            MessagesSortPicker(
                                sortBy = sortBy,
                                open = sortOpen,
                                onToggle = onSortToggle,
                                strings = strings,
                            )
                            Spacer(Modifier.weight(1f))
                            if (folders.isNotEmpty()) {
                                MessagesFoldersRow(
                                    folders = folders,
                                    activeFolder = activeFolder,
                                    onSelect = onFolderSelect,
                                    onLongPress = onFolderLongPress,
                                    strings = strings,
                                )
                            }
                        }
                    },
                    search = {
                        val tagLabels = listOf(
                            strings.get("mobile.common.search_scope_general"),
                            strings.get("mobile.common.search_scope_exact"),
                        )
                        RnChipTabs(
                            labels = tagLabels,
                            selectedIndex = searchTagIndex.coerceIn(tagLabels.indices),
                            onSelect = onSearchTagSelect,
                            modifier = Modifier.fillMaxSize(),
                        )
                    },
                )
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
private fun messagesTitleStyle(color: Color): TextStyle = rnTextStyle(
    fontSize = 22,
    weight = FontWeight.Light,
    color = color,
    letterSpacing = 0.88,
    lineHeight = 28,
)

@Composable
private fun MessagesHeaderIconButton(
    icon: String?,
    iconSize: Int,
    color: Color,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
    glyph: (@Composable () -> Unit)? = null,
) {
    val density = LocalDensity.current
    val shiftX = with(density) { shiftXDp.dp.toPx() }
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        if (glyph != null) {
            glyph()
        } else if (icon != null) {
            Ionicon(
                name = icon,
                size = sPx(iconSize).sp,
                color = color,
                modifier = Modifier.graphicsLayer {
                    translationX = shiftX
                    translationY = shiftY
                },
            )
        }
    }
}

/** RN `ChromeMoreIcon`: three dots r=1.35 in a 24 dp viewport. */
@Composable
internal fun MessagesMoreGlyph(color: Color, sizeDp: Int = 24) {
    val density = LocalDensity.current
    val scale = sizeDp / 24f
    val unit = with(density) { 1.dp.toPx() } * scale
    Canvas(modifier = Modifier.size(sizeDp.dp)) {
        val r = 1.35f * unit
        val cx = 12f * unit
        listOf(6.5f, 12f, 17.5f).forEach { y ->
            drawCircle(color = color, radius = r, center = Offset(cx, y * unit))
        }
    }
}

/** RN `TabDropdownPicker` trigger (`Последние` / `Непрочитанные` + chevron). */
@Composable
internal fun MessagesSortPicker(
    sortBy: MessagesSort,
    open: Boolean,
    onToggle: () -> Unit,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val iconShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    val label = strings.get(sortBy.labelKey)
    val accessibility = strings.format(
        "mobile.messages.sort.accessibility",
        "sort" to label,
    )
    Box(
        modifier = Modifier
            .height(sPx(35).dp)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onToggle,
            )
            .semantics { contentDescription = accessibility },
    ) {
        Row(
            modifier = Modifier
                .height(sPx(35).dp)
                .padding(horizontal = sPx(30).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Text(
                text = label,
                modifier = Modifier.rnTrimTrailingTrackingPx(),
                style = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Light,
                    color = if (open) palette.greenLight else palette.gray,
                    letterSpacing = 0.45,
                    lineHeight = 15,
                    includeFontPadding = false,
                ),
                maxLines = 1,
            )
            Ionicon(
                name = "chevron-down",
                size = sPx(16).sp,
                color = palette.greenLight,
                modifier = Modifier.graphicsLayer {
                    rotationZ = if (open) 180f else 0f
                    translationY = iconShiftPx
                },
            )
        }
        if (open) {
            Box(
                modifier = Modifier
                    .align(Alignment.BottomStart)
                    .fillMaxWidth()
                    .height(sPx(2).dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(palette.greenLight),
            )
        }
    }
}

/** RN `MessagesChatFolders`: folder icon buttons right-aligned next to the sort picker. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun MessagesFoldersRow(
    folders: List<MessagesFolder>,
    activeFolder: String,
    onSelect: (MessagesFolder) -> Unit,
    onLongPress: (MessagesFolder) -> Unit,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = Modifier
            .height(sPx(35).dp)
            .padding(end = 4.5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(8).dp),
    ) {
        folders.forEach { folder ->
            val active = activeFolder == folder.id
            val canDelete = folder.id != MESSAGES_ARCHIVE_FOLDER_ID
            Box(
                modifier = Modifier
                    .width(sPx(36).dp)
                    .height(sPx(35).dp)
                    .combinedClickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = { onSelect(folder) },
                        onLongClick = { if (canDelete) onLongPress(folder) },
                    )
                    .semantics { contentDescription = folder.label },
                contentAlignment = Alignment.Center,
            ) {
                if (!folder.avatarUri.isNullOrEmpty()) {
                    Box(
                        modifier = Modifier
                            .size(sPx(22).dp)
                            .clip(CircleShape)
                            .background(palette.greenDark),
                    )
                } else {
                    Ionicon(
                        name = messagesFolderIcon(folder),
                        size = sPx(18).sp,
                        color = if (active) palette.greenLight else palette.gray,
                    )
                }
                if (active) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.BottomCenter)
                            .width(sPx(24).dp)
                            .height(sPx(2).dp)
                            .clip(RoundedCornerShape(999.dp))
                            .background(palette.greenLight),
                    )
                }
            }
        }
    }
}

/** RN `ConversationListRow` / `GroupConversationListRow` shell with selection and receipt. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun MessagesConversationRow(
    row: MessagesListRow,
    copy: MessagesCopy,
    strings: FloraStrings,
    selectionMode: Boolean,
    selected: Boolean,
    onOpen: () -> Unit,
    onToggleSelect: () -> Unit,
    onEnterSelect: () -> Unit,
    previewOverride: String? = null,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember(row.key) { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val title: String
    val preview: String
    val initials: String
    val receipt: MessagesReceiptState?
    val online: Boolean
    val onlineIdentity: String?
    val unread: Int
    val a11y: String
    when (row) {
        is MessagesListRow.Dm -> {
            val item = row.conversation
            title = item.displayName
            preview = if (previewOverride != null) {
                formatConversationPreview(item.lastMessageIsFromMe, previewOverride, copy)
            } else {
                messagesConversationRowPreview(item, copy)
            }
            initials = feedProfileInitials(item.displayName, item.otherUsername)
            receipt = conversationLastMessageState(item.lastMessageIsFromMe, item.lastMessageIsRead)
            online = item.otherUserIsOnline
            onlineIdentity = item.otherUserUuid
            unread = item.unreadCount
            a11y = when {
                selectionMode && selected -> strings.format(
                    "mobile.messages.selection.toggle",
                    "name" to title,
                )

                selectionMode -> strings.format(
                    "mobile.messages.selection.enter",
                    "name" to title,
                )

                else -> strings.format("mobile.chat.row.open", "name" to title)
            }
        }

        is MessagesListRow.GroupChat -> {
            val group = row.group
            title = group.title.trim().ifEmpty { strings.get("mobile.chat.group.default_title") }
            preview = messagesGroupRowPreview(group, row.preview, copy)
            initials = feedProfileInitials(title, "")
            receipt = conversationLastMessageState(
                isFromMe = group.lastMessageIsFromMe,
                isRead = false,
            )
            online = false
            onlineIdentity = null
            unread = group.unreadCount
            a11y = when {
                selectionMode && selected -> strings.format(
                    "mobile.messages.selection.toggle",
                    "name" to title,
                )

                selectionMode -> strings.format(
                    "mobile.messages.selection.enter_group",
                    "name" to title,
                )

                else -> strings.format("mobile.messages.open_group", "name" to title)
            }
        }
    }
    val nameStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    val previewStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 20,
    )
    val shellBackground = when {
        selected -> palette.overlay(0.12f)
        pressed -> palette.overlay(0.04f)
        else -> Color.Transparent
    }
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(102.dp)
                .background(shellBackground)
                .combinedClickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClick = { if (selectionMode) onToggleSelect() else onOpen() },
                    onLongClick = { if (selectionMode) onToggleSelect() else onEnterSelect() },
                )
                .semantics { contentDescription = a11y },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .padding(
                        start = sPx(15).dp,
                        end = if (unread > 0) sPx(5).dp else sPx(25).dp,
                        top = sPx(29).dp,
                        bottom = sPx(28).dp,
                    ),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Box(modifier = Modifier.size(sPx(45).dp)) {
                    FeedAvatar(initials = initials, avatarSizeDp = sPx(45))
                    if (selectionMode) {
                        if (selected) MessagesSelectionMark()
                    } else if (onlineIdentity != null) {
                        MessagesOnlineDot(online = online, identityKey = onlineIdentity)
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    MessagesRowText(
                        text = title,
                        style = nameStyle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier
                            .fillMaxWidth()
                            .rnTrimTrailingTrackingPx(),
                    )
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(20.dp)
                            .then(
                                if (receipt != null) {
                                    Modifier.padding(end = 4.dp)
                                } else {
                                    Modifier
                                },
                            ),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        MessagesRowText(
                            text = preview,
                            style = previewStyle,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            trimTrailingTracking = true,
                            modifier = Modifier.weight(1f, fill = false),
                        )
                        if (receipt != null) {
                            MessagesReadReceipt(
                                state = receipt,
                                modifier = Modifier.padding(start = sPx(6).dp),
                            )
                        }
                    }
                }
            }
            if (unread > 0) {
                Box(
                    modifier = Modifier.width(sPx(45).dp),
                    contentAlignment = Alignment.Center,
                ) {
                    MessagesUnreadBadge(unread)
                }
                Spacer(Modifier.width(sPx(15).dp))
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.overlay(0.06f)),
        )
    }
}

@Composable
private fun BoxScope.MessagesSelectionMark() {
    val palette = LocalFloraPalette.current
    Box(
        modifier = Modifier
            .align(Alignment.BottomEnd)
            .offset(x = 2.41.dp, y = 2.41.dp)
            .size(sPx(18).dp)
            .clip(CircleShape)
            .background(palette.greenLight)
            .border(sPx(2).dp, palette.bg, CircleShape),
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(
            name = "checkmark",
            size = 12.sp,
            color = Color(0xFF0A0A0A),
        )
    }
}

/** RN `OnlineStatusDot` resting opacity and scale of the presence dot. */
internal data class MessagesOnlineDotValues(
    val opacity: Float,
    val scale: Float,
)

private const val MESSAGES_ONLINE_DOT_SCALE_FROM: Float = 0.55f

internal fun messagesOnlineDotValues(online: Boolean): MessagesOnlineDotValues =
    if (online) {
        MessagesOnlineDotValues(opacity = 1f, scale = 1f)
    } else {
        MessagesOnlineDotValues(opacity = 0f, scale = MESSAGES_ONLINE_DOT_SCALE_FROM)
    }

/** RN `OnlineStatusDot`: recycle/chat switch and reduce motion snap to the new state. */
internal fun messagesOnlineDotShouldSnap(identityChanged: Boolean, reduceMotion: Boolean?): Boolean =
    identityChanged || shouldSkipFloraMotion(reduceMotion)

@Composable
internal fun BoxScope.MessagesOnlineDot(online: Boolean, identityKey: String?) {
    val palette = LocalFloraPalette.current
    val reduceMotion = LocalFloraReduceMotion.current
    val opacity = remember { Animatable(messagesOnlineDotValues(online).opacity) }
    val scale = remember { Animatable(messagesOnlineDotValues(online).scale) }
    var lastIdentity by remember { mutableStateOf(identityKey) }
    var initialized by remember { mutableStateOf(false) }
    LaunchedEffect(online, identityKey, reduceMotion) {
        val identityChanged = lastIdentity != identityKey
        lastIdentity = identityKey
        val target = messagesOnlineDotValues(online)
        if (!initialized || messagesOnlineDotShouldSnap(identityChanged, reduceMotion)) {
            opacity.snapTo(target.opacity)
            scale.snapTo(target.scale)
        } else {
            coroutineScope {
                launch {
                    opacity.animateTo(
                        targetValue = target.opacity,
                        animationSpec = tween(
                            durationMillis = FloraMotion.ONLINE_DOT_FADE_MS,
                            easing = FloraEasing.AnimatedDefault,
                        ),
                    )
                }
                launch {
                    scale.animateTo(
                        targetValue = target.scale,
                        animationSpec = tween(
                            durationMillis = FloraMotion.ONLINE_DOT_FADE_MS,
                            easing = FloraEasing.AnimatedDefault,
                        ),
                    )
                }
            }
        }
        initialized = true
    }
    Box(
        modifier = Modifier
            .align(Alignment.BottomEnd)
            .offset(x = 0.91.dp, y = 0.91.dp)
            .size(sPx(15).dp)
            .graphicsLayer {
                alpha = opacity.value
                scaleX = scale.value
                scaleY = scale.value
            }
            .clip(CircleShape)
            .background(palette.greenLight)
            .border(3.5.dp, palette.bg, CircleShape),
    )
}

@Composable
private fun MessagesUnreadBadge(count: Int) {
    val palette = LocalFloraPalette.current
    val label = if (count > 99) "99+" else count.toString()
    Box(
        modifier = Modifier
            .height(sPx(20).dp)
            .widthIn(min = sPx(20).dp)
            .clip(RoundedCornerShape(sPx(11).dp))
            .background(palette.signal)
            .padding(horizontal = sPx(5).dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.bg,
                letterSpacing = 0.39,
            ),
            maxLines = 1,
        )
    }
}

/** RN `ChatMessageReadReceipt` in the list preview row (18×15 slot). */
@Composable
internal fun MessagesReadReceipt(
    state: MessagesReceiptState,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    // RN Yoga floors the centered 15sp glyph box inside the 18dp slot to 4 px;
    // Compose rounds to 5 px, so the single sent/sending glyph shifts 1 px left.
    val sentShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    when (state) {
        MessagesReceiptState.SENDING -> Box(
            modifier = modifier
                .size(width = sPx(18).dp, height = sPx(15).dp)
                .graphicsLayer { alpha = 0.82f },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "time-outline",
                size = sPx(13).sp,
                color = palette.gray,
                modifier = Modifier.graphicsLayer { translationX = sentShiftPx },
            )
        }

        MessagesReceiptState.SENT -> Box(
            modifier = modifier
                .size(width = sPx(18).dp, height = sPx(15).dp)
                .graphicsLayer { alpha = 0.82f },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "checkmark",
                size = sPx(15).sp,
                color = palette.gray,
                modifier = Modifier.graphicsLayer { translationX = sentShiftPx },
            )
        }

        MessagesReceiptState.READ -> Box(
            modifier = modifier.size(width = sPx(18).dp, height = sPx(15).dp),
        ) {
            Ionicon(
                name = "checkmark",
                size = sPx(15).sp,
                color = palette.greenLight,
                modifier = Modifier.align(Alignment.CenterStart),
            )
            Ionicon(
                name = "checkmark",
                size = sPx(15).sp,
                color = palette.greenLight,
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .offset(x = sPx(3).dp),
            )
        }
    }
}

/** RN `DropdownMenuOverlay` panel anchored below the sort picker. */
@Composable
internal fun MessagesSortMenu(
    active: MessagesSort,
    onSelect: (MessagesSort) -> Unit,
    onDismiss: () -> Unit,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val shape = RoundedCornerShape(sPx(12).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = strings.get("mobile.common.close_menu") },
        )
        Column(
            modifier = Modifier
                .align(Alignment.TopStart)
                .padding(start = sPx(15).dp, top = statusTop + sPx(108).dp)
                .widthIn(min = sPx(200).dp, max = sPx(280).dp)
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
                .padding(7.5.dp),
        ) {
            MessagesSort.entries.forEach { option ->
                val selected = option == active
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .clip(RoundedCornerShape(sPx(8).dp))
                        .background(if (selected) palette.overlay(0.06f) else Color.Transparent)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = { onSelect(option) },
                        )
                        .padding(horizontal = sPx(10).dp, vertical = 7.5.dp),
                ) {
                    Text(
                        text = strings.get(option.labelKey),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Normal,
                            color = if (selected) palette.greenLight else palette.gray,
                            letterSpacing = 0.42,
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/** RN `DropdownMenuOverlay` of the header «+» (Папка / Группа). */
@Composable
internal fun MessagesCreateMenu(
    onDismiss: () -> Unit,
    onFolder: () -> Unit,
    onGroup: () -> Unit,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val shape = RoundedCornerShape(sPx(12).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = strings.get("mobile.common.close_menu") },
        )
        Column(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(end = sPx(15).dp, top = statusTop + sPx(68).dp)
                .widthIn(min = sPx(200).dp, max = sPx(280).dp)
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
                .padding(7.5.dp),
        ) {
            MessagesCreateMenuItem(
                icon = "folder-outline",
                label = strings.get("mobile.messages.create_menu.folder"),
                onClick = onFolder,
            )
            MessagesCreateMenuItem(
                icon = "people-outline",
                label = strings.get("mobile.messages.create_menu.group"),
                onClick = onGroup,
            )
        }
    }
}

@Composable
private fun MessagesCreateMenuItem(
    icon: String,
    label: String,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(sPx(8).dp))
            .background(if (pressed) palette.overlay(0.06f) else Color.Transparent)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(10).dp, vertical = 7.5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(modifier = Modifier.size(sPx(24).dp), contentAlignment = Alignment.Center) {
            Ionicon(name = icon, size = sPx(18).sp, color = palette.gray)
        }
        Text(
            text = label,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = palette.whiteTemplate.copy(alpha = 0.9f),
                letterSpacing = 0.42,
            ),
            maxLines = 1,
        )
    }
}

/** RN `ConversationMoreMenu` for selected rows (DM or group-only selection). */
@Composable
internal fun MessagesConversationMoreMenu(
    kind: MessagesSelectionKind,
    isMuted: Boolean,
    isArchived: Boolean,
    folderOptions: List<MessagesFolder>,
    onMuteForever: () -> Unit,
    onMuteTemporary: () -> Unit,
    onUnmute: () -> Unit,
    onPin: () -> Unit,
    onAddToFolder: (String) -> Unit,
    onArchive: () -> Unit,
    onUnarchive: () -> Unit,
    onDelete: () -> Unit,
    onDismiss: () -> Unit,
    strings: FloraStrings,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val shape = RoundedCornerShape(sPx(12).dp)
    var muteSubmenuOpen by remember { mutableStateOf(false) }
    val customFolders = folderOptions.filter { it.id != MESSAGES_ARCHIVE_FOLDER_ID }
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = strings.get("mobile.chat.menu.close") },
        )
        Column(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(end = sPx(15).dp, top = statusTop + sPx(98).dp)
                .widthIn(min = sPx(220).dp, max = sPx(300).dp)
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
                .padding(7.5.dp),
        ) {
            if (kind == MessagesSelectionKind.GROUP) {
                MessagesMoreMenuRow(
                    icon = "archive-outline",
                    label = strings.get(
                        if (isArchived) "mobile.chat.menu.unarchive" else "mobile.chat.menu.archive",
                    ),
                    onClick = { if (isArchived) onUnarchive() else onArchive() },
                )
                MessagesMoreMenuRow(
                    icon = "exit-outline",
                    label = strings.get("mobile.chat.menu.exit_group"),
                    danger = true,
                    onClick = onDelete,
                )
            } else {
                MessagesMoreMenuRow(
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
                        MessagesMoreSubmenuRow(
                            label = strings.get("mobile.chat.menu.mute_forever"),
                            onClick = onMuteForever,
                        )
                        MessagesMoreSubmenuRow(
                            label = strings.get("mobile.chat.menu.mute_temporary"),
                            onClick = onMuteTemporary,
                        )
                        MessagesMoreSubmenuRow(
                            label = strings.get("mobile.chat.menu.unmute"),
                            disabled = !isMuted,
                            onClick = onUnmute,
                        )
                        MessagesMoreSubmenuRow(
                            label = strings.get("mobile.chat.menu.settings"),
                            onClick = onDismiss,
                        )
                    }
                }
                MessagesMoreMenuRow(
                    icon = "pin-outline",
                    label = strings.get("mobile.chat.menu.pin"),
                    onClick = onPin,
                )
                if (customFolders.isEmpty()) {
                    MessagesMoreMenuRow(
                        icon = "folder-outline",
                        label = strings.get("mobile.chat.menu.add_to_folder"),
                        onClick = { onAddToFolder("") },
                    )
                } else {
                    customFolders.forEach { folder ->
                        MessagesMoreMenuRow(
                            icon = "folder-outline",
                            label = strings.format(
                                "mobile.chat.menu.folder_target",
                                "name" to folder.label,
                            ),
                            onClick = { onAddToFolder(folder.id) },
                        )
                    }
                }
                MessagesMoreMenuRow(
                    icon = "archive-outline",
                    label = strings.get(
                        if (isArchived) "mobile.chat.menu.unarchive" else "mobile.chat.menu.archive",
                    ),
                    onClick = { if (isArchived) onUnarchive() else onArchive() },
                )
                MessagesMoreMenuRow(
                    icon = "trash-outline",
                    label = strings.get("mobile.chat.menu.delete_chat"),
                    danger = true,
                    onClick = onDelete,
                )
            }
        }
    }
}

@Composable
private fun MessagesMoreMenuRow(
    icon: String,
    label: String,
    onClick: () -> Unit,
    danger: Boolean = false,
    chevron: Boolean = false,
    active: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(sPx(8).dp))
            .background(if (active) palette.overlay(0.06f) else Color.Transparent)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(10).dp, vertical = 7.5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(modifier = Modifier.size(sPx(24).dp), contentAlignment = Alignment.Center) {
            Ionicon(
                name = icon,
                size = sPx(18).sp,
                color = if (danger) MessagesDangerText else palette.gray,
            )
        }
        Text(
            text = label,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = if (danger) {
                    MessagesDangerText
                } else {
                    palette.whiteTemplate.copy(alpha = 0.9f)
                },
                letterSpacing = 0.42,
            ),
            maxLines = 1,
        )
        if (chevron) {
            Text(
                text = ">",
                modifier = Modifier.padding(start = sPx(5).dp),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Normal,
                    color = palette.gray,
                ),
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun MessagesMoreSubmenuRow(
    label: String,
    onClick: () -> Unit,
    disabled: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (disabled) 0.45f else 1f }
            .clip(RoundedCornerShape(sPx(8).dp))
            .clickable(
                enabled = !disabled,
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = sPx(10).dp, vertical = 7.5.dp),
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = palette.whiteTemplate.copy(alpha = 0.9f),
                letterSpacing = 0.42,
            ),
            maxLines = 1,
        )
    }
}

/** RN empty/error hint of the folder pager (`messages_folder_pager.tsx`). */
@Composable
internal fun MessagesEmptyHint(text: String, lineHeight: Int? = null) {
    val palette = LocalFloraPalette.current
    Text(
        text = text,
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = sPx(45).dp, start = sPx(30).dp, end = sPx(30).dp),
        style = rnTextStyle(
            fontSize = 15,
            weight = FontWeight.Light,
            color = palette.gray,
            letterSpacing = 0.45,
            lineHeight = lineHeight,
            textAlign = TextAlign.Center,
        ),
        textAlign = TextAlign.Center,
    )
}

/** RN loading block of the folder pager: spinner + «Загрузка чатов…». */
@Composable
internal fun MessagesLoadingHint(strings: FloraStrings) {
    val palette = LocalFloraPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = sPx(45).dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        CircularProgressIndicator(
            color = palette.greenLight,
            strokeWidth = 2.dp,
            modifier = Modifier.size(sPx(20).dp),
        )
        MessagesEmptyHint(strings.get("mobile.shell.loading_chats"))
    }
}
