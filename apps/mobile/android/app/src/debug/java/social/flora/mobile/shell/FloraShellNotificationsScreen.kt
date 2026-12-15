package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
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
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraChromeIcons
import social.flora.mobile.shell.chrome.FloraNotificationsIcons

/** Category filter of the `notifications` surface, in `NOTIFICATION_CATEGORY_TABS` order. */
internal enum class FloraNotificationsCategory(val labelRes: Int) {
    All(R.string.flora_shell_notifications_tab_all),
    Social(R.string.flora_shell_notifications_tab_social),
    Developer(R.string.flora_shell_notifications_tab_developer),
}

/** Notification kinds of `components/notifications/notification_row.tsx` (`NotificationDto.type`). */
internal enum class FloraNotificationType(val sourceType: String) {
    Like("like"),
    Follow("follow"),
    Reply("reply"),
    Developer("developer"),
}

/** One fixture row of the `notifications` list. */
internal data class FloraNotificationItem(
    val type: FloraNotificationType,
    val textRes: Int,
    val timeRes: Int,
    val unread: Boolean,
)

/** Source `hasSearch = search.trim().length > 0`. */
internal fun notificationsHasSearch(query: String): Boolean = query.trim().isNotEmpty()

/**
 * Source `emptyMessage(activeTab, hasSearch)`: a non-empty search wins over the
 * selected category; otherwise the category picks its own empty text.
 */
internal fun notificationsEmptyMessageRes(
    category: FloraNotificationsCategory,
    hasSearch: Boolean,
): Int = when {
    hasSearch -> R.string.flora_shell_notifications_empty_search
    category == FloraNotificationsCategory.Social ->
        R.string.flora_shell_notifications_empty_social
    category == FloraNotificationsCategory.Developer ->
        R.string.flora_shell_notifications_empty_developer
    else -> R.string.flora_shell_notifications_empty_all
}

/** Category filter a notification type belongs to. */
internal fun notificationsCategoryForType(
    type: FloraNotificationType,
): FloraNotificationsCategory = when (type) {
    FloraNotificationType.Like,
    FloraNotificationType.Follow,
    FloraNotificationType.Reply,
    -> FloraNotificationsCategory.Social

    FloraNotificationType.Developer -> FloraNotificationsCategory.Developer
}

/**
 * Static fixture of the `notifications` surface in source display order: an
 * unread like, a follow, a reply and a developer update. Text and relative time
 * are resource ids resolved in the composable; the shell has no notifications
 * data plane.
 */
internal val notificationsFixture: List<FloraNotificationItem> = listOf(
    FloraNotificationItem(
        type = FloraNotificationType.Like,
        textRes = R.string.flora_shell_notifications_fixture_like,
        timeRes = R.string.flora_shell_notifications_time_like,
        unread = true,
    ),
    FloraNotificationItem(
        type = FloraNotificationType.Follow,
        textRes = R.string.flora_shell_notifications_fixture_follow,
        timeRes = R.string.flora_shell_notifications_time_follow,
        unread = false,
    ),
    FloraNotificationItem(
        type = FloraNotificationType.Reply,
        textRes = R.string.flora_shell_notifications_fixture_reply,
        timeRes = R.string.flora_shell_notifications_time_reply,
        unread = false,
    ),
    FloraNotificationItem(
        type = FloraNotificationType.Developer,
        textRes = R.string.flora_shell_notifications_fixture_developer,
        timeRes = R.string.flora_shell_notifications_time_developer,
        unread = false,
    ),
)

/**
 * Rows the surface renders. A blank query keeps the fixture filtered by the
 * selected category; a non-empty query searches the whole fixture union over
 * the displayed text, case-insensitively, and ignores the category (the source
 * search branch wins). The source hits a remote endpoint; the shell has no data
 * plane, so the match runs locally over [allItems].
 */
internal fun notificationsVisibleItems(
    category: FloraNotificationsCategory,
    allItems: List<FloraNotificationItem>,
    searchQuery: String,
    textOf: (Int) -> String,
): List<FloraNotificationItem> {
    if (!notificationsHasSearch(searchQuery)) {
        return allItems.filter { item ->
            category == FloraNotificationsCategory.All ||
                notificationsCategoryForType(item.type) == category
        }
    }
    val query = searchQuery.trim().lowercase()
    return allItems.filter { item -> textOf(item.textRes).lowercase().contains(query) }
}

