package social.flora.mobile.feature.shell

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import social.flora.design.FLORA_MOBILE_PLATFORM
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.design.TrellisBox
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.tokens.FloraTrellis
import social.flora.ui.FloraDrawer
import social.flora.ui.FloraDrawerItem
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTopBar

/** Open/closed state of the shell drawer menu. */
@Stable
class FloraShellMenuState {
    var isOpen: Boolean by mutableStateOf(false)
        private set

    fun open() {
        isOpen = true
    }

    fun close() {
        isOpen = false
    }

    fun toggle() {
        isOpen = !isOpen
    }
}

@Composable
fun rememberFloraShellMenuState(): FloraShellMenuState = remember { FloraShellMenuState() }

/** Composition-local menu state; null hides menu entry points (auth surfaces). */
val LocalFloraShellMenu = staticCompositionLocalOf<FloraShellMenuState?> { null }

/** True when the mobile layout of [surface] declares a box [boxId]. */
internal fun surfaceDeclaresMobileBox(surface: FloraSurface, boxId: String): Boolean =
    FloraTrellis.boxes.any {
        it.platform == FLORA_MOBILE_PLATFORM && it.surface == surface.id && it.id == boxId
    }

/** Destination opened by a drawer entry. */
internal fun surfaceForDrawer(item: FloraDrawerItem): FloraSurface = when (item) {
    FloraDrawerItem.PEOPLE -> FloraSurface.PEOPLE
    FloraDrawerItem.COMMUNITIES -> FloraSurface.COMMUNITIES
    FloraDrawerItem.SETTINGS -> FloraSurface.SETTINGS
    FloraDrawerItem.CONTRIBUTE -> FloraSurface.CONTRIBUTE
}

/** Drawer entry highlighted for the current surface, if any. */
internal fun drawerItemFor(surface: FloraSurface): FloraDrawerItem? = when (surface) {
    FloraSurface.PEOPLE -> FloraDrawerItem.PEOPLE
    FloraSurface.COMMUNITIES,
    FloraSurface.COMMUNITY,
    FloraSurface.COMMUNITY_SETTINGS,
    -> FloraDrawerItem.COMMUNITIES

    FloraSurface.SETTINGS,
    FloraSurface.SETTINGS_ACCOUNT,
    FloraSurface.SETTINGS_CUSTOMIZATION,
    FloraSurface.SETTINGS_FEED,
    FloraSurface.SETTINGS_NOTIFICATIONS,
    FloraSurface.SETTINGS_PRIVACY,
    FloraSurface.SETTINGS_SECURITY,
    FloraSurface.SETTINGS_UPDATES,
    -> FloraDrawerItem.SETTINGS

    FloraSurface.CONTRIBUTE -> FloraDrawerItem.CONTRIBUTE
    else -> null
}

/**
 * Renders the bottom [FloraTabBar] inside the declared `tab_bar` box of a tab
 * surface. Must be composed inside the surface's `TrellisFrame`; non-tab
 * surfaces and surfaces without a `tab_bar` box render nothing.
 */
@Composable
fun FloraTabBarForSurface(
    runtime: FloraRuntime,
    surface: FloraSurface,
    modifier: Modifier = Modifier,
) {
    val tab = surface.tab ?: return
    if (!surfaceDeclaresMobileBox(surface, "tab_bar")) return
    TrellisBox(id = "tab_bar", modifier = modifier) {
        FloraTabBar(
            selected = tab,
            onSelect = { next -> runtime.navigator.selectTab(next) },
            modifier = Modifier.align(Alignment.BottomCenter),
        )
    }
}

/** Top bar with the shell menu button wired to [LocalFloraShellMenu]. */
@Composable
fun FloraShellTopBar(
    title: String,
    modifier: Modifier = Modifier,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val menu = LocalFloraShellMenu.current
    FloraTopBar(
        title = title,
        modifier = modifier,
        onMenuClick = menu?.let { state -> { state.open() } },
        actions = actions,
    )
}

