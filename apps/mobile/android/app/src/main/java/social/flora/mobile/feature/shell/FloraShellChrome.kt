package social.flora.mobile.feature.shell

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import social.flora.design.FLORA_MOBILE_PLATFORM
import social.flora.design.FloraDrawerTiming
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.FloraSettle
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
import social.flora.ui.FloraActivity
import social.flora.ui.FloraActivityReason
import social.flora.ui.FloraDrawer
import social.flora.ui.FloraDrawerItem
import social.flora.ui.FloraTab
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTopBar

/**
 * Open/closed state and pointer-driven progress of the shell drawer menu.
 * `progress` mirrors RN `FeedHamburgerMenu` shared value (0 closed .. 1 open):
 * the panel translates by `-panelWidth * (1 - progress)` and the scrim fades
 * with it, so edge and panel drags follow the finger continuously.
 */
@Stable
class FloraShellMenuState {
    var isOpen: Boolean by mutableStateOf(false)
        private set

    /** Current visual progress of the drawer (0f closed, 1f open). */
    internal var progress: Float by mutableFloatStateOf(0f)

    /** True while the overlay layer (scrim + panel) is composed. */
    internal var presented: Boolean by mutableStateOf(false)

    /** Target committed by a gesture so the state effect skips a second animation. */
    internal var gestureTarget: Boolean? = null

    internal var motionJob: Job? = null
    internal val dragOwner: Any = Any()

    fun open() {
        isOpen = true
    }

    fun close() {
        isOpen = false
    }

    fun toggle() {
        isOpen = !isOpen
    }

    internal fun cancelMotion() {
        motionJob?.cancel()
        motionJob = null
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
 * entry closes the drawer and navigates through the navigator as before. The
 * panel slides with `FloraDrawerTiming` open/close curves, follows the finger
 * while dragged (edge-open from the content host, drag-close on the panel),
 * and fades the scrim with `state.progress`. The scrim and system back close
 * it without changing the route. Panel width mirrors RN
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
    val scope = rememberCoroutineScope()

    LaunchedEffect(route) {
        if (route != openedOnRoute) {
            openedOnRoute = route
            state.close()
        }
    }
    LaunchedEffect(state.isOpen, fixture) {
        val open = state.isOpen
        if (state.gestureTarget == open) {
            state.gestureTarget = null
            return@LaunchedEffect
        }
        state.cancelMotion()
        if (fixture == FloraShellFixture.FeedMenuSheet) {
            state.progress = if (open) 1f else 0f
            state.presented = open
            return@LaunchedEffect
        }
        if (open) {
            state.presented = true
            if (state.progress >= 1f) return@LaunchedEffect
            val start = state.progress
            val durationMs = drawerOpenDurationMs(start)
            state.motionJob = scope.launch {
                animate(
                    initialValue = start,
                    targetValue = 1f,
                    animationSpec = tween(
                        durationMillis = durationMs,
                        easing = FloraEasing.Open,
                    ),
                ) { value, _ -> state.progress = value }
                state.progress = 1f
            }
        } else {
            if (state.progress <= 0f) {
                state.presented = false
                return@LaunchedEffect
            }
            val start = state.progress
            val durationMs = drawerCloseDurationMs(start)
            state.motionJob = scope.launch {
                animate(
                    initialValue = start,
                    targetValue = 0f,
                    animationSpec = tween(
                        durationMillis = durationMs,
                        easing = FloraEasing.Close,
                    ),
                ) { value, _ -> state.progress = value }
                state.progress = 0f
                if (!state.isOpen) state.presented = false
            }
        }
    }
    DisposableEffect(state.dragOwner) {
        onDispose {
            state.cancelMotion()
            FloraActivity.clearOwner(state.dragOwner)
        }
    }
    if (!state.presented) return
    BackHandler { state.close() }

    val windowWidthDp = LocalConfiguration.current.screenWidthDp
    val panelWidth = drawerPanelWidthDp(windowWidthDp, sPx(300)).dp
    val density = LocalDensity.current
    val panelWidthPx = with(density) { panelWidth.toPx() }
    val panelWidthDp = panelWidth.value
    val axisPx = with(density) { FloraDrawerGestureSpec.SWIPE_AXIS_DP.dp.toPx() }
    val failYPx = with(density) { FloraDrawerGestureSpec.SWIPE_FAIL_Y_DP.dp.toPx() }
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
                // graphicsLayer must wrap the background: alpha on an outer
                // layer lets the page stay visible under the translucent scrim.
                .graphicsLayer { alpha = SCRIM_ALPHA * state.progress }
                .background(ScrimColor)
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
                .graphicsLayer { translationX = -panelWidthPx * (1f - state.progress) }
                .background(palette.bg)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .pointerInput(panelWidthPx, axisPx, failYPx) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val tracker = VelocityTracker()
                        tracker.addPosition(down.uptimeMillis, down.position)
                        var draggingNow = false
                        var dragStart = state.progress
                        var finishedWithUp = false
                        try {
                            while (true) {
                                val event = awaitPointerEvent()
                                val change = event.changes.firstOrNull { it.id == down.id }
                                if (change == null) break
                                if (!change.pressed) {
                                    finishedWithUp = true
                                    tracker.addPosition(change.uptimeMillis, change.position)
                                    break
                                }
                                val totalX = change.position.x - down.position.x
                                val totalY = change.position.y - down.position.y
                                if (!draggingNow) {
                                    if (abs(totalY) > failYPx) break
                                    if (totalX <= -axisPx) {
                                        draggingNow = true
                                        state.cancelMotion()
                                        dragStart = state.progress
                                        FloraActivity.set(
                                            state.dragOwner,
                                            FloraActivityReason.TOUCH,
                                            true,
                                        )
                                    } else {
                                        continue
                                    }
                                }
                                tracker.addPosition(change.uptimeMillis, change.position)
                                if (panelWidthPx > 0f) {
                                    state.progress = (dragStart + totalX / panelWidthPx)
                                        .coerceIn(0f, 1f)
                                }
                                change.consume()
                            }
                            if (!draggingNow) return@awaitEachGesture
                            val velocityDpPerSec = if (density.density > 0f) {
                                tracker.calculateVelocity().x / density.density
                            } else {
                                0f
                            }
                            val endVelocity = if (finishedWithUp) velocityDpPerSec else 0f
                            val shouldClose = finishedWithUp &&
                                drawerSwipeShouldClose(state.progress, endVelocity)
                            if (finishedWithUp) {
                                if (shouldClose) {
                                    if (state.isOpen) {
                                        state.gestureTarget = false
                                        state.close()
                                    }
                                } else if (!state.isOpen) {
                                    state.gestureTarget = true
                                    state.open()
                                }
                            }
                            val targetOpen = if (finishedWithUp) !shouldClose else state.isOpen
                            launchDrawerDragSettle(
                                state = state,
                                scope = scope,
                                targetOpen = targetOpen,
                                panelWidthDp = panelWidthDp,
                                velocityDpPerSec = endVelocity,
                            )
                        } finally {
                            if (draggingNow) {
                                FloraActivity.set(
                                    state.dragOwner,
                                    FloraActivityReason.TOUCH,
                                    false,
                                )
                            }
                        }
                    }
                },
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

