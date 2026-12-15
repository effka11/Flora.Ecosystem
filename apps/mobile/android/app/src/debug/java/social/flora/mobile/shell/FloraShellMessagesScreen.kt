package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraAvatar
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraChromeIcons
import social.flora.mobile.shell.chrome.FloraMessagesIcons
import social.flora.mobile.shell.chrome.floraAvatarInitials

/** Chat-list folders of the source `ChatListFolderId` reduced to the shell fixture. */
internal enum class FloraMessagesFolder(val labelRes: Int) {
    All(R.string.flora_shell_messages_folder_all),
    Archive(R.string.flora_shell_messages_folder_archive),
}

/** One fixture row of the `messages` list (`conversation_list_row.tsx`). */
internal data class FloraConversation(
    val displayName: String,
    val username: String,
    val preview: String,
    val unreadCount: Int,
    val online: Boolean,
    val archived: Boolean,
)

/** Source `hasSearch = search.trim().length > 0`. */
internal fun messagesHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/** Source unread badge text: `item.unreadCount > 99 ? "99+" : item.unreadCount`. */
internal fun messagesUnreadBadgeText(count: Int): String = if (count > 99) "99+" else count.toString()

/**
 * Fixture rows of `apps/mobile/app/(tabs)/messages/index.tsx` in source order.
 * The newly added fixture texts live in the wave-185 string catalog, so the
 * row builder takes a text resolver: the screen resolves it with
 * `stringResource`, the pure tests with their pinned map.
 */
internal fun messagesFixtureConversations(text: (Int) -> String): List<FloraConversation> = listOf(
    FloraConversation(
        displayName = text(R.string.flora_shell_messages_fixture_aurora_name),
        username = "@aurora",
        preview = text(R.string.flora_shell_messages_fixture_aurora_preview),
        unreadCount = 2,
        online = true,
        archived = false,
    ),
    FloraConversation(
        displayName = text(R.string.flora_shell_messages_fixture_vetrov_name),
        username = "@vetrov",
        preview = text(R.string.flora_shell_messages_fixture_vetrov_preview),
        unreadCount = 0,
        online = false,
        archived = false,
    ),
    FloraConversation(
        displayName = text(R.string.flora_shell_messages_fixture_mira_name),
        username = "@mira",
        preview = text(R.string.flora_shell_messages_fixture_mira_preview),
        unreadCount = 105,
        online = false,
        archived = false,
    ),
    FloraConversation(
        displayName = text(R.string.flora_shell_messages_fixture_lev_name),
        username = "@lev",
        preview = text(R.string.flora_shell_messages_fixture_lev_preview),
        unreadCount = 0,
        online = true,
        archived = true,
    ),
)

/**
 * Rows the surface renders, mirroring `filterConversationsByFolder` and the
 * search branch of `apps/mobile/app/(tabs)/messages/index.tsx`, reduced to the
 * fixture.
 *
 * A blank query keeps the selected folder: `all` excludes archived chats,
 * `archived` keeps them. A non-empty query searches the union of every
 * conversation, deduplicated by username and matched case-insensitively
 * against the display name, the handle and the preview, and ignores the folder.
 * The source search hits a remote endpoint; the shell has no data plane, so the
 * match runs locally over [allConversations].
 */
internal fun messagesVisibleConversations(
    folder: FloraMessagesFolder,
    allConversations: List<FloraConversation>,
    searchQuery: String,
): List<FloraConversation> {
    if (!messagesHasSearch(searchQuery)) {
        return allConversations.filter { conversation ->
            when (folder) {
                FloraMessagesFolder.All -> !conversation.archived
                FloraMessagesFolder.Archive -> conversation.archived
            }
        }
    }
    val query = searchQuery.trim().lowercase()
    return allConversations
        .distinctBy { conversation -> conversation.username }
        .filter { conversation ->
            conversation.displayName.lowercase().contains(query) ||
                conversation.username.lowercase().contains(query) ||
                conversation.preview.lowercase().contains(query)
        }
}

/**
 * Source `emptyListMessage(hasSearch, totalCount, folder)` in source order: a
 * non-empty search wins over the folder, the archive has its own empty text,
 * an empty fixture shows the no-conversations text and every other state of
 * `all` falls back to the search-empty text. Custom folders are not modelled by
 * [FloraMessagesFolder], so the folder-empty text stays a resource only.
 */