/**
 * Drawer host: overlays the shell screen while [state] is open. Selecting an
 * entry closes the drawer and navigates through the navigator; the scrim and
 * system back close it without changing the route. Panel width mirrors RN
 * `min(20 * grid, round(windowWidth * 0.78))`.
 */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun FloraShellMenuOverlay(
    runtime: FloraRuntime,
    state: FloraShellMenuState,
    modifier: Modifier = Modifier,
    accountName: String? = null,
    accountHandle: String? = null,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val fixture = LocalFloraShellFixture.current
    val route by runtime.navigator.route.collectAsState()
    var openedOnRoute by remember { mutableStateOf(route) }
    val progress = remember { Animatable(if (state.isOpen) 1f else 0f) }
    var presented by remember { mutableStateOf(state.isOpen) }

    LaunchedEffect(route) {
        if (route != openedOnRoute) {
            openedOnRoute = route
            state.close()
        }
    }
    LaunchedEffect(state.isOpen, fixture) {
        if (state.isOpen) {
            presented = true
            if (fixture == FloraShellFixture.FeedMenuSheet) {
                progress.snapTo(1f)
            } else {
                progress.snapTo(0f)
                progress.animateTo(
                    targetValue = 1f,
                    animationSpec = tween(FloraMotion.OPEN_MS, easing = FloraEasing.Open),
                )
            }
        } else {
            if (fixture == FloraShellFixture.FeedMenuSheet) {
                progress.snapTo(0f)
            } else {
                progress.animateTo(
                    targetValue = 0f,
                    animationSpec = tween(FloraMotion.OPEN_MS, easing = FloraEasing.Open),
                )
            }
            presented = false
        }
    }
    if (!presented) return
    BackHandler { state.close() }

    val windowWidthDp = LocalConfiguration.current.screenWidthDp
    val panelWidth = drawerPanelWidthDp(windowWidthDp, sPx(300)).dp
    val panelWidthPx = with(LocalDensity.current) { panelWidth.toPx() }
    val scrimLabel = strings.get("mobile.common.close_menu")
    val accountDescription = if (accountName.isNullOrBlank()) {
        strings.get("mobile.settings.section.account")
    } else {
        drawerAccountDescription(accountName, strings.get("mobile.settings.section.account"))
    }
    Box(
        modifier = modifier
            .fillMaxSize()
            .then(
                if (fixture == FloraShellFixture.FeedMenuSheet) {
                    // Compose 1.7 drops semantics covered by an accessibility
                    // overlay, while the RN baseline exposes feed and drawer
                    // nodes together; keep the feed tree measurable in the
                    // deterministic `feed_menu_sheet` fixture.
                    Modifier.clearAndSetSemantics {}
                } else {
                    Modifier.semantics { testTagsAsResourceId = true }
                },
            ),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(ScrimColor.copy(alpha = SCRIM_ALPHA * progress.value))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClickLabel = scrimLabel,
                    role = Role.Button,
                    onClick = { state.close() },
                )
                .semantics { contentDescription = scrimLabel },
        )
        Box(
            modifier = Modifier
                .fillMaxHeight()
                .width(panelWidth)
                .align(Alignment.CenterStart)
                .graphicsLayer { translationX = -panelWidthPx * (1f - progress.value) }
                .background(palette.bg)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                ),
        ) {
            FloraDrawer(
                selected = drawerItemFor(route.surface),
                onSelect = { item ->
                    state.close()
                    runtime.navigator.navigate(FloraRoute(surfaceForDrawer(item)))
                },
                modifier = Modifier.fillMaxSize(),
                accountName = accountName,
                accountHandle = accountHandle,
                accountDescription = accountDescription,
                onAccountClick = {
                    state.close()
                    runtime.navigator.navigate(FloraRoute(FloraSurface.PROFILE))
                },
                testTag = "flora_drawer",
            )
        }
    }
}

/** RN `min(PANEL_MAX_WIDTH, Math.round(windowWidth * PANEL_WIDTH_RATIO))`. */
internal fun drawerPanelWidthDp(windowWidthDp: Int, maxWidthDp: Int): Int =
    minOf(maxWidthDp, (windowWidthDp * PANEL_WIDTH_RATIO).roundToInt())

/** RN `me ? "Настройки аккаунта: ${displayName}" : "Настройки аккаунта"` a11y label. */
internal fun drawerAccountDescription(accountName: String?, fallback: String): String =
    accountName?.trim()?.takeIf { it.isNotEmpty() }?.let { "Настройки аккаунта: $it" } ?: fallback

private val ScrimColor = Color(0xFF060A0C)
private const val SCRIM_ALPHA: Float = 0.55f
private const val PANEL_WIDTH_RATIO: Float = 0.78f
