package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/**
 * RN `TabScreenHeader` replica: status inset + 15 dp, 45 dp chrome row with
 * the `menu-outline` button, 22/28 light title (tracking 0.88), trailing
 * actions, optional 5 dp gapped chip tabs and a 1 dp hairline bottom border.
 */
@Composable
fun RnTabScreenHeader(
    title: String,
    onMenu: (() -> Unit)?,
    modifier: Modifier = Modifier,
    trailing: @Composable RowScope.() -> Unit = {},
    tabs: (@Composable () -> Unit)? = null,
    showHairline: Boolean = true,
    bottomPadding: Dp = 0.dp,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val titleShiftPx = with(LocalDensity.current) { (-1).dp.toPx() }
    val iconShiftPx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
    Column(modifier.fillMaxWidth().background(palette.bg)) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(45).dp)
                    .padding(horizontal = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (onMenu != null) {
                    Box(
                        modifier = Modifier
                            .size(sPx(45).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onMenu,
                            )
                            .semantics { contentDescription = strings.get("mobile.common.menu") },
                        contentAlignment = Alignment.Center,
                    ) {
                        Ionicon(
                            name = "menu-outline",
                            size = sPx(24).sp,
                            color = palette.gray,
                            modifier = Modifier.graphicsLayer {
                                translationX = iconShiftPx
                                translationY = iconShiftPx
                            },
                        )
                    }
                }
                Row(
                    modifier = Modifier
                        .padding(start = sPx(15).dp)
                        .weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title,
                        modifier = Modifier.graphicsLayer { translationY = titleShiftPx },
                        style = rnTextStyle(
                            fontSize = 22,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            letterSpacing = 0.88,
                            lineHeight = 28,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Row(
                    modifier = Modifier.padding(start = sPx(5).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    content = trailing,
                )
            }
            if (tabs != null) {
                Spacer(Modifier.height(sPx(5).dp))
                tabs()
            }
            if (bottomPadding > 0.dp) {
                Spacer(Modifier.height(bottomPadding))
            }
        }
        if (showHairline) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.hairline),
            )
        }
    }
}

/**
 * RN `FloraTabChipStrip` tabs: 35 dp pills (24 dp horizontal padding),
 * 15/15 light labels (tracking 0.45, no font padding) with gray/greenLight
 * cross state and a 2 dp active capsule at the bottom of the tab. The track
 * scrolls horizontally (15 dp side padding) and shows 15 dp edge fades while
 * content overflows, matching the RN chip strip.
 */
@Composable
fun RnChipTabs(
    labels: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val scroll = rememberScrollState()
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(35).dp)
            .clipToBounds(),
    ) {
        Row(
            modifier = Modifier
                .horizontalScroll(scroll)
                .height(sPx(35).dp)
                .selectableGroup(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Spacer(Modifier.width(sPx(15).dp))
            labels.forEachIndexed { index, label ->
                val selected = index == selectedIndex
                Box(
                    modifier = Modifier
                        .height(sPx(35).dp)
                        .selectable(
                            selected = selected,
                            onClick = { onSelect(index) },
                            role = Role.Tab,
                        )
                        .semantics { contentDescription = label },
                ) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.Center)
                            .padding(horizontal = sPx(24).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Box(
                            modifier = Modifier
                                .height(sPx(15).dp)
                                .clipToBounds(),
                            contentAlignment = Alignment.Center,
                        ) {
                            val labelModifier = Modifier
                                .wrapContentHeight(
                                    unbounded = true,
                                    align = Alignment.CenterVertically,
                                )
                                .rnTrimTrailingTrackingPx()
                            Text(
                                text = label,
                                modifier = labelModifier,
                                style = rnTextStyle(
                                    fontSize = 15,
                                    weight = FontWeight.Light,
                                    color = palette.gray,
                                    letterSpacing = 0.45,
                                    lineHeight = 15,
                                    includeFontPadding = false,
                                ),
                                maxLines = 1,
                            )
                            if (selected) {
                                Text(
                                    text = label,
                                    modifier = labelModifier,
                                    style = rnTextStyle(
                                        fontSize = 15,
                                        weight = FontWeight.Light,
                                        color = palette.greenLight,
                                        letterSpacing = 0.45,
                                        lineHeight = 15,
                                        includeFontPadding = false,
                                    ),
                                    maxLines = 1,
                                )
                            }
                        }
                    }
                    if (selected) {
                        Box(
                            modifier = Modifier.matchParentSize(),
                            contentAlignment = Alignment.BottomCenter,
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(sPx(2).dp)
                                    .clip(RoundedCornerShape(999.dp))
                                    .background(palette.greenLight),
                            )
                        }
                    }
                }
            }
            Spacer(Modifier.width(sPx(15).dp))
        }
        val contentOverflow = scroll.maxValue > 1
        if (contentOverflow && scroll.value > 1) {
            Box(
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .width(sPx(15).dp)
                    .fillMaxHeight()
                    .background(
                        Brush.horizontalGradient(
                            colors = listOf(palette.bg, palette.bg.copy(alpha = 0f)),
                        ),
                    ),
            )
        }
        if (contentOverflow && scroll.value < scroll.maxValue - 1) {
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .width(sPx(15).dp)
                    .fillMaxHeight()
                    .background(
                        Brush.horizontalGradient(
                            colors = listOf(palette.bg.copy(alpha = 0f), palette.bg),
                        ),
                    ),
            )
        }
    }
}