/** Declared boxes of `design/layout/mobile/notifications.json`, in fine cells. */
internal object FloraShellNotificationsGrid {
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

/** Box ids of `design/layout/mobile/notifications.json` exposed as Compose test tags. */
internal object FloraShellNotificationsTags {
    const val SEARCH = "search"
    const val EMPTY = "empty"
}

private val NotificationsSearchInset = 15.dp
private val NotificationsFilterHeight = 35.dp
private val NotificationsFilterTriggerHorizontal = 30.dp
private val NotificationsClearHorizontal = 15.dp
private val NotificationsFilterIconSize = 16.dp
private val NotificationsIconWrapSize = 45.dp
private val NotificationsIconSize = 20.dp
private val NotificationsRowStart = 15.dp
private val NotificationsRowEnd = 25.dp
private val NotificationsRowTop = 29.dp
private val NotificationsRowBottom = 28.dp
private val NotificationsRowGap = 15.dp
private val NotificationsBodyGap = 5.dp
private val NotificationsTextLine = 20.sp
private val NotificationsMenuMinWidth = 220.dp
private val NotificationsMenuRadius = 12.dp
private val NotificationsMenuLeft = 15.dp
private val NotificationsMenuTop = 40.dp
private val NotificationsMenuHorizontal = 15.dp
private val NotificationsMenuVertical = 10.dp
private val NotificationsEmptyTop = 45.dp
private val NotificationsEmptyHorizontal = 30.dp
private val NotificationsEmptyLine = 22.sp
private val NotificationLikeColor = Color(0xFFF91880)
private val NotificationDeveloperColor = Color(0xFF1D9BF0)
private const val NOTIFICATIONS_ICON_WRAP_ALPHA = 0.15f
private const val NOTIFICATIONS_ACCENT_WRAP_ALPHA = 0.20f
private const val NOTIFICATIONS_UNREAD_ALPHA = 0.06f
private const val NOTIFICATIONS_HAIRLINE_ALPHA = 0.06f
private const val NOTIFICATIONS_MENU_BORDER_ALPHA = 0.12f
private const val NOTIFICATIONS_MENU_ACTIVE_ALPHA = 0.08f

/**
 * The list scrolls under the absolute [social.flora.mobile.shell.chrome.FloraTabBar], so
 * its last row must be able to clear the 59 dp bar and the navigation-bar inset.
 */
@Composable
private fun notificationsListBottomInset() =
    (FloraChrome.Metrics.TAB_BAR_DP + FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP + 15).dp +
        WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

/**
 * Debug `notifications` surface (source:
 * `apps/mobile/app/(tabs)/notifications/index.tsx`,
 * `components/notifications/notification_row.tsx` and
 * `components/notifications/notification_category_picker.tsx`).
 *
 * The source header lives in the app chrome. The shell has no notifications data
 * plane: the swap row is either the category filter dropdown with the inert
 * `Очистить` action or the two search tags, the list renders the source-like
 * fixture rows, and the local category/search filter picks the source empty
 * state. The clear modal, pull-to-refresh, pager and per-row read marking are
 * residual.
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/notifications.json`: `top_bar` 0..17 is the chrome host,
 * `search` 18..24 is the single 35 dp swap row and `empty` 25..155 is the list
 * viewport, so both content boxes span the full frame width. Box ids double as
 * test tags, which are exposed to UIAutomator as resource ids.
 */
@Composable
internal fun NotificationsScreen(modifier: Modifier, searchQuery: String = "") {
    val boxes = FloraShellNotificationsGrid
    var selectedCategoryIndex by rememberSaveable { mutableIntStateOf(0) }
    var selectedSearchTagIndex by rememberSaveable { mutableIntStateOf(0) }
    var filterOpen by rememberSaveable { mutableStateOf(false) }
    val category = FloraNotificationsCategory.entries[selectedCategoryIndex]
    val hasSearch = notificationsHasSearch(searchQuery)
    val fixtureTexts = mapOf(
        R.string.flora_shell_notifications_fixture_like to
            stringResource(R.string.flora_shell_notifications_fixture_like),
        R.string.flora_shell_notifications_fixture_follow to
            stringResource(R.string.flora_shell_notifications_fixture_follow),
        R.string.flora_shell_notifications_fixture_reply to
            stringResource(R.string.flora_shell_notifications_fixture_reply),
        R.string.flora_shell_notifications_fixture_developer to
            stringResource(R.string.flora_shell_notifications_fixture_developer),
    )
    val items = notificationsVisibleItems(category, notificationsFixture, searchQuery) { textRes ->
        fixtureTexts.getValue(textRes)
    }
    val emptyMessageRes = notificationsEmptyMessageRes(category, hasSearch)
    val showFilterMenu = filterOpen && !hasSearch

    Box(modifier = modifier) {
        Column(modifier = Modifier.fillMaxSize()) {
            Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.SEARCH_GAP)))

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(FloraShellGrid.cells(boxes.SEARCH_HEIGHT))
                    .testTag(FloraShellNotificationsTags.SEARCH)
                    .padding(horizontal = NotificationsSearchInset),
            ) {
                if (hasSearch) {
                    FloraChipStrip(
                        chips = listOf(
                            stringResource(R.string.flora_shell_notifications_search_tag_general),
                            stringResource(R.string.flora_shell_notifications_search_tag_exact),
                        ),
                        selectedIndex = selectedSearchTagIndex,
                        onSelect = { selectedSearchTagIndex = it },
                    )
                } else {
                    Row(
                        modifier = Modifier.fillMaxSize(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        NotificationFilterTrigger(
                            category = category,
                            open = showFilterMenu,
                            onClick = { filterOpen = !filterOpen },
                        )
                        NotificationsClearAction()
                    }
                }
            }

            Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.EMPTY_GAP)))

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(FloraShellGrid.cells(boxes.EMPTY_HEIGHT))
                    .testTag(FloraShellNotificationsTags.EMPTY),
            ) {
                if (items.isEmpty()) {
                    NotificationsEmptyHint(emptyMessageRes)
                } else {
                    LazyColumn(
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(bottom = notificationsListBottomInset()),
                    ) {
                        items(
                            items = items,
                            key = { item -> item.textRes },
                        ) { item ->
                            NotificationRow(item)
                        }
                    }
                }
            }
        }

        if (showFilterMenu) {
            Box(
                modifier = Modifier
                    .matchParentSize()
                    .clickable(
                        interactionSource = null,
                        indication = null,
                        onClick = { filterOpen = false },
                    ),
            )
            NotificationFilterMenu(
                selected = category,
                onSelect = { index ->
                    selectedCategoryIndex = index
                    filterOpen = false
                },
                modifier = Modifier.padding(
                    start = NotificationsMenuLeft,
                    top = NotificationsMenuTop,
                ),
            )
        }
    }
}

