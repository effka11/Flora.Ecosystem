package social.flora.mobile.feature.feed

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/**
 * RN `PostMoreMenuTrigger` modal (`components/feed/post_more_menu.tsx`): a
 * transparent full-screen backdrop closing on tap plus the panel anchored
 * below the ⋮ trigger by [feedPostMenuAnchor].
 */
@Composable
internal fun FeedPostMenuOverlay(
    actions: List<FeedPostMenuAction>,
    anchor: Rect,
    strings: FloraStrings,
    onAction: (FeedPostMenuAction) -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = LocalFloraGrid.current
    val density = LocalDensity.current
    val closeLabel = strings.get("mobile.feed.post_more.menu_close")
    val gridPx = with(density) { grid.cells(3).toPx() }
    // RN `moreMenuGapBelow = 2 * grid + gridFine + sPx(3)` = 38 dp at s = 1.
    val gapPx = with(density) { (grid.cells(6) + grid.kDp + sPx(3).dp).toPx() }
    BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val placement = feedPostMenuAnchor(
            triggerLeftPx = anchor.left,
            triggerTopPx = anchor.top,
            triggerWidthPx = anchor.width,
            triggerHeightPx = anchor.height,
            windowWidthPx = constraints.maxWidth.toFloat(),
            gridPx = gridPx,
            gapPx = gapPx,
        )
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = closeLabel },
        )
        val shape = RoundedCornerShape(sPx(12).dp)
        Column(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset {
                    IntOffset(
                        x = -placement.rightPx.roundToInt(),
                        y = placement.topPx.roundToInt(),
                    )
                }
                .widthIn(min = grid.kDp * 40, max = grid.kDp * 56)
                .width(IntrinsicSize.Max)
                .shadow(
                    elevation = 12.dp,
                    shape = shape,
                    clip = false,
                    ambientColor = Color.Black,
                    spotColor = Color.Black,
                )
                .clip(shape)
                .background(palette.bg)
                .border(1.dp, palette.overlay(0.06f), shape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(grid.kDp * 1.5f),
        ) {
            actions.forEach { action ->
                FeedPostMenuRow(
                    action = action,
                    strings = strings,
                    onClick = { onAction(action) },
                )
            }
        }
    }
}

@Composable
private fun FeedPostMenuRow(
    action: FeedPostMenuAction,
    strings: FloraStrings,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = LocalFloraGrid.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val tint = if (action.danger) palette.signal else palette.gray
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(sPx(8).dp))
            .background(if (pressed) palette.overlay(0.06f) else Color.Transparent)
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(horizontal = grid.kDp * 2, vertical = grid.kDp * 1.5f),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(grid.cells(3)),
    ) {
        Box(
            modifier = Modifier.size(sPx(24).dp),
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = action.icon,
                size = sPx(18).sp,
                color = tint,
            )
        }
        Text(
            text = strings.get(action.labelKey),
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Normal,
                color = if (action.danger) palette.signal else palette.whiteTemplate,
                letterSpacing = 0.42,
            ),
            maxLines = 1,
        )
    }
}