internal fun messagesEmptyMessageRes(
    folder: FloraMessagesFolder,
    totalCount: Int,
    hasSearch: Boolean,
): Int = when {
    hasSearch -> FloraShellMessagesStrings.EMPTY_SEARCH
    folder == FloraMessagesFolder.Archive -> FloraShellMessagesStrings.EMPTY_ARCHIVE
    totalCount == 0 -> FloraShellMessagesStrings.EMPTY
    else -> FloraShellMessagesStrings.EMPTY_SEARCH
}

/** Declared boxes of `design/layout/mobile/messages.json`, in fine cells. */
internal object FloraShellMessagesGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val SEARCH_TOP = 18
    const val SEARCH_HEIGHT = 7
    const val SEARCH_GAP = SEARCH_TOP - CONTENT_TOP

    const val EMPTY_TOP = 25
    const val EMPTY_HEIGHT = 131
    const val EMPTY_GAP = EMPTY_TOP - (SEARCH_TOP + SEARCH_HEIGHT)
}

/** Box ids of `design/layout/mobile/messages.json` exposed as Compose test tags. */
internal object FloraShellMessagesTags {
    const val SEARCH = "search"
    const val EMPTY = "empty"
}

/** Visible strings of the `messages` surface, in box order. */
internal object FloraShellMessagesStrings {
    val SEARCH_PLACEHOLDER = R.string.flora_shell_messages_search
    val SORT_LABEL = R.string.flora_shell_messages_sort
    val EMPTY = R.string.flora_shell_messages_empty
    val EMPTY_ARCHIVE = R.string.flora_shell_messages_empty_archive
    val EMPTY_FOLDER = R.string.flora_shell_messages_empty_folder
    val EMPTY_SEARCH = R.string.flora_shell_messages_empty_search
    val SEARCH_TAG_GENERAL = R.string.flora_shell_messages_search_tag_general
    val SEARCH_TAG_EXACT = R.string.flora_shell_messages_search_tag_exact
}

private val MessagesSwapInset = 15.dp
private val MessagesSortGap = 5.dp
private val MessagesSortChevron = 16.dp
private val MessagesSortLine = 15.sp
private val MessagesFolderButtonWidth = 36.dp
private val MessagesFolderButtonHeight = 35.dp
private val MessagesFolderGap = 8.dp
private val MessagesFolderIcon = 18.dp
private val MessagesRowPaddingLeft = 15.dp
private val MessagesRowPaddingTop = 29.dp
private val MessagesRowPaddingBottom = 28.dp
private val MessagesRowPaddingRight = 25.dp
private val MessagesRowPaddingRightWithBadge = 5.dp
private val MessagesRowGap = 15.dp
private val MessagesRowTextGap = 5.dp
private val MessagesNameLine = 20.sp
private val MessagesPreviewLine = 20.sp
private val MessagesTrailingSlot = 45.dp
private val MessagesTrailingMarginRight = 15.dp
private val MessagesOnlineDotSize = 15.dp
private val MessagesOnlineDotBorder = 3.5.dp
private val MessagesOnlineDotOffset = 1.dp
private val MessagesBadgeMinWidth = 20.dp
private val MessagesBadgeHeight = 20.dp
private val MessagesBadgePadding = 5.dp
private val MessagesBadgeRadius = 11.dp
private val MessagesBadgeFont = 13.sp
private val MessagesEmptyTop = 45.dp
private val MessagesEmptyHorizontal = 30.dp
private val MessagesEmptyLine = 22.sp
private const val MESSAGES_BADGE_TRACKING_SP = 0.39f
private const val MESSAGES_ROW_HAIRLINE_ALPHA = 0.06f

/**
 * The list scrolls under the absolute [social.flora.mobile.shell.chrome.FloraTabBar], so
 * its last row must be able to clear the 59 dp bar and the navigation-bar inset.
 */
@Composable
private fun messagesListBottomInset(): Dp =
    (FloraChrome.Metrics.TAB_BAR_DP + FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP + 15).dp +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

@Composable
private fun messagesFixture(): List<FloraConversation> {
    val text = mapOf(
        R.string.flora_shell_messages_fixture_aurora_name to
            stringResource(R.string.flora_shell_messages_fixture_aurora_name),
        R.string.flora_shell_messages_fixture_aurora_preview to
            stringResource(R.string.flora_shell_messages_fixture_aurora_preview),
        R.string.flora_shell_messages_fixture_vetrov_name to
            stringResource(R.string.flora_shell_messages_fixture_vetrov_name),
        R.string.flora_shell_messages_fixture_vetrov_preview to
            stringResource(R.string.flora_shell_messages_fixture_vetrov_preview),
        R.string.flora_shell_messages_fixture_mira_name to
            stringResource(R.string.flora_shell_messages_fixture_mira_name),
        R.string.flora_shell_messages_fixture_mira_preview to
            stringResource(R.string.flora_shell_messages_fixture_mira_preview),
        R.string.flora_shell_messages_fixture_lev_name to
            stringResource(R.string.flora_shell_messages_fixture_lev_name),
        R.string.flora_shell_messages_fixture_lev_preview to
            stringResource(R.string.flora_shell_messages_fixture_lev_preview),
    )
    return messagesFixtureConversations { res -> text.getValue(res) }
}