/** Source filter trigger: active category label and a 16 dp chevron, 35 dp tall. */
@Composable
private fun NotificationFilterTrigger(
    category: FloraNotificationsCategory,
    open: Boolean,
    onClick: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .height(NotificationsFilterHeight)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = NotificationsFilterTriggerHorizontal),
        horizontalArrangement = Arrangement.spacedBy(NotificationsBodyGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = stringResource(category.labelRes),
            color = if (open) {
                FloraChrome.Colors.WhiteTemplate
            } else {
                FloraChrome.Colors.Gray
            },
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = FloraChrome.Type.CHIP_LABEL_SP.sp,
            maxLines = 1,
        )
        Icon(
            imageVector = FloraChromeIcons.ChevronDown,
            contentDescription = null,
            modifier = Modifier
                .size(NotificationsFilterIconSize)
                .rotate(if (open) 180f else 0f),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
    }
}

/** Inert `Очистить` action: the clear modal is residual in the debug shell. */
@Composable
private fun NotificationsClearAction() {
    Row(
        modifier = Modifier
            .height(NotificationsFilterHeight)
            .padding(horizontal = NotificationsClearHorizontal),
        horizontalArrangement = Arrangement.spacedBy(NotificationsBodyGap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = stringResource(R.string.flora_shell_notifications_clear),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            maxLines = 1,
        )
        Icon(
            imageVector = FloraChromeIcons.Close,
            contentDescription = null,
            modifier = Modifier.size(NotificationsFilterIconSize),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
    }
}

/** Source `DropdownMenuOverlay`: surface menu with the three category options. */
@Composable
private fun NotificationFilterMenu(
    selected: FloraNotificationsCategory,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val menuShape = RoundedCornerShape(NotificationsMenuRadius)
    Column(
        modifier = modifier
            .width(NotificationsMenuMinWidth)
            .clip(menuShape)
            .background(FloraChrome.Colors.Surface)
            .border(
                width = 1.dp,
                color = FloraChrome.Colors.overlay(NOTIFICATIONS_MENU_BORDER_ALPHA),
                shape = menuShape,
            ),
    ) {
        FloraNotificationsCategory.entries.forEachIndexed { index, category ->
            val active = category == selected
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .background(
                        if (active) {
                            FloraChrome.Colors.overlay(NOTIFICATIONS_MENU_ACTIVE_ALPHA)
                        } else {
                            Color.Transparent
                        },
                    )
                    .clickable(
                        interactionSource = null,
                        indication = null,
                        role = Role.Button,
                        onClick = { onSelect(index) },
                    )
                    .padding(
                        horizontal = NotificationsMenuHorizontal,
                        vertical = NotificationsMenuVertical,
                    ),
            ) {
                Text(
                    text = stringResource(category.labelRes),
                    color = if (active) {
                        FloraChrome.Colors.WhiteTemplate
                    } else {
                        FloraChrome.Colors.Gray
                    },
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = NotificationsTextLine,
                    maxLines = 1,
                )
            }
        }
    }
}

