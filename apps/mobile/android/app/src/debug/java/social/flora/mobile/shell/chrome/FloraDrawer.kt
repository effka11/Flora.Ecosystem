package social.flora.mobile.shell.chrome

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellScreen

/**
 * Source hamburger drawer (`components/feed_hamburger_menu.tsx`): a 288 dp
 * panel that slides in from the left over `TAB_REVEAL_MS` with the energetic
 * open easing (the same easing closes it), a full-screen scrim
 * `rgba(6,10,12,0.55)`, the `FLORA` logo row, four destinations and the account
 * card targeting Settings.
 *
 * Geometry follows the source drawer: edge padding 20 dp, logo mark 30 dp with
 * an `accentGreenOverlay20` fill, 45 dp rows, 30 dp gaps between destinations,
 * system-bar inset plus 15 dp vertical panel padding. The avatar of the account
 * card carries the initials of its label because the shell has no session.
 */
@Composable
internal fun FloraDrawer(
    open: Boolean,
    onDismiss: () -> Unit,
    onNavigate: (FloraShellScreen) -> Unit,
    modifier: Modifier = Modifier,
) {
    val progress = remember { Animatable(if (open) 1f else 0f) }
    var composed by remember { mutableStateOf(open) }

    LaunchedEffect(open) {
        if (open) {
            composed = true
            progress.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraChrome.Motion.TAB_REVEAL_MS,
                    easing = FloraChrome.EnergeticOpenEasing,
                ),
            )
        } else {
            progress.animateTo(
                targetValue = 0f,
                animationSpec = tween(
                    durationMillis = FloraChrome.Motion.TAB_REVEAL_MS,
                    easing = FloraChrome.EnergeticOpenEasing,
                ),
            )
            composed = false
        }
    }

    if (!composed) return

    BackHandler(enabled = open) { onDismiss() }

    val density = LocalDensity.current
    val panelWidthPx = with(density) { FloraChrome.Metrics.DRAWER_DP.dp.toPx() }
    val statusBarTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navigationBarBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val closeLabel = stringResource(R.string.flora_shell_drawer_close)
    val accountLabel = stringResource(R.string.flora_shell_drawer_account)

    Box(modifier = modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .testTag("flora_drawer_scrim")
                .graphicsLayer { alpha = progress.value }
                .background(DRAWER_SCRIM)
                .semantics { contentDescription = closeLabel }
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onDismiss,
                ),
        )

        Box(
            modifier = Modifier
                .width(FloraChrome.Metrics.DRAWER_DP.dp)
                .fillMaxHeight()
                .testTag("flora_drawer")
                .graphicsLayer { translationX = -panelWidthPx * (1f - progress.value) }
                .background(FloraChrome.Colors.Bg),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(
                        start = 20.dp,
                        end = 20.dp,
                        top = statusBarTop + 15.dp,
                        bottom = navigationBarBottom + 15.dp,
                    ),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = FloraChrome.Metrics.TITLE_ROW_DP.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Box(
                        modifier = Modifier
                            .size(30.dp)
                            .clip(RoundedCornerShape(10.dp))
                            .background(FloraChrome.Colors.overlay(0.2f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = FloraChromeIcons.Communities,
                            contentDescription = null,
                            modifier = Modifier.size(24.dp),
                            tint = FloraChrome.Colors.WhiteTemplate,
                        )
                    }
                    Spacer(modifier = Modifier.width(15.dp))
                    Text(
                        text = "FLORA",
                        color = FloraChrome.Colors.WhiteTemplate,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = 4.sp,
                    )
                }

                Spacer(modifier = Modifier.height(45.dp))

                Column(
                    modifier = Modifier
                        .weight(1f)
                        .padding(top = 15.dp),
                    verticalArrangement = Arrangement.spacedBy(30.dp),
                ) {
                    FloraDrawerRoute.entries.forEach { route ->
                        DrawerRouteRow(
                            route = route,
                            onNavigate = onNavigate,
                            onDismiss = onDismiss,
                        )
                    }
                }

                AccountCard(
                    label = accountLabel,
                    onNavigate = onNavigate,
                    onDismiss = onDismiss,
                )
            }
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .width(FloraChrome.Metrics.HAIRLINE_DP.dp)
                    .fillMaxHeight()
                    .background(FloraChrome.Colors.overlay(0.06f)),
            )
        }
    }
}

@Composable
private fun DrawerRouteRow(
    route: FloraDrawerRoute,
    onNavigate: (FloraShellScreen) -> Unit,
    onDismiss: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = FloraChrome.Metrics.TITLE_ROW_DP.dp)
            .testTag("flora_drawer_${route.name.lowercase()}")
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = {
                    onNavigate(route.screen)
                    onDismiss()
                },
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            modifier = Modifier.size(30.dp),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                imageVector = route.icon(),
                contentDescription = null,
                modifier = Modifier.size(route.iconSize()),
                tint = FloraChrome.Colors.WhiteTemplate,
            )
        }
        Text(
            text = stringResource(route.labelRes),
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = 15.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 0.45.sp,
        )
    }
}

@Composable
private fun AccountCard(
    label: String,
    onNavigate: (FloraShellScreen) -> Unit,
    onDismiss: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = FloraChrome.Metrics.TITLE_ROW_DP.dp)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = {
                    onNavigate(FLORA_DRAWER_ACCOUNT_SCREEN)
                    onDismiss()
                },
            ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FloraAvatar(initials = floraAvatarInitials(label))
        Spacer(modifier = Modifier.width(15.dp))
        Text(
            text = label,
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = 15.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 0.45.sp,
        )
    }
}

private fun FloraDrawerRoute.icon(): ImageVector = when (this) {
    FloraDrawerRoute.People -> FloraChromeIcons.People
    FloraDrawerRoute.Communities -> FloraChromeIcons.Communities
    FloraDrawerRoute.Settings -> FloraChromeIcons.Settings
    FloraDrawerRoute.Contribute -> FloraChromeIcons.Heart
}

private fun FloraDrawerRoute.iconSize() = when (this) {
    // Source `MenuItemIcon`: people 24, communities 22 x 0.92, others 22.
    FloraDrawerRoute.People -> 24.dp
    FloraDrawerRoute.Communities -> (22 * 0.92f).dp
    FloraDrawerRoute.Settings, FloraDrawerRoute.Contribute -> 22.dp
}

private val DRAWER_SCRIM = Color(0x8C060A0C)