/**
 * Edge-open gesture of the drawer, ported from RN `feed_hamburger_menu.tsx`
 * (`edgeGesture`) and `lib/drawer_edge_gesture.ts`. Attached to the content
 * host (ancestor of the active screen) at `PointerEventPass.Initial`: touches
 * are observed without being consumed until a horizontal rightward intent is
 * detected, so lists keep vertical scrolling and taps, and the overlay opens
 * following the finger 1:1 with the RN thresholds and settle policy.
 */
@Composable
internal fun rememberFloraDrawerEdgeGesture(
    state: FloraShellMenuState,
    panelWidthPx: Float,
    panelWidthDp: Float,
    edgeWidthPx: Float,
    chromeBottomPx: Float,
    densityScale: Float,
    enabled: Boolean,
    scope: CoroutineScope,
): Modifier {
    val axisPx = FloraDrawerEdgeSpec.AXIS_DP * densityScale
    return Modifier.pointerInput(
        state,
        panelWidthPx,
        panelWidthDp,
        edgeWidthPx,
        chromeBottomPx,
        densityScale,
        enabled,
        scope,
    ) {
        if (!enabled) return@pointerInput
        awaitEachGesture {
            val down = awaitFirstDown(
                requireUnconsumed = false,
                pass = PointerEventPass.Initial,
            )
            if (state.isOpen || state.presented || state.progress > 0f) {
                return@awaitEachGesture
            }
            if (
                !drawerShouldClaimEdgeTouch(
                    absoluteX = down.position.x,
                    absoluteY = down.position.y,
                    edgeMaxX = edgeWidthPx,
                    chromeBottomY = chromeBottomPx,
                )
            ) {
                return@awaitEachGesture
            }
            val tracker = VelocityTracker()
            tracker.addPosition(down.uptimeMillis, down.position)
            var dragging = false
            var dragStartProgress = 0f
            var finishedWithUp = false
            try {
                while (true) {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val change = event.changes.firstOrNull { it.id == down.id } ?: break
                    if (!change.pressed) {
                        finishedWithUp = true
                        tracker.addPosition(change.uptimeMillis, change.position)
                        break
                    }
                    val dx = change.position.x - down.position.x
                    val dy = change.position.y - down.position.y
                    if (!dragging) {
                        when (classifyDrawerEdgeIntent(dx, dy, axisPx)) {
                            DrawerEdgeIntent.FAIL -> return@awaitEachGesture
                            DrawerEdgeIntent.ACTIVATE -> {
                                dragging = true
                                state.cancelMotion()
                                dragStartProgress = state.progress
                                state.presented = true
                                FloraActivity.set(
                                    state.dragOwner,
                                    FloraActivityReason.TOUCH,
                                    true,
                                )
                            }

                            DrawerEdgeIntent.PENDING -> continue
                        }
                    }
                    tracker.addPosition(change.uptimeMillis, change.position)
                    state.progress = drawerEdgeDragProgress(
                        dragStartProgress = dragStartProgress,
                        translationX = dx,
                        panelWidthPx = panelWidthPx,
                    )
                    change.consume()
                }
                if (!dragging) return@awaitEachGesture
                val velocityDpPerSec = if (densityScale > 0f) {
                    tracker.calculateVelocity().x / densityScale
                } else {
                    0f
                }
                val endVelocity = if (finishedWithUp) velocityDpPerSec else 0f
                val shouldOpen = finishedWithUp && drawerSwipeShouldOpen(
                    progress = state.progress,
                    panelWidthDp = panelWidthDp,
                    velocityDpPerSec = endVelocity,
                    openMinDp = FloraDrawerEdgeSpec.OPEN_MIN_DP,
                )
                if (finishedWithUp) {
                    if (shouldOpen) {
                        if (!state.isOpen) {
                            state.gestureTarget = true
                            state.open()
                        }
                    } else if (state.isOpen) {
                        state.gestureTarget = false
                        state.close()
                    }
                }
                val targetOpen = if (finishedWithUp) shouldOpen else state.isOpen
                launchDrawerDragSettle(
                    state = state,
                    scope = scope,
                    targetOpen = targetOpen,
                    panelWidthDp = panelWidthDp,
                    velocityDpPerSec = endVelocity,
                )
            } finally {
                if (dragging) {
                    FloraActivity.set(
                        state.dragOwner,
                        FloraActivityReason.TOUCH,
                        false,
                    )
                }
            }
        }
    }
}

