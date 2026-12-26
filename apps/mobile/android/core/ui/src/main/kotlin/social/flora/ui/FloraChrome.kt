package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/** Bottom navigation tabs of the Flora shell. */
enum class FloraTab { FEED, MUSIC, MESSAGES, NOTIFICATIONS, PROFILE }

/** Localized tab labels; defaults come from `mobile.shell.tab.*`. */
@Immutable
data class FloraTabLabels(
    val feed: String,
    val music: String,
    val messages: String,
    val notifications: String,
    val profile: String,
) {
    fun labelFor(tab: FloraTab): String = when (tab) {
        FloraTab.FEED -> feed
        FloraTab.MUSIC -> music
        FloraTab.MESSAGES -> messages
        FloraTab.NOTIFICATIONS -> notifications
        FloraTab.PROFILE -> profile
    }
}

@Composable
fun floraDefaultTabLabels(): FloraTabLabels {
    val strings = LocalFloraStrings.current
    return FloraTabLabels(
        feed = strings.get("mobile.shell.tab.feed"),
        music = strings.get("mobile.shell.tab.music"),
        messages = strings.get("mobile.shell.tab.messages"),
        notifications = strings.get("mobile.shell.tab.notifications"),
        profile = strings.get("mobile.shell.tab.profile"),
    )
}

/**
 * Five-tab bottom bar matching the RN `BottomTabBar` geometry: hairline over
 * `bg`, 10 dp top pad, 49 dp item row, 25 dp SVG nav icons (music 0.9x) inside
 * a 31x28 dp wrapper with 5 dp item padding, bottom safe-area inset.
 */
@Composable
fun FloraTabBar(
    selected: FloraTab?,
    onSelect: (FloraTab) -> Unit,
    modifier: Modifier = Modifier,
    labels: FloraTabLabels = floraDefaultTabLabels(),
    badges: Map<FloraTab, Int> = emptyMap(),
    containerColor: Color = LocalFloraPalette.current.bg,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val bottomInset = maxOf(navBottom, sPx(8).dp)
    val iconNudgePx = with(LocalDensity.current) { (1f / 3f).dp.toPx() }
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(59).dp + bottomInset)
            .background(containerColor)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.hairline),
        )
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(10).dp)
                .height(sPx(49).dp)
                .selectableGroup(),
        ) {
            FloraTab.entries.forEach { tab ->
                val focused = selected == tab
                val tint = if (focused) palette.accent else palette.gray
                val badgeCount = badges[tab] ?: 0
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .padding(sPx(5).dp)
                        .selectable(
                            selected = focused,
                            onClick = { onSelect(tab) },
                            role = Role.Tab,
                        )
                        .semantics { contentDescription = labels.labelFor(tab) },
                    contentAlignment = Alignment.TopCenter,
                ) {
                    Box(
                        modifier = Modifier.size(width = 31.dp, height = 28.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = rnTabIcon(tab),
                            contentDescription = null,
                            tint = tint,
                            modifier = Modifier
                                .size(if (tab == FloraTab.MUSIC) sPx(23).dp else sPx(25).dp)
                                .graphicsLayer { translationX = iconNudgePx },
                        )
                        if (badgeCount > 0) {
                            FloraBadge(
                                count = badgeCount,
                                modifier = Modifier.align(Alignment.TopEnd),
                            )
                        }
                    }
                }
            }
        }
    }
}

private fun rnTabIcon(tab: FloraTab): ImageVector = when (tab) {
    FloraTab.FEED -> RnTabIcons.feed
    FloraTab.MUSIC -> RnTabIcons.music
    FloraTab.MESSAGES -> RnTabIcons.messages
    FloraTab.NOTIFICATIONS -> RnTabIcons.notifications
    FloraTab.PROFILE -> RnTabIcons.profile
}

/** Top-level drawer destinations (People / Communities / Settings / Contribute). */
enum class FloraDrawerItem { PEOPLE, COMMUNITIES, SETTINGS, CONTRIBUTE }

/** Localized drawer labels; the account label comes from `mobile.settings.section.account`. */
@Immutable
data class FloraDrawerLabels(
    val people: String,
    val communities: String,
    val settings: String,
    val contribute: String,
    val account: String,
) {
    fun labelFor(item: FloraDrawerItem): String = when (item) {
        FloraDrawerItem.PEOPLE -> people
        FloraDrawerItem.COMMUNITIES -> communities
        FloraDrawerItem.SETTINGS -> settings
        FloraDrawerItem.CONTRIBUTE -> contribute
    }
}

@Composable
fun floraDefaultDrawerLabels(): FloraDrawerLabels {
    val strings = LocalFloraStrings.current
    return FloraDrawerLabels(
        people = strings.get("mobile.people.title"),
        communities = strings.get("mobile.communities.title"),
        settings = strings.get("mobile.settings.title"),
        contribute = strings.get("mobile.contribute.title"),
        account = strings.get("mobile.settings.section.account"),
    )
}

