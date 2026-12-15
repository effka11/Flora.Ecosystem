package social.flora.mobile.shell.chrome

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * 35 dp chip strip of the source `components/chrome/flora_tab_label.tsx`:
 * left-aligned labels, 24 dp horizontal padding per chip, active label in
 * `whiteTemplate`, inactive in `gray`, and a 2 dp accent underline that follows
 * the selected label bounds with a 200 ms energetic settle.
 *
 * The row scrolls horizontally when the chips exceed the viewport (the source
 * strip pans and follows the pager), while the underline stays anchored to the
 * selected label inside the scrolled content. Label bounds are measured with
 * `onGloballyPositioned`; no Material TabRow or pager is involved.
 */
@Composable
internal fun FloraChipStrip(
    chips: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scrollState = rememberScrollState()
    var contentRootX by remember { mutableFloatStateOf(0f) }
    val labelRootXs = remember { mutableStateMapOf<Int, Float>() }
    val labelWidths = remember { mutableStateMapOf<Int, Float>() }
    val underlineX = remember { Animatable(0f) }
    val underlineWidth = remember { Animatable(0f) }
    var measured by remember { mutableStateOf(false) }

    val targetX = (labelRootXs[selectedIndex] ?: contentRootX) - contentRootX
    val targetWidth = labelWidths[selectedIndex] ?: 0f

    LaunchedEffect(targetX, targetWidth) {
        if (!measured && targetWidth > 0f) {
            underlineX.snapTo(targetX)
            underlineWidth.snapTo(targetWidth)
            measured = true
        } else {
            launch {
                underlineX.animateTo(
                    targetValue = targetX,
                    animationSpec = tween(
                        durationMillis = FloraChrome.Motion.SEARCH_MS,
                        easing = FloraChrome.EnergeticOpenEasing,
                    ),
                )
            }
            launch {
                underlineWidth.animateTo(
                    targetValue = targetWidth,
                    animationSpec = tween(
                        durationMillis = FloraChrome.Motion.SEARCH_MS,
                        easing = FloraChrome.EnergeticOpenEasing,
                    ),
                )
            }
        }
    }

    val density = LocalDensity.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(FloraChrome.Metrics.CHIP_STRIP_DP.dp),
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraChrome.Metrics.CHIP_STRIP_DP.dp)
                .horizontalScroll(scrollState),
        ) {
            Box(
                modifier = Modifier
                    .height(FloraChrome.Metrics.CHIP_STRIP_DP.dp)
                    .onGloballyPositioned { coordinates ->
                        contentRootX = coordinates.positionInRoot().x
                    },
            ) {
                Row(
                    modifier = Modifier.height(FloraChrome.Metrics.CHIP_STRIP_DP.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    chips.forEachIndexed { index, label ->
                        val selected = index == selectedIndex
                        Box(
                            modifier = Modifier
                                .fillMaxHeight()
                                .clickable(
                                    interactionSource = null,
                                    indication = null,
                                    role = Role.Tab,
                                    onClick = { onSelect(index) },
                                )
                                .padding(horizontal = 24.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                text = label,
                                color = if (selected) {
                                    FloraChrome.Colors.WhiteTemplate
                                } else {
                                    FloraChrome.Colors.Gray
                                },
                                fontSize = FloraChrome.Type.CHIP_LABEL_SP.sp,
                                fontWeight = FontWeight.Light,
                                letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                                lineHeight = FloraChrome.Type.CHIP_LABEL_SP.sp,
                                maxLines = 1,
                                modifier = Modifier.onGloballyPositioned { coordinates ->
                                    labelRootXs[index] = coordinates.positionInRoot().x
                                    labelWidths[index] = coordinates.size.width.toFloat()
                                },
                            )
                        }
                    }
                }

                Box(
                    modifier = Modifier
                        .offset { IntOffset(underlineX.value.roundToInt(), 0) }
                        .align(Alignment.BottomStart)
                        .width(with(density) { underlineWidth.value.toDp() })
                        .height(2.dp)
                        .background(
                            color = FloraChrome.Colors.WhiteTemplate,
                            shape = RoundedCornerShape(1.dp),
                        ),
                )
            }
        }
    }
}
