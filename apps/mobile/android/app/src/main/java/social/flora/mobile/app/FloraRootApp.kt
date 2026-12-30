package social.flora.mobile.app

import android.os.SystemClock
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.statusBars
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import social.flora.design.sPx
import social.flora.ffi.FloraSessionState
import social.flora.i18n.LocalFloraStrings
import social.flora.platform.system.connectivity.ConnectivityLogic
import social.flora.mobile.feature.feed.FeedFixture
import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.feature.profile.ProfileMe
import social.flora.mobile.feature.shell.FloraDrawerEdgeSpec
import social.flora.mobile.feature.shell.FloraShellMenuOverlay
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.feature.shell.drawerPanelWidthDp
import social.flora.mobile.feature.shell.floraTabBarRouteOverlayBottomPadding
import social.flora.mobile.feature.shell.rememberFloraDrawerEdgeGesture
import social.flora.mobile.feature.shell.rememberFloraShellMenuState
import social.flora.mobile.preload.FloraPreloadHost
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.preload.PreloadSettledSource
import social.flora.mobile.preload.toStoredIdentity
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraActivity
import social.flora.ui.FloraScreenRoot
import social.flora.ui.FloraSpinner
import social.flora.ui.FloraTheme
import social.flora.ui.LocalFloraReduceMotion
import social.flora.ui.rememberFloraReduceMotionState

/**
 * Compose root of the native shell.
 *
 * Order of precedence:
 * 1. `forcedRoute` (debug intent extra / fixed surface) bypasses the session gate;
 * 2. [FloraSessionState.Loading] renders a spinner inside `shell_root`;
 * 3. `SignedOut` / `TwoFactorPending` / `Blocked` land on the auth stack (`login`
 *    when the current route is not an auth surface);
 * 4. `Authenticated` renders the navigator route (or `complete_profile` while
 *    profile completion is still required) with the tab shell inside the
 *    surface layout;
 * 5. `UpgradeRequired` renders `upgrade_required`.
 */
