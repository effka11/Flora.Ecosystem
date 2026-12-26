package social.flora.mobile.feature.feed

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN rename dialog backdrop `rgba(0,0,0,0.55)`. */
private val ComposeRenameScrim = Color.Black.copy(alpha = 0.55f)

private enum class DraftsActionKind { NEUTRAL, PRIMARY, DESTRUCTIVE }

private data class DraftsDialogAction(
    val label: String,
    val kind: DraftsActionKind = DraftsActionKind.NEUTRAL,
    val onClick: () -> Unit,
)

/**
 * RN `ComposeDraftsSheet`: full-screen `palette.bg` sheet with the close /
 * «Черновики» header, inline search box, compose mode tabs and the draft list
 * with delete confirm, long-press actions and the rename dialog.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ComposeDraftsSheet(
    strings: FloraStrings,
    tabs: List<ComposeTab>,
    scopeModeId: String,
    activeScopeModeId: String,
    activeDraftUuid: String?,
    drafts: List<PostDraft>,
    loading: Boolean,
    statusTop: Dp,
    navBottom: Dp,
    onScopeChange: (String) -> Unit,
    onClose: () -> Unit,
    onSelect: (PostDraft, String) -> Unit,
    onCreate: (String) -> Unit,
    onRename: (PostDraft, String) -> Unit,
    onDelete: (PostDraft) -> Unit,
) {
    val palette = LocalFloraPalette.current
    var search by remember { mutableStateOf("") }
    var searchOpen by remember { mutableStateOf(false) }
    var renameDraft by remember { mutableStateOf<PostDraft?>(null) }
    var deleteDraft by remember { mutableStateOf<PostDraft?>(null) }
    var actionDraft by remember { mutableStateOf<PostDraft?>(null) }
    val searchFocus = remember { FocusRequester() }

    LaunchedEffect(searchOpen) {
        if (searchOpen) runCatching { searchFocus.requestFocus() }
    }

    BackHandler {
        when {
            renameDraft != null -> renameDraft = null
            deleteDraft != null -> deleteDraft = null
            actionDraft != null -> actionDraft = null
            else -> onClose()
        }
    }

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
                .padding(bottom = navBottom + sPx(15).dp),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(palette.bg)
                    .padding(top = statusTop + sPx(15).dp)
                    .padding(horizontal = sPx(15).dp),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = sPx(45).dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    DraftsIconButton(
                        icon = "close",
                        iconSize = 24,
                        tint = palette.gray,
                        label = strings.get("mobile.common.close"),
                        onClick = onClose,
                    )
                    if (searchOpen) {
                        DraftsSearchBox(
                            value = search,
                            strings = strings,
                            focusRequester = searchFocus,
                            onValueChange = { search = it },
                            onCloseSearch = {
                                search = ""
                                searchOpen = false
                            },
                            modifier = Modifier.weight(1f),
                        )
                    } else {
                        Text(
                            text = strings.get("mobile.compose.drafts"),
                            modifier = Modifier
                                .weight(1f)
                                .padding(start = sPx(15).dp)
                                .rnTrimTrailingTrackingPx(),
                            style = rnTextStyle(
                                fontSize = 22,
                                weight = FontWeight.Light,
                                color = palette.whiteTemplate,
                                letterSpacing = 0.88,
                                lineHeight = 28,
                                includeFontPadding = false,
                                lineHeightStyle = LineHeightStyle(
                                    LineHeightStyle.Alignment.Center,
                                    LineHeightStyle.Trim.None,
                                ),
                            ),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Row(
                        modifier = Modifier.padding(start = sPx(5).dp),
                        horizontalArrangement = Arrangement.spacedBy(sPx(6).dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        if (!searchOpen) {
                            DraftsIconButton(
                                icon = "search-outline",
                                iconSize = 22,
                                tint = palette.gray,
                                label = strings.get("mobile.common.search"),
                                onClick = { searchOpen = true },
                            )
                        }
                        DraftsIconButton(
                            icon = "add",
                            iconSize = 24,
                            tint = palette.greenLight,
                            label = strings.get("mobile.compose.new_draft"),
                            onClick = { onCreate(scopeModeId) },
                        )
                    }
                }
                if (!searchOpen) {
                    Spacer(Modifier.height(sPx(5).dp))
                    ComposeModeTabs(
                        tabs = tabs,
                        activeId = scopeModeId,
                        onSelect = onScopeChange,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
            if (loading) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                    contentAlignment = Alignment.Center,
                ) {
                    CircularProgressIndicator(
                        color = palette.greenLight,
                        strokeWidth = 2.dp,
                        modifier = Modifier.size(sPx(20).dp),
                    )
                }
            } else {
                val filtered = remember(drafts, search) { filterComposeDrafts(drafts, search) }
                val emptyText = strings.get(
                    draftListEmptyKey(
                        scopeIsProfile = scopeModeId == COMPOSE_PROFILE_MODE_ID,
                        searching = search.trim().isNotEmpty(),
                    ),
                )
                LazyColumn(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                    contentPadding = PaddingValues(
                        start = sPx(15).dp,
                        end = sPx(15).dp,
                        top = sPx(15).dp,
                        bottom = sPx(30).dp,
                    ),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    if (filtered.isEmpty()) {
                        item(key = "empty") {
                            Text(
                                text = emptyText,
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(top = sPx(30).dp),
                                style = rnTextStyle(
                                    fontSize = 15,
                                    weight = FontWeight.Light,
                                    color = palette.gray,
                                    textAlign = TextAlign.Center,
                                ),
                                textAlign = TextAlign.Center,
                            )
                        }
                    } else {
                        items(filtered, key = { it.draftUuid }) { draft ->
                            ComposeDraftRow(
                                draft = draft,
                                active = draft.draftUuid == activeDraftUuid &&
                                    scopeModeId == activeScopeModeId,
                                strings = strings,
                                onClick = { onSelect(draft, scopeModeId) },
                                onLongClick = { actionDraft = draft },
                                onDeleteClick = { deleteDraft = draft },
                            )
                        }
                    }
                }
            }
        }

        renameDraft?.let { draft ->
            ComposeRenameDialog(
                draft = draft,
                strings = strings,
                onDismiss = { renameDraft = null },
                onSubmit = { label ->
                    onRename(draft, label)
                    renameDraft = null
                },
            )
        }
        deleteDraft?.let { draft ->
            val untitled = strings.get("mobile.common.untitled")
            ComposeDraftsDialog(
                title = strings.get("mobile.compose.draft_delete_title"),
                message = composeDraftAlertLabel(draft.label, untitled),
                actions = listOf(
                    DraftsDialogAction(strings.get("mobile.common.cancel")) { deleteDraft = null },
                    DraftsDialogAction(strings.get("mobile.common.delete"), DraftsActionKind.DESTRUCTIVE) {
                        deleteDraft = null
                        onDelete(draft)
                    },
                ),
            ) {
                deleteDraft = null
            }
        }
        actionDraft?.let { draft ->
            ComposeDraftsDialog(
                title = composeDraftAlertLabel(draft.label, strings.get("mobile.compose.draft_label")),
                actions = listOf(
                    DraftsDialogAction(strings.get("mobile.common.cancel")) { actionDraft = null },
                    DraftsDialogAction(strings.get("mobile.compose.rename"), DraftsActionKind.PRIMARY) {
                        actionDraft = null
                        renameDraft = draft
                    },
                    DraftsDialogAction(strings.get("mobile.common.delete"), DraftsActionKind.DESTRUCTIVE) {
                        actionDraft = null
                        deleteDraft = draft
                    },
                ),
            ) {
                actionDraft = null
            }
        }
    }
}

@Composable
private fun DraftsIconButton(
    icon: String,
    iconSize: Int,
    tint: Color,
    label: String,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(name = icon, size = sPx(iconSize).sp, color = tint)
    }
}

@Composable
private fun DraftsSearchBox(
    value: String,
    strings: FloraStrings,
    focusRequester: FocusRequester,
    onValueChange: (String) -> Unit,
    onCloseSearch: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier = modifier
            .padding(start = sPx(10).dp)
            .heightIn(min = sPx(45).dp)
            .clip(shape)
            .border(1.dp, palette.greenDark, shape)
            .padding(horizontal = sPx(14).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        Ionicon(name = "search-outline", size = sPx(20).sp, color = palette.gray)
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            modifier = Modifier
                .weight(1f)
                .focusRequester(focusRequester),
            textStyle = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = palette.whiteTemplate,
                letterSpacing = 0.45,
            ),
            singleLine = true,
            cursorBrush = SolidColor(palette.greenLight),
            decorationBox = { innerTextField ->
                Box(contentAlignment = Alignment.CenterStart) {
                    if (value.isEmpty()) {
                        Text(
                            text = strings.get("mobile.compose.draft_search_placeholder"),
                            style = rnTextStyle(
                                fontSize = 15,
                                weight = FontWeight.Light,
                                color = palette.gray,
                                letterSpacing = 0.45,
                            ),
                            maxLines = 1,
                        )
                    }
                    innerTextField()
                }
            },
        )
        Box(
            modifier = Modifier
                .size(sPx(28).dp)
                .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
                .clip(RoundedCornerShape(sPx(14).dp))
                .background(palette.overlay(0.12f))
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClick = onCloseSearch,
                )
                .semantics { contentDescription = strings.get("mobile.compose.close_search") },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(name = "close", size = sPx(18).sp, color = palette.greenLight)
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ComposeDraftRow(
    draft: PostDraft,
    active: Boolean,
    strings: FloraStrings,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    onDeleteClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val deleteInteraction = remember { MutableInteractionSource() }
    val deletePressed by deleteInteraction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clip(shape)
            .background(palette.surface)
            .border(1.dp, if (active) palette.greenDark else palette.overlay(0.08f), shape)
            .combinedClickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
                onLongClick = onLongClick,
            )
            .padding(horizontal = sPx(12).dp, vertical = sPx(12).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(4).dp),
        ) {
            Text(
                text = composeDraftRowLabel(draft.label, strings.get("mobile.common.untitled")),
                style = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Normal,
                    color = palette.whiteTemplate,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = formatDraftPreview(draft.content, strings.get("mobile.compose.empty_draft")),
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Light,
                    color = palette.gray,
                    lineHeight = 18,
                ),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Box(
            modifier = Modifier
                .size(sPx(36).dp)
                .graphicsLayer { alpha = if (deletePressed) 0.72f else 1f }
                .clickable(
                    interactionSource = deleteInteraction,
                    indication = null,
                    role = Role.Button,
                    onClick = onDeleteClick,
                )
                .semantics { contentDescription = strings.get("mobile.common.delete") },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(name = "trash-outline", size = sPx(18).sp, color = palette.gray)
        }
    }
}

@Composable
private fun ComposeRenameDialog(
    draft: PostDraft,
    strings: FloraStrings,
    onDismiss: () -> Unit,
    onSubmit: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    var value by remember(draft.draftUuid) { mutableStateOf(draft.label) }
    val focusRequester = remember { FocusRequester() }
    LaunchedEffect(draft.draftUuid) {
        runCatching { focusRequester.requestFocus() }
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(ComposeRenameScrim)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            )
            .padding(sPx(30).dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = sPx(360).dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(sPx(14).dp))
                .background(palette.surfaceElevated)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(sPx(15).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
        ) {
            Text(
                text = strings.get("mobile.compose.rename"),
                style = rnTextStyle(
                    fontSize = 16,
                    weight = FontWeight.Normal,
                    color = palette.whiteTemplate,
                ),
                maxLines = 1,
            )
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(44).dp)
                    .clip(RoundedCornerShape(sPx(10).dp))
                    .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(10).dp))
                    .padding(horizontal = sPx(12).dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                BasicTextField(
                    value = value,
                    onValueChange = { value = clampComposeDraftLabel(it) },
                    modifier = Modifier
                        .fillMaxWidth()
                        .focusRequester(focusRequester),
                    textStyle = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Normal,
                        color = palette.whiteTemplate,
                    ),
                    singleLine = true,
                    cursorBrush = SolidColor(palette.greenLight),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                DraftsDialogTextAction(
                    label = strings.get("mobile.common.cancel"),
                    color = palette.gray,
                    onClick = onDismiss,
                )
                DraftsDialogTextAction(
                    label = strings.get("mobile.common.save"),
                    color = palette.greenLight,
                    onClick = { composeDraftRenameLabel(value)?.let(onSubmit) },
                )
            }
        }
    }
}

@Composable
private fun ComposeDraftsDialog(
    title: String,
    message: String? = null,
    actions: List<DraftsDialogAction>,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(ComposeRenameScrim)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            )
            .padding(sPx(30).dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = sPx(360).dp)
                .fillMaxWidth()
                .clip(RoundedCornerShape(sPx(14).dp))
                .background(palette.surfaceElevated)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(sPx(15).dp),
            verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
        ) {
            Text(
                text = title,
                style = rnTextStyle(
                    fontSize = 16,
                    weight = FontWeight.Normal,
                    color = palette.whiteTemplate,
                ),
            )
            if (!message.isNullOrEmpty()) {
                Text(
                    text = message,
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        lineHeight = 20,
                    ),
                )
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp, Alignment.End),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                actions.forEach { action ->
                    DraftsDialogTextAction(
                        label = action.label,
                        color = when (action.kind) {
                            DraftsActionKind.NEUTRAL -> palette.gray
                            DraftsActionKind.PRIMARY -> palette.greenLight
                            DraftsActionKind.DESTRUCTIVE -> palette.signal
                        },
                        onClick = action.onClick,
                    )
                }
            }
        }
    }
}

@Composable
private fun DraftsDialogTextAction(
    label: String,
    color: Color,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(vertical = sPx(8).dp, horizontal = sPx(4).dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = rnTextStyle(fontSize = 15, weight = FontWeight.Normal, color = color),
            maxLines = 1,
        )
    }
}