/**
 * Debug `messages` surface (source: `apps/mobile/app/(tabs)/messages/index.tsx`,
 * `components/messages/conversation_list_row.tsx`,
 * `components/messages/messages_chat_folders.tsx` and
 * `components/messages/online_status_dot.tsx`).
 *
 * The shell has no messages data plane: the swap row renders the source sort
 * trigger and folder icons (or the search tags while a query is active), the
 * four fixture conversations filter locally by folder and search, and the source
 * empty texts stay the empty state. The sort dropdown, folders beyond
 * `all`/`archive`, the conversation thread, archiving and the create menu are
 * residual.
 *
 * Geometry is the declared trellis surface `design/layout/mobile/messages.json`:
 * `top_bar` 0..17 is the chrome host, `search` 18..24 is the single 35 dp swap
 * row (sort + folders or search tags), and `empty` 25..155 is the list viewport,
 * so both content boxes span the full frame width. Box ids double as test tags,
 * which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun MessagesScreen(modifier: Modifier, searchQuery: String = "") {
    val boxes = FloraShellMessagesGrid
    var selectedFolderIndex by rememberSaveable { mutableIntStateOf(0) }
    var selectedSearchTagIndex by rememberSaveable { mutableIntStateOf(0) }
    val folder = FloraMessagesFolder.entries[selectedFolderIndex]
    val hasSearch = messagesHasSearch(searchQuery)
    val fixture = messagesFixture()
    val rows = messagesVisibleConversations(folder, fixture, searchQuery)
    val emptyMessageRes = messagesEmptyMessageRes(folder, fixture.size, hasSearch)
    val bottomInset = messagesListBottomInset()

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                .testTag(FloraShellMessagesTags.SEARCH)
                .padding(horizontal = MessagesSwapInset),
        ) {
            if (hasSearch) {
                FloraChipStrip(
                    chips = listOf(
                        stringResource(FloraShellMessagesStrings.SEARCH_TAG_GENERAL),
                        stringResource(FloraShellMessagesStrings.SEARCH_TAG_EXACT),
                    ),
                    selectedIndex = selectedSearchTagIndex,
                    onSelect = { selectedSearchTagIndex = it },
                )
            } else {
                MessagesIdleRow(
                    folder = folder,
                    onSelectAll = { selectedFolderIndex = FloraMessagesFolder.All.ordinal },
                    onSelectArchive = {
                        selectedFolderIndex = if (folder == FloraMessagesFolder.Archive) {
                            FloraMessagesFolder.All.ordinal
                        } else {
                            FloraMessagesFolder.Archive.ordinal
                        }
                    },
                )
            }
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                .testTag(FloraShellMessagesTags.EMPTY),
        ) {
            if (rows.isEmpty()) {
                MessagesEmptyHint(emptyMessageRes)
            } else {
                LazyColumn(
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(bottom = bottomInset),
                ) {
                    items(
                        items = rows,
                        key = { conversation -> conversation.username },
                    ) { conversation ->
                        ConversationRow(conversation)
                    }
                }
            }
        }
    }
}

/** Source idle row: sort trigger `Последние` plus the `Все`/`Архив` folder icons. */
@Composable
private fun MessagesIdleRow(
    folder: FloraMessagesFolder,
    onSelectAll: () -> Unit,
    onSelectArchive: () -> Unit,
) {
    Row(
        modifier = Modifier.fillMaxSize(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            modifier = Modifier.height(MessagesFolderButtonHeight),
            horizontalArrangement = Arrangement.spacedBy(MessagesSortGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(FloraShellMessagesStrings.SORT_LABEL),
                color = FloraChrome.Colors.Gray,
                fontSize = FloraChrome.Type.BODY_SP.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                lineHeight = MessagesSortLine,
                maxLines = 1,
            )
            Icon(
                imageVector = FloraChromeIcons.ChevronDown,
                contentDescription = null,
                modifier = Modifier.size(MessagesSortChevron),
                tint = FloraChrome.Colors.WhiteTemplate,
            )
        }
        Spacer(modifier = Modifier.weight(1f))
        Row(
            horizontalArrangement = Arrangement.spacedBy(MessagesFolderGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            MessagesFolderButton(
                icon = FloraMessagesIcons.Folder,
                description = stringResource(FloraMessagesFolder.All.labelRes),
                selected = folder == FloraMessagesFolder.All,
                onClick = onSelectAll,
            )
            MessagesFolderButton(
                icon = FloraMessagesIcons.Archive,
                description = stringResource(FloraMessagesFolder.Archive.labelRes),
                selected = folder == FloraMessagesFolder.Archive,
                onClick = onSelectArchive,
            )
        }
    }
}

/** Source folder icon button: 36x35 slot, 18 dp icon, accent when selected. */
@Composable
private fun MessagesFolderButton(
    icon: ImageVector,
    description: String,
    selected: Boolean,
    onClick: () -> Unit,
) {
    Box(
        modifier = Modifier
            .width(MessagesFolderButtonWidth)
            .height(MessagesFolderButtonHeight)
            .clickable(
                interactionSource = null,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = description,
            modifier = Modifier.size(MessagesFolderIcon),
            tint = if (selected) FloraChrome.Colors.WhiteTemplate else FloraChrome.Colors.Gray,
        )
    }
}

/**
 * Source row of `conversation_list_row.tsx`: 45 dp avatar with the online dot,
 * the name/preview column and the optional unread badge in the 45 dp trailing
 * slot. The press is inert while the shell has no data plane.
 */
@Composable
private fun ConversationRow(conversation: FloraConversation) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(
                interactionSource = null,
                indication = null,
                role = Role.Button,
                onClick = {},
            ),
    ) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(
                modifier = Modifier
                    .weight(1f)
                    .padding(
                        start = MessagesRowPaddingLeft,
                        top = MessagesRowPaddingTop,
                        bottom = MessagesRowPaddingBottom,
                        end = if (conversation.unreadCount > 0) {
                            MessagesRowPaddingRightWithBadge
                        } else {
                            MessagesRowPaddingRight
                        },
                    ),
                horizontalArrangement = Arrangement.spacedBy(MessagesRowGap),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(modifier = Modifier.size(FloraChrome.Metrics.AVATAR_DP.dp)) {
                    FloraAvatar(
                        initials = floraAvatarInitials(conversation.displayName),
                        size = FloraChrome.Metrics.AVATAR_DP.dp,
                    )
                    if (conversation.online) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.BottomEnd)
                                .offset(x = MessagesOnlineDotOffset, y = MessagesOnlineDotOffset)
                                .size(MessagesOnlineDotSize)
                                .clip(CircleShape)
                                .background(FloraChrome.Colors.WhiteTemplate)
                                .border(
                                    width = MessagesOnlineDotBorder,
                                    color = FloraChrome.Colors.Bg,
                                    shape = CircleShape,
                                ),
                        )
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(MessagesRowTextGap),
                ) {
                    Text(
                        text = conversation.displayName,
                        color = FloraChrome.Colors.WhiteTemplate,
                        fontSize = FloraChrome.Type.BODY_SP.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                        lineHeight = MessagesNameLine,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = conversation.preview,
                        color = FloraChrome.Colors.Gray,
                        fontSize = FloraChrome.Type.BODY_SP.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                        lineHeight = MessagesPreviewLine,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (conversation.unreadCount > 0) {
                Box(
                    modifier = Modifier
                        .padding(end = MessagesTrailingMarginRight)
                        .width(MessagesTrailingSlot),
                    contentAlignment = Alignment.Center,
                ) {
                    Box(
                        modifier = Modifier
                            .defaultMinSize(minWidth = MessagesBadgeMinWidth)
                            .height(MessagesBadgeHeight)
                            .clip(RoundedCornerShape(MessagesBadgeRadius))
                            .background(FloraChrome.Colors.Signal)
                            .padding(horizontal = MessagesBadgePadding),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = messagesUnreadBadgeText(conversation.unreadCount),
                            color = FloraChrome.Colors.Bg,
                            fontSize = MessagesBadgeFont,
                            fontWeight = FontWeight.Light,
                            letterSpacing = MESSAGES_BADGE_TRACKING_SP.sp,
                            maxLines = 1,
                        )
                    }
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.overlay(MESSAGES_ROW_HAIRLINE_ALPHA)),
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, 30 dp side padding. */
@Composable
private fun MessagesEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = MessagesEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = MessagesEmptyHorizontal),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = MessagesEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