/** Default avatar circle of RN `FloraAvatar` (`resolveDefaultAvatarColor`). */
private val DrawerAvatarColor = Color(0xFF303132)

/**
 * RN `FeedHamburgerMenu` panel (`components/feed_hamburger_menu.tsx`):
 * `bg` surface with a hairline right border, 20 dp side insets and safe-area
 * top/bottom padding, 45 dp header (FLORA mark + wordmark), four 45 dp menu
 * items with 30 dp gaps and the 45 dp account card pinned to the bottom.
 */
@Composable
fun FloraDrawer(
    selected: FloraDrawerItem? = null,
    onSelect: (FloraDrawerItem) -> Unit,
    modifier: Modifier = Modifier,
    accountName: String? = null,
    accountHandle: String? = null,
    accountDescription: String? = null,
    onAccountClick: (() -> Unit)? = null,
    labels: FloraDrawerLabels = floraDefaultDrawerLabels(),
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    // RN `StyleSheet.hairlineWidth` on the 3 px/dp device is one physical pixel.
    val hairlineWidth = with(density) { 1f.toDp() }
    val displayName = accountName?.trim()?.takeIf { it.isNotEmpty() }
    val handle = accountHandle?.trim()?.takeIf { it.isNotEmpty() }
    val metaLabel = displayName ?: labels.account
    val accountA11y = accountDescription ?: metaLabel
    Box(
        modifier = modifier
            .fillMaxSize()
            .background(palette.bg)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(
                    start = sPx(20).dp,
                    end = sPx(20).dp,
                    top = statusTop + sPx(15).dp,
                    bottom = navBottom + sPx(15).dp,
                ),
        ) {
            DrawerHeader()
            Spacer(Modifier.height(sPx(45).dp))
            Column(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .padding(top = sPx(15).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                FloraDrawerItem.entries.forEach { item ->
                    DrawerNavItem(
                        item = item,
                        selected = selected == item,
                        label = labels.labelFor(item),
                        onSelect = onSelect,
                    )
                }
            }
            DrawerAccountCard(
                displayName = metaLabel,
                handle = handle,
                description = accountA11y,
                onClick = onAccountClick,
            )
        }
        Box(
            modifier = Modifier
                .align(Alignment.CenterEnd)
                .width(hairlineWidth)
                .fillMaxHeight()
                .background(palette.overlay(0.06f)),
        )
    }
}

