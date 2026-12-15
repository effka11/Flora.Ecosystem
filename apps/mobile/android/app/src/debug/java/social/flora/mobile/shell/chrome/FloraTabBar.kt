package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp

/**
 * Source bottom tab bar (`components/tabbar/tab_bar_nav_icons.tsx` and
 * `components/flora_tab_bar_background.tsx`): an absolute overlay owned by the
 * caller, `bg` fill, 1 dp hairline on top, 10 dp top pad, a 49 dp icon row and
 * the bottom navigation-bar inset. The selected tab is `whiteTemplate`, the
 * rest are `gray`; pressed state is 0.72.
 *
 * The bar is composed only on the five tab surfaces; secondary screens and the
 * thread hide it by not composing it.
 */
@Composable
internal fun FloraTabBar(
    selected: FloraSurfaceTab,
    onSelect: (FloraSurfaceTab) -> Unit,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .testTag(TAB_BAR_TAG)
            .background(FloraChrome.Colors.Bg),
    ) {
        Column(modifier = Modifier.navigationBarsPadding()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP.dp)
                    .height(FloraChrome.Metrics.TAB_BAR_DP.dp),
            ) {
                FloraSurfaceTab.entries.forEach { tab ->
                    TabSlot(
                        tab = tab,
                        selected = tab == selected,
                        onSelect = onSelect,
                    )
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.HAIRLINE_DP.dp)
                .background(FloraChrome.Colors.Hairline),
        )
    }
}

@Composable
private fun RowScope.TabSlot(
    tab: FloraSurfaceTab,
    selected: Boolean,
    onSelect: (FloraSurfaceTab) -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .weight(1f)
            .height(FloraChrome.Metrics.TAB_BAR_DP.dp)
            .testTag(tab.testTag())
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = { onSelect(tab) },
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = tab.icon(),
            contentDescription = stringResource(tab.labelRes),
            modifier = Modifier.size(tab.iconSize()),
            tint = if (selected) FloraChrome.Colors.WhiteTemplate else FloraChrome.Colors.Gray,
        )
    }
}

private fun FloraSurfaceTab.testTag(): String = "flora_tab_${name.lowercase()}"

private fun FloraSurfaceTab.icon(): ImageVector = when (this) {
    FloraSurfaceTab.Feed -> FloraChromeIcons.Feed
    FloraSurfaceTab.Music -> FloraChromeIcons.Music
    FloraSurfaceTab.Messages -> FloraChromeIcons.Messages
    FloraSurfaceTab.Notifications -> FloraChromeIcons.Notifications
    FloraSurfaceTab.Profile -> FloraChromeIcons.Profile
}

private fun FloraSurfaceTab.iconSize() = when (this) {
    // The source music glyph is drawn at 0.9 x 24 inside the same tab slot.
    FloraSurfaceTab.Music -> (FloraChrome.Metrics.ICON_DP * 0.9f).dp
    else -> FloraChrome.Metrics.ICON_DP.dp
}

private const val TAB_BAR_TAG = "flora_tab_bar"
