package social.flora.mobile.app

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import social.flora.ffi.FloraSessionState
import social.flora.i18n.LocalFloraStrings
import social.flora.platform.system.connectivity.ConnectivityLogic
import social.flora.mobile.feature.feed.FeedFixture
import social.flora.mobile.feature.shell.FloraShellMenuOverlay
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.feature.shell.rememberFloraShellMenuState
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraScreenRoot
import social.flora.ui.FloraSpinner
import social.flora.ui.FloraTheme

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
    forcedRoute: FloraRoute? = null,
    fixture: FloraShellFixture = FloraShellFixture.None,
    modifier: Modifier = Modifier,
) {
    val themeId by runtime.theme.collectAsState()
    val strings by runtime.strings.collectAsState()
    val route by runtime.navigator.route.collectAsState()
    val sessionState by runtime.sessionStore.state.collectAsState()
    val network by runtime.network.collectAsState()
    val fixtureMode = fixture != FloraShellFixture.None
    val crossfade = rememberFloraThemeCrossfade(enabled = !fixtureMode)
    val offline = !fixtureMode && ConnectivityLogic.isOfflineBannerVisible(network)
    val menuState = rememberFloraShellMenuState()
    LaunchedEffect(themeId) { crossfade.onThemeCommitted() }
    DisposableEffect(crossfade) {
        onDispose { crossfade.cancel() }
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
        CompositionLocalProvider(
            LocalFloraStrings provides strings,
            LocalFloraRuntime provides runtime,
            LocalFloraShellMenu provides menuState,
            LocalFloraShellFixture provides fixture,
            LocalFloraThemeCrossfade provides crossfade,
        ) {
            val effectiveRoute = when {
                forcedRoute != null && !forcedSeeded -> forcedRoute
                forcedRoute != null -> route
                else -> sessionGateRoute(route, sessionState)
            }
            LaunchedEffect(effectiveRoute) {
                menuState.close()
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
                            .weight(1f),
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
                            FloraSurfaceScreen(
                                route = effectiveRoute,
                                runtime = runtime,
                                modifier = Modifier.fillMaxSize(),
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
                                        null
                                    },
                                    accountHandle = if (menuSheetFixture) {
                                        FeedFixture.MenuSheetAccountHandle
                                    } else {
                                        null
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
