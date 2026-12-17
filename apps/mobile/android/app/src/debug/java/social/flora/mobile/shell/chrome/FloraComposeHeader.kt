package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R

/** Content description resource of the compose header back slot. */
internal val FLORA_COMPOSE_HEADER_BACK: Int = R.string.flora_shell_feed_compose_back

/** Content description resource of the compose header menu slot. */
internal val FLORA_COMPOSE_HEADER_MENU: Int = R.string.flora_shell_feed_compose_menu

/** Title resource of the compose header (`Новый пост` without a draft). */
internal val FLORA_COMPOSE_HEADER_TITLE: Int = R.string.flora_shell_feed_compose_bar_title

private val ComposeHeaderHorizontalPadding = 15.dp
private val ComposeHeaderTitleMargin = 15.dp
private val ComposeHeaderMenuIconSize = 22.dp

/**
 * Custom back header of the source `apps/mobile/app/(tabs)/feed/compose.tsx`
 * (`topBlock`/`chromeRow`): a 45 dp chrome row with 15 dp horizontal padding,
 * the 45 dp back slot, the 22 sp `Новый пост` title, a flexible spacer, the
 * 45 dp menu slot and a 1 dp `overlay(0.08)` bottom hairline.
 *
 * The status-bar inset and the 15 dp top offset are applied by the host
 * (`FloraShellApp.kt`) through [modifier]. Back and menu slots drop to the
 * 0.72 pressed alpha without a Material ripple; the header menu is residual,
 * so [onMenu] is wired by the host and stays inert in the debug shell.
 */
@Composable
internal fun FloraComposeHeader(
    onBack: () -> Unit,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(FloraChrome.Colors.Bg),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = ComposeHeaderHorizontalPadding)
                .height(FloraChrome.Metrics.TITLE_ROW_DP.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ComposeHeaderIconSlot(
                icon = FloraComposeIcons.Back,
                contentDescription = stringResource(FLORA_COMPOSE_HEADER_BACK),
                iconSize = FloraChrome.Metrics.ICON_DP.dp,
                onClick = onBack,
            )
            Text(
                text = stringResource(FLORA_COMPOSE_HEADER_TITLE),
                modifier = Modifier
                    .weight(1f)
                    .padding(start = ComposeHeaderTitleMargin),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = FloraChrome.Type.TITLE_SP.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = FloraChrome.Type.TITLE_TRACKING_SP.sp,
                lineHeight = FloraChrome.Type.TITLE_LINE_SP.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            ComposeHeaderIconSlot(
                icon = FloraComposeIcons.More,
                contentDescription = stringResource(FLORA_COMPOSE_HEADER_MENU),
                iconSize = ComposeHeaderMenuIconSize,
                onClick = onMenu,
            )
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.overlay(0.08f)),
        )
    }
}

@Composable
private fun ComposeHeaderIconSlot(
    icon: ImageVector,
    contentDescription: String,
    iconSize: Dp,
    onClick: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(FloraChrome.Metrics.ICON_SLOT_DP.dp)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            modifier = Modifier.size(iconSize),
            tint = FloraChrome.Colors.Gray,
        )
    }
}