/** Source `NotificationRow`: 45 dp icon wrap, text/time column and hairline. */
@Composable
private fun NotificationRow(item: FloraNotificationItem) {
    val icon = when (item.type) {
        FloraNotificationType.Like -> FloraNotificationsIcons.Heart
        FloraNotificationType.Follow,
        FloraNotificationType.Reply,
        -> FloraNotificationsIcons.Undo

        FloraNotificationType.Developer -> FloraNotificationsIcons.Globe
    }
    val iconColor = when (item.type) {
        FloraNotificationType.Like -> NotificationLikeColor
        FloraNotificationType.Follow,
        FloraNotificationType.Reply,
        -> FloraChrome.Colors.WhiteTemplate

        FloraNotificationType.Developer -> NotificationDeveloperColor
    }
    val iconWrapColor = when (item.type) {
        FloraNotificationType.Like ->
            NotificationLikeColor.copy(alpha = NOTIFICATIONS_ICON_WRAP_ALPHA)
        FloraNotificationType.Follow,
        FloraNotificationType.Reply,
        -> FloraChrome.Colors.overlay(NOTIFICATIONS_ACCENT_WRAP_ALPHA)

        FloraNotificationType.Developer ->
            NotificationDeveloperColor.copy(alpha = NOTIFICATIONS_ICON_WRAP_ALPHA)
    }

    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .background(
                    if (item.unread) {
                        FloraChrome.Colors.overlay(NOTIFICATIONS_UNREAD_ALPHA)
                    } else {
                        Color.Transparent
                    },
                )
                .padding(
                    start = NotificationsRowStart,
                    end = NotificationsRowEnd,
                    top = NotificationsRowTop,
                    bottom = NotificationsRowBottom,
                ),
            horizontalArrangement = Arrangement.spacedBy(NotificationsRowGap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(NotificationsIconWrapSize)
                    .clip(CircleShape)
                    .background(iconWrapColor),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = icon,
                    contentDescription = null,
                    modifier = Modifier.size(NotificationsIconSize),
                    tint = iconColor,
                )
            }
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(NotificationsBodyGap),
            ) {
                Text(
                    text = stringResource(item.textRes),
                    color = FloraChrome.Colors.WhiteTemplate,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = if (item.unread) {
                        FontWeight.Medium
                    } else {
                        FontWeight.Light
                    },
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = NotificationsTextLine,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(item.timeRes),
                    color = FloraChrome.Colors.Gray,
                    fontSize = FloraChrome.Type.BODY_SP.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                    lineHeight = NotificationsTextLine,
                    maxLines = 1,
                )
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.overlay(NOTIFICATIONS_HAIRLINE_ALPHA)),
        )
    }
}

/** Source `emptyHint`: gray, centered, `marginTop 45`, 30 dp side padding. */
@Composable
private fun NotificationsEmptyHint(messageRes: Int) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(top = NotificationsEmptyTop),
    ) {
        Text(
            text = stringResource(messageRes),
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = NotificationsEmptyHorizontal),
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = NotificationsEmptyLine,
            textAlign = TextAlign.Center,
        )
    }
}
