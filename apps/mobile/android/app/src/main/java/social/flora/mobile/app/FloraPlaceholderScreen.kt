package social.flora.mobile.app

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextAlign
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import social.flora.design.FLORA_MOBILE_PLATFORM
import social.flora.design.TrellisBox
import social.flora.design.TrellisFrame
import social.flora.ffi.FloraSessionState
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.tokens.FloraTrellis
import social.flora.ui.FloraScreenRoot
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraText
import social.flora.ui.FloraTextStyles
import social.flora.ui.FloraTopBar

/** Renders the registered screen for [route] or the measurable placeholder. */
@Composable
fun FloraSurfaceScreen(
    route: FloraRoute,
    runtime: FloraRuntime?,
    modifier: Modifier = Modifier,
) {
    val provider = runtime?.screens?.providerFor(route.surface)
    if (provider != null) {
        provider.Content(route, runtime)
    } else {
        FloraPlaceholderScreen(route = route, runtime = runtime, modifier = modifier)
    }
}

/**
 * Debug placeholder for a surface: a full [FloraScreenRoot] with a [TrellisFrame]
 * that renders every declared mobile box (`TrellisBox`, including repeat
 * containers and nested boxes) at its resolved rect. The surface id sits in
 * `top_bar`; the session status sits in `title` (or the first content box);
 * surfaces with a `tab_bar` box render [FloraTabBar] there.
 *
 * Real screens replace this per surface through [FloraScreenRegistry] in P2–P5.
 */
@Composable
fun FloraPlaceholderScreen(
    route: FloraRoute,
    runtime: FloraRuntime?,
    modifier: Modifier = Modifier,
) {
    val surface = route.surface
    val boxes = remember(surface.id) {
        FloraTrellis.boxes.filter {
            it.platform == FLORA_MOBILE_PLATFORM && it.surface == surface.id
        }
    }
    val sessionState: FloraSessionState = if (runtime != null) {
        runtime.sessionStore.state.collectAsStateWithLifecycle().value
    } else {
        FloraSessionState.SignedOut
    }
    val statusText = sessionState.statusLabel()
    val titleBoxId = if (boxes.any { it.id == "title" }) {
        "title"
    } else {
        boxes.firstOrNull {
            it.kind == "content" && it.parent == null && it.id != "top_bar"
        }?.id ?: boxes.firstOrNull { it.kind == "content" && it.id != "top_bar" }?.id
    }

    FloraScreenRoot(modifier) {
        TrellisFrame(surface = surface.id) {
            boxes.forEach { box ->
                TrellisBox(id = box.id) {
                    when {
                        box.id == "top_bar" -> {
                            val menuState = LocalFloraShellMenu.current
                            val onMenu: (() -> Unit)? = if (
                                menuState != null &&
                                !surface.isAuthFlow &&
                                surface != FloraSurface.UPGRADE_REQUIRED
                            ) {
                                { menuState.open() }
                            } else {
                                null
                            }
                            FloraTopBar(
                                title = surface.id,
                                modifier = Modifier.fillMaxSize(),
                                onMenuClick = onMenu,
                            )
                        }

                        box.id == titleBoxId -> Box(
                            modifier = Modifier.fillMaxSize(),
                            contentAlignment = Alignment.Center,
                        ) {
                            FloraText(
                                text = statusText,
                                style = FloraTextStyles.body(),
                                maxLines = 2,
                                textAlign = TextAlign.Center,
                            )
                        }

                        box.id == "tab_bar" && runtime != null -> {
                            FloraTabBar(
                                selected = surface.tab ?: runtime.navigator.selectedTab,
                                onSelect = { tab -> runtime.navigator.selectTab(tab) },
                                modifier = Modifier.align(Alignment.BottomCenter),
                            )
                        }
                    }
                }
            }
        }
    }
}

internal fun FloraSessionState.statusLabel(): String = when (this) {
    FloraSessionState.Loading -> "loading"
    FloraSessionState.SignedOut -> "signed_out"
    is FloraSessionState.TwoFactorPending -> "two_factor_pending"
    is FloraSessionState.Authenticated -> "authenticated"
    is FloraSessionState.Blocked -> "blocked"
    FloraSessionState.UpgradeRequired -> "upgrade_required"
}