@Composable
private fun DrawerHeader() {
    val palette = LocalFloraPalette.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = sPx(45).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Box(
                modifier = Modifier
                    .size(sPx(30).dp)
                    .background(
                        palette.accentGreenOverlay20,
                        RoundedCornerShape(sPx(10).dp),
                    )
                    .clip(RoundedCornerShape(sPx(10).dp)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = FloraDrawerIcons.logoMark,
                    contentDescription = null,
                    tint = palette.greenLight,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            Text(
                text = "FLORA",
                modifier = Modifier.rnTrimTrailingTrackingPx(),
                style = rnTextStyle(
                    fontSize = 17,
                    weight = FontWeight.Light,
                    color = palette.greenLight,
                    letterSpacing = 4.0,
                ),
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun DrawerNavItem(
    item: FloraDrawerItem,
    selected: Boolean,
    label: String,
    onSelect: (FloraDrawerItem) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val tint = if (selected) palette.greenLight else palette.whiteTemplate
    // RN Expo Ionicons glyph sits one physical pixel higher in the 30 dp wrap.
    val heartNudgePx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = sPx(45).dp)
            .clip(RoundedCornerShape(sPx(12).dp))
            .background(if (pressed) palette.overlay(0.06f) else Color.Transparent)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = { onSelect(item) },
            )
            .semantics { contentDescription = label }
            .padding(end = sPx(15).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Box(
            modifier = Modifier.size(sPx(30).dp),
            contentAlignment = Alignment.Center,
        ) {
            when (item) {
                FloraDrawerItem.PEOPLE -> Icon(
                    imageVector = FloraDrawerIcons.people,
                    contentDescription = null,
                    tint = tint,
                    modifier = Modifier.size(sPx(24).dp),
                )

                FloraDrawerItem.COMMUNITIES -> Icon(
                    imageVector = FloraDrawerIcons.communities,
                    contentDescription = null,
                    tint = tint,
                    modifier = Modifier.size(sPx(20).dp),
                )

                FloraDrawerItem.SETTINGS -> Icon(
                    imageVector = FloraDrawerIcons.settings,
                    contentDescription = null,
                    tint = tint,
                    modifier = Modifier.size(sPx(22).dp),
                )

                FloraDrawerItem.CONTRIBUTE -> Ionicon(
                    name = "heart",
                    size = sPx(22).sp,
                    color = tint,
                    modifier = Modifier.graphicsLayer { translationY = heartNudgePx },
                )
            }
        }
        Text(
            text = label,
            modifier = Modifier.rnTrimTrailingTrackingPx(),
            style = rnTextStyle(
                fontSize = 16,
                weight = FontWeight.Light,
                color = tint,
                letterSpacing = 0.48,
            ),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun DrawerAccountCard(
    displayName: String,
    handle: String?,
    description: String,
    onClick: (() -> Unit)?,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = sPx(15).dp)
            .clip(RoundedCornerShape(sPx(12).dp))
            .background(if (pressed) palette.overlay(0.06f) else Color.Transparent)
            .then(
                if (onClick != null) {
                    Modifier
                        .clickable(
                            interactionSource = interaction,
                            indication = null,
                            role = Role.Button,
                            onClick = onClick,
                        )
                        .semantics { contentDescription = description }
                } else {
                    Modifier
                },
            )
            .padding(vertical = sPx(9).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        DrawerAvatar(initials = drawerAvatarInitials(displayName, handle))
        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
        ) {
            Text(
                text = displayName,
                modifier = Modifier.rnTrimTrailingTrackingPx(),
                style = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.45,
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (handle != null) {
                Text(
                    text = handle,
                    modifier = Modifier.rnTrimTrailingTrackingPx(),
                    style = rnTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        letterSpacing = 0.45,
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** RN `FloraAvatar` default art: graphite circle, hairline ring and initials. */
@Composable
private fun DrawerAvatar(initials: String) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val sizeDp = sPx(45)
    val borderPx = with(density) { 1.dp.toPx() }
    val initialsSize = maxOf(kegl(12), (sizeDp * 0.36f).roundToInt())
    Box(
        modifier = Modifier
            .size(sizeDp.dp)
            .drawBehind {
                val outerRadius = size.minDimension / 2f - 0.5f
                drawCircle(color = DrawerAvatarColor, radius = outerRadius)
                drawCircle(
                    color = palette.overlay(0.08f),
                    radius = outerRadius - borderPx / 2f,
                    style = Stroke(width = borderPx),
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = initials,
            style = rnTextStyle(
                fontSize = initialsSize,
                weight = FontWeight.Light,
                color = palette.greenLight,
                letterSpacing = 0.48,
            ),
            maxLines = 1,
        )
    }
}

/** RN `profileInitials(displayName, username)` for the drawer account card. */
private fun drawerAvatarInitials(displayName: String, username: String?): String {
    val display = displayName.trim()
    if (display.length >= 2) return display.take(2).uppercase()
    val handle = username?.trim()?.replace(Regex("^@+"), "").orEmpty()
    val handleOk = handle.length >= 2 && handle.any { it != '_' }
    return when {
        display.length == 1 -> (display + if (handleOk) handle.first() else '?').take(2).uppercase()
        !handleOk -> "?"
        handle.length >= 1 -> handle.take(2).uppercase()
        else -> "?"
    }
}

/**
 * Screen top bar: leading menu or back button, single-line title and an
 * actions slot at the end. RTL mirroring comes from `start`/`end` layout and
 * the auto-mirrored Material back glyph.
 */
@Composable
fun FloraTopBar(
    title: String,
    modifier: Modifier = Modifier,
    onMenuClick: (() -> Unit)? = null,
    onBackClick: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    containerColor: Color = Color.Transparent,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    Row(
        modifier = modifier
            .fillMaxSize()
            .background(containerColor)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier)
            .padding(horizontal = sPx(2).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when {
            onBackClick != null -> {
                FloraIconButton(
                    icon = FloraIcons.arrowBack,
                    contentDescription = strings.get("mobile.common.back"),
                    onClick = onBackClick,
                    modifier = Modifier.size(sPx(40).dp),
                    iconSize = sPx(24).dp,
                )
            }

            onMenuClick != null -> {
                FloraIconButton(
                    icon = FloraIcons.menu,
                    contentDescription = strings.get("mobile.common.menu"),
                    onClick = onMenuClick,
                    modifier = Modifier.size(sPx(40).dp),
                    iconSize = sPx(24).dp,
                )
            }
        }
        Box(
            modifier = Modifier
                .weight(1f)
                .padding(horizontal = sPx(6).dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            FloraText(
                text = title,
                style = FloraTextStyles.title(),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            content = actions,
        )
    }
}

/** Sub-screen header: back button, title and trailing actions. */
@Composable
fun FloraScreenHeader(
    title: String,
    modifier: Modifier = Modifier,
    onBack: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    testTag: String? = null,
) {
    FloraTopBar(
        title = title,
        modifier = modifier,
        onBackClick = onBack,
        actions = actions,
        testTag = testTag,
    )
}
