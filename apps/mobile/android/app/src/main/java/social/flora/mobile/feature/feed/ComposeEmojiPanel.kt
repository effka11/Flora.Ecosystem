package social.flora.mobile.feature.feed

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.ui.rnTextStyle

/** RN `MOBILE_EMOJI_GRID_COLS`. */
private const val EMOJI_GRID_COLUMNS = 8

/** RN `FLORA_GITHUB_URL` of the stickers placeholder link. */
private const val FLORA_GITHUB_URL = "https://github.com/effka11/Flora.Ecosystem"

/** RN compose emoji backdrop `rgba(0,0,0,0.35)`. */
private val ComposeEmojiBackdrop = Color.Black.copy(alpha = 0.35f)

private enum class EmojiPanelTab { EMOJI, STICKERS }

/**
 * RN compose emoji modal: a 35% scrim over the whole screen and the bottom
 * sheet with the 320 dp rounded card holding [ComposeEmojiPanel].
 */
@Composable
internal fun ComposeEmojiOverlay(
    navBottom: Dp,
    strings: FloraStrings,
    onPickEmoji: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .background(ComposeEmojiBackdrop)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onDismiss,
                ),
        )
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .background(palette.bg)
                .padding(horizontal = sPx(15).dp)
                .padding(top = sPx(15).dp)
                .padding(bottom = maxOf(navBottom, sPx(8).dp)),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(320).dp)
                    .clip(RoundedCornerShape(sPx(12).dp))
                    .background(palette.surface),
            ) {
                ComposeEmojiPanel(
                    strings = strings,
                    onPickEmoji = onPickEmoji,
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
    }
}

/**
 * RN `ChatMessageEmojiPanel`: the category rail, the Emoji/Stickers tabs and
 * the 8-column emoji grid built from [ComposeEmojiData]. Picking an emoji keeps
 * the panel open; the rail scrolls the grid to the category section.
 */
@Composable
internal fun ComposeEmojiPanel(
    strings: FloraStrings,
    onPickEmoji: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val scope = rememberCoroutineScope()
    val categories = remember { ComposeEmojiData.categories }
    var tab by remember { mutableStateOf(EmojiPanelTab.EMOJI) }
    var activeCategoryId by remember { mutableStateOf(categories.firstOrNull()?.id.orEmpty()) }
    val listState = rememberLazyListState()
    val railState = rememberScrollState()
    val rowsByCategory = remember(categories) {
        categories.map { category -> category.emojis.chunked(EMOJI_GRID_COLUMNS) }
    }
    val headerIndexByCategory = remember(categories, rowsByCategory) {
        var index = 0
        val map = HashMap<String, Int>()
        categories.forEachIndexed { i, category ->
            map[category.id] = index
            index += 1 + rowsByCategory[i].size
        }
        map
    }
    val categoryByItemIndex = remember(categories, rowsByCategory) {
        val list = ArrayList<String>()
        categories.forEachIndexed { i, category ->
            list.add(category.id)
            repeat(rowsByCategory[i].size) { list.add(category.id) }
        }
        list
    }
    LaunchedEffect(listState) {
        snapshotFlow { listState.firstVisibleItemIndex }.collect { index ->
            if (tab == EmojiPanelTab.EMOJI) {
                val id = categoryByItemIndex.getOrNull(index)
                if (id != null && id != activeCategoryId) activeCategoryId = id
            }
        }
    }

    fun scrollToCategory(categoryId: String) {
        tab = EmojiPanelTab.EMOJI
        activeCategoryId = categoryId
        val index = headerIndexByCategory[categoryId] ?: return
        val sectionIndex = categories.indexOfFirst { it.id == categoryId }.coerceAtLeast(0)
        scope.launch {
            listState.animateScrollToItem(index)
            val railTarget = with(density) {
                (sectionIndex * 44 - 60).coerceAtLeast(0).dp.roundToPx()
            }
            railState.animateScrollTo(railTarget)
        }
    }

    Row(
        modifier = modifier
            .background(palette.surfaceElevated)
            .border(1.dp, palette.greenBubble),
    ) {
        Box(
            modifier = Modifier
                .width(sPx(44).dp)
                .fillMaxHeight()
                .graphicsLayer { alpha = if (tab == EmojiPanelTab.EMOJI) 1f else 0.45f }
                .background(palette.popoverRail),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxHeight()
                    .verticalScroll(railState)
                    .padding(vertical = sPx(5).dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
            ) {
                categories.forEach { category ->
                    val selected = tab == EmojiPanelTab.EMOJI && activeCategoryId == category.id
                    val interaction = remember(category.id) { MutableInteractionSource() }
                    val pressed by interaction.collectIsPressedAsState()
                    Box(
                        modifier = Modifier
                            .size(sPx(36).dp)
                            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
                            .clip(RoundedCornerShape(sPx(8).dp))
                            .background(
                                if (selected) palette.reservePopoverAccentSelected else Color.Transparent,
                            )
                            .clickable(
                                interactionSource = interaction,
                                indication = null,
                                role = Role.Button,
                                onClick = { scrollToCategory(category.id) },
                            )
                            .semantics {
                                contentDescription = category.label
                                this.selected = selected
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = category.icon,
                            style = rnTextStyle(
                                fontSize = kegl(20),
                                weight = FontWeight.Normal,
                                color = palette.whiteTemplate,
                                lineHeight = sPx(24),
                            ),
                            maxLines = 1,
                        )
                    }
                }
            }
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .fillMaxHeight()
                    .width(1.dp)
                    .background(palette.popoverDivider),
            )
        }
        Column(
            modifier = Modifier
                .weight(1f)
                .fillMaxHeight(),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(sPx(5).dp),
                horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                EmojiPanelTabButton(
                    label = strings.get("mobile.compose.emoji"),
                    selected = tab == EmojiPanelTab.EMOJI,
                    onClick = { tab = EmojiPanelTab.EMOJI },
                )
                EmojiPanelTabButton(
                    label = strings.get("mobile.compose.stickers"),
                    selected = tab == EmojiPanelTab.STICKERS,
                    onClick = { tab = EmojiPanelTab.STICKERS },
                )
            }
            if (tab == EmojiPanelTab.EMOJI) {
                BoxWithConstraints(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) {
                    val cell = sPx(30).dp
                    val gridWidth = maxWidth - sPx(10).dp
                    val gap = if (gridWidth > cell * EMOJI_GRID_COLUMNS) {
                        minOf(
                            sPx(10).dp,
                            (gridWidth - cell * EMOJI_GRID_COLUMNS) / (EMOJI_GRID_COLUMNS - 1),
                        )
                    } else {
                        0.dp
                    }
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(
                            start = sPx(5).dp,
                            end = sPx(5).dp,
                            bottom = sPx(5).dp,
                        ),
                    ) {
                        categories.forEachIndexed { sectionIndex, category ->
                            if (sectionIndex == 0) {
                                item(key = "lead") { Spacer(Modifier.height(sPx(5).dp)) }
                            } else {
                                item(key = "divider-${category.id}") {
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .padding(vertical = sPx(5).dp),
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .fillMaxWidth()
                                                .height(1.dp)
                                                .background(palette.popoverDivider),
                                        )
                                    }
                                }
                            }
                            itemsIndexed(
                                items = rowsByCategory[sectionIndex],
                                key = { rowIndex, _ -> "${category.id}-$rowIndex" },
                            ) { _, row ->
                                EmojiGridRow(
                                    row = row,
                                    cell = cell,
                                    gap = gap,
                                    strings = strings,
                                    onPickEmoji = onPickEmoji,
                                )
                            }
                        }
                    }
                }
            } else {
                StickersPlaceholder(
                    strings = strings,
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                )
            }
        }
    }
}

