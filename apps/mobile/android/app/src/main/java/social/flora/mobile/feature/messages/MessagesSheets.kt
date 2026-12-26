package social.flora.mobile.feature.messages

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedProfileInitials
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle
import kotlinx.coroutines.launch

/** RN `CreateChatFolderSheet` modal content (full-screen sheet). */
@Composable
internal fun MessagesCreateFolderSheet(
    visible: Boolean,
    strings: FloraStrings,
    conversations: List<MessagesConversation>,
    onClose: () -> Unit,
    onCreate: (name: String, icon: String, memberPeerUuids: List<String>) -> Unit,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var folderIcon by remember { mutableStateOf(MESSAGES_FOLDER_ICON_NAMES.first()) }
    var folderName by remember { mutableStateOf("") }
    var selectedUsers by remember { mutableStateOf(setOf<String>()) }
    var userSearch by remember { mutableStateOf("") }
    var errorKey by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(visible) {
        folderIcon = MESSAGES_FOLDER_ICON_NAMES.first()
        folderName = ""
        selectedUsers = emptySet()
        userSearch = ""
        errorKey = null
    }

    fun submit() {
        val key = createFolderErrorKey(selectedUsers.size)
        if (key != null) {
            errorKey = key
            return
        }
        val name = normalizeFolderLabel(
            folderName,
            strings.get("mobile.chat.folder.default_label"),
        )
        onCreate(name, folderIcon, selectedUsers.toList())
        onClose()
    }

    BackHandler { onClose() }

    val labelStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.39,
    )
    val inputTextStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
    )
    val inputPlaceholderStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
    )
    val candidates = messagesPersonCandidates(conversations, userSearch)

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .padding(
                start = sPx(15).dp,
                end = sPx(15).dp,
                top = statusTop + sPx(15).dp,
                bottom = navBottom + sPx(15).dp,
            ),
    ) {
        Column(modifier = Modifier.fillMaxSize()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = sPx(30).dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Box(
                    modifier = Modifier
                        .width(sPx(72).dp)
                        .heightIn(min = sPx(36).dp)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onClose,
                        )
                        .semantics {
                            contentDescription = strings.get("mobile.common.close")
                        },
                    contentAlignment = Alignment.CenterStart,
                ) {
                    Ionicon("close", size = sPx(24).sp, color = palette.gray)
                }
                Text(
                    text = strings.get("mobile.chat.folder.title"),
                    style = rnTextStyle(
                        fontSize = 16,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.48,
                    ),
                    maxLines = 1,
                )
                Box(
                    modifier = Modifier
                        .width(sPx(72).dp)
                        .heightIn(min = sPx(36).dp)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = { submit() },
                        )
                        .semantics {
                            contentDescription = strings.get("mobile.common.create")
                        },
                    contentAlignment = Alignment.CenterEnd,
                ) {
                    Text(
                        text = strings.get("mobile.common.create"),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.greenLight,
                            letterSpacing = 0.45,
                        ),
                        maxLines = 1,
                    )
                }
            }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f)
                    .verticalScroll(rememberScrollState())
                    .padding(bottom = sPx(30).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(sPx(10).dp)) {
                    Text(text = strings.get("mobile.chat.folder.name_label"), style = labelStyle)
                    MessagesSheetInput(
                        value = folderName,
                        onValueChange = { next ->
                            folderName = next
                            errorKey = null
                        },
                        placeholder = strings.get("mobile.chat.folder.name_placeholder"),
                        textStyle = inputTextStyle,
                        placeholderStyle = inputPlaceholderStyle,
                        borderColor = palette.greenDark,
                        backgroundColor = Color.Transparent,
                        radius = sPx(12).dp,
                        paddingHorizontal = sPx(14).dp + 1.dp,
                        paddingVertical = 1.dp,
                        minHeight = sPx(45).dp,
                        maxLength = 40,
                    )
                }

                Column(verticalArrangement = Arrangement.spacedBy(sPx(10).dp)) {
                    Text(text = strings.get("mobile.chat.folder.icon_label"), style = labelStyle)
                    Column(verticalArrangement = Arrangement.spacedBy(sPx(5).dp)) {
                        MESSAGES_FOLDER_ICON_NAMES.chunked(6).forEach { rowIcons ->
                            Row(horizontalArrangement = Arrangement.spacedBy(sPx(5).dp)) {
                                rowIcons.forEach { icon ->
                                    val active = folderIcon == icon
                                    Box(
                                        modifier = Modifier
                                            .size(sPx(48).dp)
                                            .clip(RoundedCornerShape(sPx(10).dp))
                                            .background(
                                                palette.overlay(if (active) 0.12f else 0.03f),
                                            )
                                            .border(
                                                1.dp,
                                                palette.overlay(if (active) 0.45f else 0.08f),
                                                RoundedCornerShape(sPx(10).dp),
                                            )
                                            .selectable(
                                                selected = active,
                                                interactionSource = remember {
                                                    MutableInteractionSource()
                                                },
                                                indication = null,
                                                role = Role.Button,
                                                onClick = { folderIcon = icon },
                                            ),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        Ionicon(
                                            name = icon,
                                            size = sPx(22).sp,
                                            color = if (active) palette.greenLight else palette.gray,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }

                Column(verticalArrangement = Arrangement.spacedBy(sPx(10).dp)) {
                    Text(text = strings.get("mobile.chat.folder.chats_label"), style = labelStyle)
                    MessagesSheetInput(
                        value = userSearch,
                        onValueChange = { userSearch = it },
                        placeholder = strings.get("mobile.chat.user_search_placeholder"),
                        textStyle = inputTextStyle,
                        placeholderStyle = inputPlaceholderStyle,
                        borderColor = palette.greenDark,
                        backgroundColor = Color.Transparent,
                        radius = sPx(12).dp,
                        paddingHorizontal = sPx(14).dp + 1.dp,
                        paddingVertical = 1.dp,
                        minHeight = sPx(45).dp,
                    )
                    Column(verticalArrangement = Arrangement.spacedBy(sPx(5).dp)) {
                        if (candidates.isEmpty()) {
                            Text(
                                text = strings.get(
                                    if (conversations.isEmpty()) {
                                        "mobile.chat.folder.users_empty"
                                    } else {
                                        "mobile.chat.user_search_empty"
                                    },
                                ),
                                modifier = Modifier.padding(vertical = sPx(15).dp),
                                style = rnTextStyle(
                                    fontSize = 14,
                                    weight = FontWeight.Light,
                                    color = palette.gray,
                                    letterSpacing = 0.42,
                                    lineHeight = 20,
                                ),
                            )
                        } else {
                            candidates.forEach { candidate ->
                                val selected = candidate.otherUserUuid in selectedUsers
                                Row(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .clip(RoundedCornerShape(sPx(12).dp))
                                        .background(
                                            if (selected) {
                                                palette.overlay(0.08f)
                                            } else {
                                                Color.Transparent
                                            },
                                        )
                                        .border(
                                            1.dp,
                                            if (selected) {
                                                palette.overlay(0.28f)
                                            } else {
                                                Color.Transparent
                                            },
                                            RoundedCornerShape(sPx(12).dp),
                                        )
                                        .toggleable(
                                            value = selected,
                                            interactionSource = remember {
                                                MutableInteractionSource()
                                            },
                                            indication = null,
                                            role = Role.Checkbox,
                                            onValueChange = {
                                                selectedUsers = if (selected) {
                                                    selectedUsers - candidate.otherUserUuid
                                                } else {
                                                    selectedUsers + candidate.otherUserUuid
                                                }
                                                errorKey = null
                                            },
                                        )
                                        .padding(
                                            horizontal = sPx(10).dp,
                                            vertical = 7.5.dp,
                                        ),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                                ) {
                                    FeedAvatar(
                                        initials = feedProfileInitials(
                                            candidate.displayName,
                                            candidate.otherUsername,
                                        ),
                                        avatarSizeDp = sPx(36),
                                    )
                                    Column(
                                        modifier = Modifier.weight(1f),
                                        verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                                    ) {
                                        Text(
                                            text = candidate.displayName,
                                            style = rnTextStyle(
                                                fontSize = 15,
                                                weight = FontWeight.Light,
                                                color = palette.whiteTemplate,
                                                letterSpacing = 0.45,
                                            ),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            text = "@${candidate.normalizedUsername}",
                                            style = rnTextStyle(
                                                fontSize = 13,
                                                weight = FontWeight.Light,
                                                color = palette.gray,
                                                letterSpacing = 0.39,
                                            ),
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                    Ionicon(
                                        name = if (selected) {
                                            "checkmark-circle"
                                        } else {
                                            "ellipse-outline"
                                        },
                                        size = sPx(22).sp,
                                        color = if (selected) palette.greenLight else palette.gray,
                                    )
                                }
                            }
                        }
                    }
                }

                errorKey?.let { key ->
                    Text(
                        text = strings.get(key),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.signal,
                            letterSpacing = 0.42,
                            lineHeight = 20,
                        ),
                    )
                }
            }
        }
    }
}

/** RN `CreateGroupSheet` modal content (FSCP group creation UI, local fixture state). */
@Composable
internal fun MessagesCreateGroupSheet(
    visible: Boolean,
    strings: FloraStrings,
    conversations: List<MessagesConversation>,
    onClose: () -> Unit,
    onCreated: (title: String, memberUuids: List<String>) -> Unit,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    var title by remember { mutableStateOf("") }
    var selected by remember { mutableStateOf(setOf<String>()) }
    var query by remember { mutableStateOf("") }
    var errorKey by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(visible) {
        title = ""
        selected = emptySet()
        query = ""
        errorKey = null
    }

    fun toggle(uuid: String) {
        val pick = toggleGroupPeer(selected, uuid)
        selected = pick.selected
        errorKey = pick.errorKey
    }

    fun submit() {
        if (selected.isEmpty()) {
            errorKey = "mobile.chat.group.select_member"
            return
        }
        val defaultTitle = strings.get("mobile.chat.group.default_title")
        when (val result = normalizeGroupTitleInput(title, defaultTitle)) {
            is MessagesGroupTitleResult.Valid -> {
                errorKey = null
                onCreated(result.title, selected.toList())
                onClose()
            }

            is MessagesGroupTitleResult.Invalid -> {
                errorKey = result.errorKey
            }
        }
    }

    BackHandler { onClose() }

    val labelStyle = rnTextStyle(
        fontSize = 13,
        weight = FontWeight.Normal,
        color = palette.gray,
    )
    val inputTextStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Normal,
        color = palette.whiteTemplate,
    )
    val inputPlaceholderStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Normal,
        color = palette.gray,
    )
    val emptyStyle = rnTextStyle(
        fontSize = 14,
        weight = FontWeight.Normal,
        color = palette.gray,
        textAlign = TextAlign.Center,
    )
    val candidates = messagesPersonCandidates(conversations, query)
    val errorText = errorKey?.let { key ->
        when (key) {
            "mobile.chat.group.max_peers" -> strings.format(
                key,
                "max" to MESSAGES_GROUP_MAX_PEER_SELECTION.toString(),
            )

            else -> strings.get(key)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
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
                .padding(bottom = sPx(15).dp)
                .heightIn(min = sPx(40).dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .weight(1f)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onClose,
                    )
                    .semantics { contentDescription = strings.get("mobile.common.close") },
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(
                    text = strings.get("mobile.common.close"),
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.gray,
                    ),
                    maxLines = 1,
                )
            }
            Text(
                text = strings.get("mobile.chat.group.title"),
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.5,
                ),
                maxLines = 1,
            )
            Box(
                modifier = Modifier
                    .weight(1f)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = { submit() },
                    )
                    .semantics { contentDescription = strings.get("mobile.chat.group.create") },
                contentAlignment = Alignment.CenterEnd,
            ) {
                Text(
                    text = strings.get("mobile.common.create"),
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.greenLight,
                    ),
                    maxLines = 1,
                )
            }
        }

        Text(
            text = strings.get("mobile.chat.folder.name_label"),
            modifier = Modifier.padding(top = sPx(5).dp, bottom = sPx(5).dp),
            style = labelStyle,
        )
        MessagesSheetInput(
            value = title,
            onValueChange = { title = it },
            placeholder = strings.get("mobile.chat.group.title_placeholder"),
            textStyle = inputTextStyle,
            placeholderStyle = inputPlaceholderStyle,
            borderColor = palette.overlay(0.1f),
            backgroundColor = Color.Transparent,
            radius = sPx(10).dp,
            paddingHorizontal = sPx(15).dp + 1.dp,
            paddingVertical = sPx(10).dp + 1.dp,
            maxLength = MESSAGES_GROUP_TITLE_MAX,
            modifier = Modifier.padding(bottom = sPx(15).dp),
        )

        Text(
            text = strings.get("mobile.chat.group.members_label"),
            modifier = Modifier.padding(top = sPx(5).dp, bottom = sPx(5).dp),
            style = labelStyle,
        )
        MessagesSheetInput(
            value = query,
            onValueChange = { query = it },
            placeholder = strings.get("mobile.chat.user_search_placeholder"),
            textStyle = inputTextStyle,
            placeholderStyle = inputPlaceholderStyle,
            borderColor = palette.overlay(0.1f),
            backgroundColor = Color.Transparent,
            radius = sPx(10).dp,
            paddingHorizontal = sPx(15).dp + 1.dp,
            paddingVertical = sPx(10).dp + 1.dp,
            enabled = conversations.isNotEmpty(),
            modifier = Modifier.padding(bottom = sPx(15).dp),
        )

        Column(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f)
                .verticalScroll(rememberScrollState()),
        ) {
            when {
                conversations.isEmpty() -> {
                    Text(
                        text = strings.get("mobile.chat.group.users_empty"),
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = sPx(30).dp),
                        style = emptyStyle,
                        textAlign = TextAlign.Center,
                    )
                }

                candidates.isEmpty() -> {
                    Text(
                        text = strings.get("mobile.chat.user_search_empty"),
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(top = sPx(30).dp),
                        style = emptyStyle,
                        textAlign = TextAlign.Center,
                    )
                }

                else -> {
                    candidates.forEach { candidate ->
                        val checked = candidate.otherUserUuid in selected
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(RoundedCornerShape(sPx(10).dp))
                                .background(
                                    if (checked) {
                                        palette.overlay(0.1f)
                                    } else {
                                        Color.Transparent
                                    },
                                )
                                .selectable(
                                    selected = checked,
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null,
                                    role = Role.Button,
                                    onClick = { toggle(candidate.otherUserUuid) },
                                )
                                .padding(horizontal = sPx(5).dp, vertical = 7.5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                        ) {
                            FeedAvatar(
                                initials = feedProfileInitials(
                                    candidate.displayName,
                                    candidate.otherUsername,
                                ),
                                avatarSizeDp = sPx(40),
                            )
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                            ) {
                                Text(
                                    text = candidate.displayName,
                                    style = rnTextStyle(
                                        fontSize = 15,
                                        weight = FontWeight.Light,
                                        color = palette.whiteTemplate,
                                    ),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = "@${candidate.normalizedUsername}",
                                    style = rnTextStyle(
                                        fontSize = 13,
                                        weight = FontWeight.Light,
                                        color = palette.gray,
                                    ),
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            if (checked) {
                                Ionicon(
                                    name = "checkmark-circle",
                                    size = sPx(22).sp,
                                    color = palette.greenLight,
                                )
                            }
                        }
                    }
                }
            }
        }

        if (errorText != null) {
            Text(
                text = errorText,
                modifier = Modifier.padding(top = sPx(5).dp),
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Normal,
                    color = MessagesDangerText,
                ),
            )
        }
    }
}