@Composable
fun FloraRootApp(
    runtime: FloraRuntime,
    modifier: Modifier = Modifier,
    forcedRoute: FloraRoute? = null,
    fixture: FloraShellFixture = FloraShellFixture.None,
) {
    val themeId by runtime.theme.collectAsStateWithLifecycle()
    val strings by runtime.strings.collectAsStateWithLifecycle()
    val route by runtime.navigator.route.collectAsStateWithLifecycle()
    val sessionState by runtime.sessionStore.state.collectAsStateWithLifecycle()
    val network by runtime.network.collectAsStateWithLifecycle()
    val fixtureMode = fixture != FloraShellFixture.None
    val reduceMotion = rememberFloraReduceMotionState()
    val crossfade = rememberFloraThemeCrossfade(enabled = !fixtureMode)
    val offline = !fixtureMode && ConnectivityLogic.isOfflineBannerVisible(network)
    val menuState = rememberFloraShellMenuState()
    val tabRouteMotion = rememberFloraTabRouteMotion(enabled = !fixtureMode)
    val preloadSettledSource = remember { FloraActivityPreloadSettledSource() }
    LaunchedEffect(themeId) { crossfade.onThemeCommitted() }
    DisposableEffect(crossfade) {
        onDispose { crossfade.cancel() }
    }
    DisposableEffect(tabRouteMotion) {
        onDispose { tabRouteMotion.dispose() }
    }
    // A debug-forced surface is seeded into the navigator once, so in-app
    // navigation (feed -> compose -> back) works on fixtures and device smoke
    // runs while every forced capture still bypasses the session gate.
    var forcedSeeded by remember(forcedRoute) { mutableStateOf(forcedRoute == null) }
    LaunchedEffect(forcedRoute) {
        if (forcedRoute != null) {
            runtime.navigator.reset(forcedRoute)
            forcedSeeded = true
        }
    }
    var wasAuthenticated by remember { mutableStateOf(false) }
    LaunchedEffect(sessionState) {
        if (sessionState is FloraSessionState.Authenticated) {
            wasAuthenticated = true
        } else if (sessionEnded(wasAuthenticated, sessionState)) {
            wasAuthenticated = false
            if (forcedRoute == null) {
                // Authenticated tab/drawer stacks must not leak into the next account.
                runtime.navigator.reset(FloraRoute(FloraSurface.LOGIN))
            }
        }
    }

    FloraTheme(themeId = themeId, animatePalette = fixtureMode) {
        FloraPreloadHost(
            runtime = runtime,
            enabled = !fixtureMode,
            settledSource = preloadSettledSource,
        ) {
            CompositionLocalProvider(
                LocalFloraStrings provides strings,
                LocalFloraRuntime provides runtime,
                LocalFloraShellMenu provides menuState,
                LocalFloraShellFixture provides fixture,
                LocalFloraThemeCrossfade provides crossfade,
                LocalFloraReduceMotion provides reduceMotion,
            ) {
                val dataCache = LocalFloraDataCache.current
                val profileApi = remember(runtime) { ProfileApi(runtime.apiClient) }
                var accountMe by remember(runtime) { mutableStateOf<ProfileMe?>(null) }
                LaunchedEffect(dataCache, menuState.isOpen, sessionState, fixtureMode) {
                    if (sessionState !is FloraSessionState.Authenticated) {
                        accountMe = null
                        return@LaunchedEffect
                    }
                    if (fixtureMode || !menuState.isOpen) return@LaunchedEffect
                    accountMe = dataCache?.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME) ?: accountMe
                    val loaded = if (dataCache != null) {
                        dataCache.fetch(
                            key = FloraPreloadKeys.AUTH_ME,
                            ttlMs = FloraPreloadTtl.DEFAULT_MS,
                        ) { profileApi.getMe() } ?: dataCache.peek<ProfileMe>(FloraPreloadKeys.AUTH_ME)
                    } else {
                        profileApi.getMe()
                    }
                    if (loaded != null) {
                        accountMe = loaded
                        runtime.rememberSessionIdentity(loaded.toStoredIdentity(loaded.userUuid))
                    }
                }
                val effectiveRoute = when {
                    forcedRoute != null && !forcedSeeded -> forcedRoute
                    forcedRoute != null -> route
                    else -> sessionGateRoute(route, sessionState)
                }
                tabRouteMotion.reduceMotion = reduceMotion
                tabRouteMotion.observeRoute(effectiveRoute?.surface, SystemClock.uptimeMillis())
                val density = LocalDensity.current
                val configuration = LocalConfiguration.current
                val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
                val drawerScope = rememberCoroutineScope()
                val menuSurface = effectiveRoute?.surface
                val menuAvailable = menuSurface != null &&
                    !menuSurface.isAuthFlow &&
                    menuSurface != FloraSurface.UPGRADE_REQUIRED
                val maxPanelWidthDp = sPx(300)
                val edgeHitWidthDp = sPx(FloraDrawerEdgeSpec.HIT_WIDTH_DP.toInt())
                val chromeHeaderDp = if (menuSurface == FloraSurface.FEED) {
                    sPx(101)
                } else {
                    sPx(60)
                }
                val drawerPanelWidthDp = drawerPanelWidthDp(
                    configuration.screenWidthDp,
                    maxPanelWidthDp,
                ).toFloat()
                val drawerPanelWidthPx = with(density) { drawerPanelWidthDp.dp.toPx() }
                val drawerEdgeWidthPx = with(density) { edgeHitWidthDp.dp.toPx() }
                val drawerChromeBottomPx = with(density) {
                    (statusTop + chromeHeaderDp.dp).toPx()
                }
                val drawerEdgeGesture = Modifier.rememberFloraDrawerEdgeGesture(
                    state = menuState,
                    panelWidthPx = drawerPanelWidthPx,
                    panelWidthDp = drawerPanelWidthDp,
                    edgeWidthPx = drawerEdgeWidthPx,
                    chromeBottomPx = drawerChromeBottomPx,
                    densityScale = density.density,
                    enabled = menuAvailable,
                    scope = drawerScope,
                )
                LaunchedEffect(effectiveRoute) {
                    menuState.close()
                    tabRouteMotion.onRouteCommitted(SystemClock.uptimeMillis())
                }
                LaunchedEffect(fixture) {
                    if (fixture == FloraShellFixture.FeedMenuSheet) {
                        menuState.open()
                    } else {
                        menuState.close()
                    }
                }
                val menuSheetFixture = fixture == FloraShellFixture.FeedMenuSheet
                Box(modifier = modifier.fillMaxSize()) {
                    Column(modifier = Modifier.fillMaxSize()) {
                        if (offline) {
                            FloraOfflineBanner(text = strings.get("mobile.shell.offline"))
                        }
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .weight(1f)
                                .then(drawerEdgeGesture),
                        ) {
                            if (effectiveRoute == null) {
                                FloraScreenRoot(Modifier.fillMaxSize()) {
                                    Box(
                                        modifier = Modifier.fillMaxSize(),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        FloraSpinner(testTag = "session_loading")
                                    }
                                }
                            } else {
                                FloraRouteMotionHost(
                                    route = effectiveRoute,
                                    runtime = runtime,
                                    enabled = !fixtureMode,
                                    reduceMotion = reduceMotion,
                                    modifier = Modifier.fillMaxSize(),
                                )
                                FloraTabRouteRevealOverlay(
                                    controller = tabRouteMotion,
                                    modifier = Modifier.fillMaxSize(),
                                    bottomPadding = floraTabBarRouteOverlayBottomPadding(),
                                )
                                if (!effectiveRoute.surface.isAuthFlow &&
                                    effectiveRoute.surface != FloraSurface.UPGRADE_REQUIRED
                                ) {
                                    FloraShellMenuOverlay(
                                        runtime = runtime,
                                        state = menuState,
                                        modifier = Modifier.fillMaxSize(),
                                        accountName = if (menuSheetFixture) {
                                            FeedFixture.MenuSheetAccountName
                                        } else {
                                            accountMe?.displayName?.trim()?.takeIf { it.isNotEmpty() }
                                                ?: accountMe?.username?.trim()?.takeIf { it.isNotEmpty() }
                                        },
                                        accountHandle = if (menuSheetFixture) {
                                            FeedFixture.MenuSheetAccountHandle
                                        } else {
                                            accountMe?.username?.trim()?.takeIf { it.isNotEmpty() }
                                                ?.let { "@$it" }
                                        },
                                    )
                                }
                            }
                        }
                    }
                    FloraThemeCrossfadeOverlay(
                        controller = crossfade,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
    }
}

private class FloraActivityPreloadSettledSource : PreloadSettledSource {
    override fun isSettled(): Boolean = FloraActivity.isSettled()

    override fun subscribe(listener: (Boolean) -> Unit): () -> Unit =
        FloraActivity.subscribeSettled(listener)
}

/** True once an authenticated session ended, so stale navigation stacks are reset. */
internal fun sessionEnded(previousAuthenticated: Boolean, next: FloraSessionState): Boolean =
    previousAuthenticated &&
        next !is FloraSessionState.Authenticated &&
        next != FloraSessionState.Loading

/**
 * Session gate shared by the root composable and tests. Returns `null` while
 * the session is loading; otherwise the route the shell must show.
 */
internal fun sessionGateRoute(
    currentRoute: FloraRoute,
    state: FloraSessionState,
): FloraRoute? = when (state) {
    FloraSessionState.Loading -> null
    FloraSessionState.SignedOut,
    is FloraSessionState.TwoFactorPending,
    is FloraSessionState.Blocked,
    -> if (currentRoute.surface.isAuthFlow) {
        currentRoute
    } else {
        FloraRoute(FloraSurface.LOGIN)
    }

    is FloraSessionState.Authenticated -> if (state.requiresProfileCompletion) {
        FloraRoute(FloraSurface.COMPLETE_PROFILE)
    } else {
        currentRoute
    }

    FloraSessionState.UpgradeRequired -> FloraRoute(FloraSurface.UPGRADE_REQUIRED)
}