/** RN `lib/drawer_edge_gesture.ts` constants (dp). */
internal object FloraDrawerEdgeSpec {
    /** `DRAWER_EDGE_HIT_WIDTH` = 4 * grid. */
    const val HIT_WIDTH_DP: Float = 60f
    /** `DRAWER_EDGE_FAIL_OFFSET_Y` / `EDGE_AXIS_PX`. */
    const val AXIS_DP: Float = 8f
    /** `SWIPE_OPEN_MIN_PX` = 2 * grid. */
    const val OPEN_MIN_DP: Float = 30f
}

internal enum class DrawerEdgeIntent {
    PENDING,
    ACTIVATE,
    FAIL,
}

/** RN `shouldClaimDrawerEdgeTouch`: left strip only, below the top chrome row. */
internal fun drawerShouldClaimEdgeTouch(
    absoluteX: Float,
    absoluteY: Float,
    edgeMaxX: Float,
    chromeBottomY: Float,
): Boolean = absoluteX <= edgeMaxX && absoluteY > chromeBottomY

/** RN `classifyDrawerEdgeIntent`: horizontal rightward claim, vertical/left fail. */
internal fun classifyDrawerEdgeIntent(
    deltaX: Float,
    deltaY: Float,
    axisThreshold: Float,
): DrawerEdgeIntent = when {
    deltaX < -axisThreshold * 0.6f -> DrawerEdgeIntent.FAIL
    abs(deltaY) > axisThreshold && abs(deltaY) >= abs(deltaX) -> DrawerEdgeIntent.FAIL
    deltaX > axisThreshold * 0.6f -> DrawerEdgeIntent.ACTIVATE
    else -> DrawerEdgeIntent.PENDING
}

/** RN pan update: `progress = clamp(dragStart + translationX / panelWidth)` in px. */
internal fun drawerEdgeDragProgress(
    dragStartProgress: Float,
    translationX: Float,
    panelWidthPx: Float,
): Float = if (panelWidthPx <= 0f) {
    dragStartProgress.coerceIn(0f, 1f)
} else {
    (dragStartProgress + translationX / panelWidthPx).coerceIn(0f, 1f)
}

/**
 * Settles [FloraShellMenuState.progress] after a drag release with the RN
 * `settleProgress` policy (`drawerDragSettleDurationMs` + open/close easing).
 * Cancels any in-flight open/close effect job first.
 */