/**
 * RN `FscpUnlockSheet` modal: transient account-password restore prompt. The password is
 * passed straight to [onSubmit] (controller in real/fixture mode) and never stored; the
 * default callback keeps the local fixture outcome for previews without a controller.
 */
@Composable
internal fun MessagesFscpUnlockSheet(
    visible: Boolean,
    strings: FloraStrings,
    onClose: () -> Unit,
    unlockState: FscpUnlockUiState = FscpUnlockUiState.Idle,
    onSubmit: (suspend (String) -> FscpUnlockUiState)? = null,
) {
    if (!visible) return
    val palette = LocalFloraPalette.current
    val scope = rememberCoroutineScope()
    var password by remember { mutableStateOf("") }
    var errorKey by remember { mutableStateOf<String?>(null) }
    var submitting by remember { mutableStateOf(false) }
    val busy = submitting || unlockState is FscpUnlockUiState.Submitting
    val canSubmit = password.trim().isNotEmpty() && !busy

    LaunchedEffect(visible) {
        password = ""
        errorKey = null
        submitting = false
    }

    fun applyResult(result: FscpUnlockUiState) {
        when (result) {
            is FscpUnlockUiState.Success -> {
                password = ""
                errorKey = null
                onClose()
            }
            is FscpUnlockUiState.Error -> errorKey = result.messageKey
            else -> Unit
        }
    }

    fun submit() {
        if (!canSubmit) return
        val action = onSubmit
        if (action == null) {
            applyResult(fscpUnlockStateForOutcome(fscpOutcomeForFixture(password)))
            return
        }
        submitting = true
        errorKey = null
        scope.launch {
            val result = try {
                action(password)
            } catch (_: Exception) {
                fscpUnlockNetworkError()
            } finally {
                submitting = false
            }
            applyResult(result)
        }
    }

    BackHandler { onClose() }

    val cardShape = RoundedCornerShape(sPx(16).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(Color(0x9E060A0C))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onClose,
                )
                .semantics { contentDescription = strings.get("mobile.common.close") },
        )
        Column(
            modifier = Modifier
                .align(Alignment.Center)
                .fillMaxWidth()
                .padding(horizontal = sPx(20).dp)
                .clip(cardShape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.border, cardShape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(sPx(18).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(14).dp),
        ) {
            Text(
                text = strings.get("mobile.chat.unlock.title"),
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.SemiBold,
                    color = palette.textPrimary,
                ),
            )
            Text(
                text = strings.get("mobile.chat.unlock.body"),
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Normal,
                    color = palette.textMuted,
                    lineHeight = 19,
                ),
            )
            MessagesSheetInput(
                value = password,
                onValueChange = { next ->
                    password = next
                    if (errorKey != null) errorKey = null
                },
                placeholder = strings.get("mobile.chat.unlock.password"),
                enabled = !busy,
                textStyle = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Normal,
                    color = palette.textPrimary,
                ),
                placeholderStyle = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Normal,
                    color = palette.textMuted,
                ),
                borderColor = palette.border,
                backgroundColor = palette.surface,
                radius = sPx(10).dp,
                paddingHorizontal = sPx(14).dp + 1.dp,
                paddingVertical = sPx(12).dp + 1.dp,
                visualTransformation = PasswordVisualTransformation(),
            )
            errorKey?.let { key ->
                Text(
                    text = strings.get(key),
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Normal,
                        color = palette.signal,
                    ),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(
                    sPx(10).dp,
                    Alignment.End,
                ),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(
                    modifier = Modifier
                        .height(sPx(42).dp)
                        .clip(RoundedCornerShape(sPx(10).dp))
                        .border(1.dp, palette.border, RoundedCornerShape(sPx(10).dp))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onClose,
                        )
                        .padding(horizontal = sPx(18).dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = strings.get("mobile.chat.unlock.later"),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.SemiBold,
                            color = palette.textPrimary,
                        ),
                        maxLines = 1,
                    )
                }
                Box(
                    modifier = Modifier
                        .height(sPx(42).dp)
                        .graphicsLayer { alpha = if (canSubmit) 1f else 0.5f }
                        .clip(RoundedCornerShape(sPx(10).dp))
                        .background(palette.accent)
                        .clickable(
                            enabled = canSubmit,
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = { submit() },
                        )
                        .padding(horizontal = sPx(18).dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = strings.get("mobile.chat.unlock.submit"),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Bold,
                            color = Color(0xFF10140F),
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

/** RN single-button alert replica for the messages bulk/folder/group notices. */
@Composable
internal fun MessagesNoticeDialog(
    title: String,
    body: String,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    BackHandler { onDismiss() }
    val cardShape = RoundedCornerShape(15.dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(palette.bg.copy(alpha = 0.55f))
                .clickable(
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
                .padding(horizontal = sPx(30).dp)
                .widthIn(max = 320.dp)
                .fillMaxWidth()
                .clip(cardShape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.grayDivider, cardShape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(sPx(21).dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Text(
                text = title,
                modifier = Modifier.fillMaxWidth(),
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Medium,
                    color = palette.whiteTemplate,
                    textAlign = TextAlign.Center,
                    lineHeight = 22,
                ),
                textAlign = TextAlign.Center,
            )
            Text(
                text = body,
                modifier = Modifier.fillMaxWidth(),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    letterSpacing = 0.42,
                    lineHeight = 20,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
            )
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(44).dp)
                    .clip(RoundedCornerShape(sPx(12).dp))
                    .background(palette.greenLight)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onDismiss,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = strings.get("mobile.common.ok"),
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.SemiBold,
                        color = palette.bg,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}

/** Shared outlined input of the messages sheets (RN `TextInput` + style). */
@Composable
private fun MessagesSheetInput(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    textStyle: TextStyle,
    placeholderStyle: TextStyle,
    borderColor: Color,
    backgroundColor: Color,
    radius: Dp,
    paddingHorizontal: Dp,
    paddingVertical: Dp,
    modifier: Modifier = Modifier,
    minHeight: Dp? = null,
    enabled: Boolean = true,
    maxLength: Int? = null,
    visualTransformation: VisualTransformation = VisualTransformation.None,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(radius)
    var boxModifier = modifier
        .fillMaxWidth()
        .clip(shape)
        .background(backgroundColor)
        .border(1.dp, borderColor, shape)
        .padding(horizontal = paddingHorizontal, vertical = paddingVertical)
    if (minHeight != null) {
        boxModifier = boxModifier.heightIn(min = minHeight)
    }
    Box(modifier = boxModifier, contentAlignment = Alignment.CenterStart) {
        if (value.isEmpty()) {
            Text(text = placeholder, style = placeholderStyle, maxLines = 1)
        }
        BasicTextField(
            value = value,
            onValueChange = { next ->
                if (maxLength == null || next.length <= maxLength) onValueChange(next)
            },
            enabled = enabled,
            singleLine = true,
            textStyle = textStyle,
            cursorBrush = SolidColor(palette.greenLight),
            visualTransformation = visualTransformation,
            modifier = Modifier.fillMaxWidth(),
        )
    }
}