@Composable
private fun EmojiPanelTabButton(
    label: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clip(RoundedCornerShape(sPx(8).dp))
            .background(
                if (selected) palette.reservePopoverAccentChip else Color.Transparent,
            )
            .selectable(
                selected = selected,
                interactionSource = interaction,
                indication = null,
                role = Role.Tab,
                onClick = onClick,
            )
            .padding(horizontal = sPx(15).dp, vertical = sPx(5).dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = if (selected) palette.greenLight else palette.gray,
                letterSpacing = 0.39,
            ),
            maxLines = 1,
        )
    }
}

@Composable
private fun EmojiGridRow(
    row: List<String>,
    cell: Dp,
    gap: Dp,
    strings: FloraStrings,
    onPickEmoji: (String) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = sPx(10).dp),
        horizontalArrangement = Arrangement.spacedBy(gap),
    ) {
        row.forEach { emoji ->
            EmojiCell(emoji = emoji, cell = cell, strings = strings, onPickEmoji = onPickEmoji)
        }
        repeat(EMOJI_GRID_COLUMNS - row.size) {
            Spacer(Modifier.size(cell))
        }
    }
}

@Composable
private fun EmojiCell(
    emoji: String,
    cell: Dp,
    strings: FloraStrings,
    onPickEmoji: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember(emoji) { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val label = strings.format("mobile.compose.insert_emoji", "emoji" to emoji)
    Box(
        modifier = Modifier
            .size(cell)
            .clip(RoundedCornerShape(sPx(6).dp))
            .background(if (pressed) palette.overlay(0.08f) else Color.Transparent)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = { onPickEmoji(emoji) },
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = emoji,
            style = rnTextStyle(
                fontSize = 22,
                weight = FontWeight.Normal,
                color = palette.whiteTemplate,
                lineHeight = sPx(26),
            ),
            maxLines = 1,
        )
    }
}

@Composable
private fun StickersPlaceholder(strings: FloraStrings, modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    val uriHandler = LocalUriHandler.current
    Column(
        modifier = modifier.padding(sPx(15).dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.Start,
    ) {
        Text(
            text = strings.get("mobile.compose.stickers_soon"),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Light,
                color = palette.gray,
                lineHeight = sPx(20),
                letterSpacing = 0.42,
            ),
        )
        Spacer(Modifier.height(sPx(15).dp))
        Text(
            text = strings.get("mobile.compose.stickers_link"),
            modifier = Modifier.clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                onClick = { uriHandler.openUri(FLORA_GITHUB_URL) },
            ),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Light,
                color = palette.greenLight,
                letterSpacing = 0.42,
            ),
        )
    }
}