internal fun launchDrawerDragSettle(
    state: FloraShellMenuState,
    scope: CoroutineScope,
    targetOpen: Boolean,
    panelWidthDp: Float,
    velocityDpPerSec: Float,
) {
    val target = if (targetOpen) 1f else 0f
    val durationMs = drawerDragSettleDurationMs(
        targetOpen = targetOpen,
        progress = state.progress,
        panelWidthDp = panelWidthDp,
        velocityDpPerSec = velocityDpPerSec,
    )
    state.cancelMotion()
    if (durationMs == null) {
        state.progress = target
        if (!targetOpen && !state.isOpen) state.presented = false
        return
    }
    val start = state.progress
    state.motionJob = scope.launch {
        animate(
            initialValue = start,
            targetValue = target,
            animationSpec = tween(
                durationMillis = durationMs,
                easing = if (targetOpen) FloraEasing.Open else FloraEasing.Close,
            ),
        ) { value, _ -> state.progress = value }
        state.progress = target
        if (!targetOpen && !state.isOpen) state.presented = false
    }
}

/** Pan thresholds of RN `components/feed_hamburger_menu.tsx` (points). */
internal object FloraDrawerGestureSpec {
    /** `SWIPE_AXIS_PX`: horizontal activation threshold. */
    const val SWIPE_AXIS_DP: Float = 10f
    /** `failOffsetY([-SWIPE_AXIS_PX * 2, SWIPE_AXIS_PX * 2])`. */
    const val SWIPE_FAIL_Y_DP: Float = 20f
    /** `SWIPE_CLOSE_RATIO`: close threshold from the fully open panel. */
    const val SWIPE_CLOSE_RATIO: Float = 0.28f
    /** `SWIPE_OPEN_RATIO`: soft open threshold for a slow drag. */
    const val SWIPE_OPEN_RATIO: Float = 0.12f
    /** `SWIPE_CLOSE_VX`: fast close flick (points/sec). */
    const val SWIPE_CLOSE_VX: Float = -650f
    /** `SWIPE_OPEN_VX`: fast open flick (points/sec). */
    const val SWIPE_OPEN_VX: Float = 220f
}

/** RN close-gesture decision: progress under `1 - SWIPE_CLOSE_RATIO` or a fast left flick. */
internal fun drawerSwipeShouldClose(
    progress: Float,
    velocityDpPerSec: Float,
    closeVelocityDpPerSec: Float = FloraDrawerGestureSpec.SWIPE_CLOSE_VX,
): Boolean = progress < 1f - FloraDrawerGestureSpec.SWIPE_CLOSE_RATIO ||
    velocityDpPerSec < closeVelocityDpPerSec

/** RN `shouldOpenDrawer` (`lib/drawer_edge_gesture.ts`). */
internal fun drawerSwipeShouldOpen(
    progress: Float,
    panelWidthDp: Float,
    velocityDpPerSec: Float,
    openMinDp: Float,
): Boolean = progress > FloraDrawerGestureSpec.SWIPE_OPEN_RATIO ||
    progress * panelWidthDp >= openMinDp ||
    velocityDpPerSec > FloraDrawerGestureSpec.SWIPE_OPEN_VX

/** Open duration from the current panel progress (distance-scaled, min `BASE_MS`). */
internal fun drawerOpenDurationMs(progress: Float): Int =
    FloraDrawerTiming.openMs(abs(1f - progress))

/** Close duration from the current panel progress (distance-scaled, min `BASE_MS`). */
internal fun drawerCloseDurationMs(progress: Float): Int =
    FloraDrawerTiming.closeMs(abs(progress))

/** Drag settle duration: RN `settleEnergetic` policy with the drawer tokens. */
internal fun drawerDragSettleDurationMs(
    targetOpen: Boolean,
    progress: Float,
    panelWidthDp: Float,
    velocityDpPerSec: Float,
): Int? = FloraSettle.durationMs(
    distance = abs((if (targetOpen) 1f else 0f) - progress),
    fullSpan = 1f,
    pxPerUnit = panelWidthDp,
    velocityPxPerSec = velocityDpPerSec,
    fullSpanMs = if (targetOpen) FloraMotion.OPEN_MS else FloraMotion.CLOSE_MS,
    minMs = FloraMotion.SETTLE_MIN_MS,
    maxMs = FloraMotion.SETTLE_MAX_MS,
    minVelocity = FloraMotion.SETTLE_MIN_VELOCITY_PX_PER_SEC,
)

/** RN `floraTabBarContentHeight() + tabBarBottomInset`: cover bottom padding. */
@Composable
internal fun floraTabBarRouteOverlayBottomPadding(): Dp {
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val bottomInset = maxOf(navBottom, sPx(8).dp)
    return sPx(59).dp + bottomInset
}

private val ScrimColor = Color(0xFF060A0C)
private const val SCRIM_ALPHA: Float = 0.55f
private const val PANEL_WIDTH_RATIO: Float = 0.78f
