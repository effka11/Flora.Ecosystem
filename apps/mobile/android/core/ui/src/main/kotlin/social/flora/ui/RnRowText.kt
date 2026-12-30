package social.flora.ui

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.sPx

/**
 * RN `Text` line box for 15/20 rows: exactly `lineCount * 20 dp` tall and
 * glyphs 2 px above Compose's leading split (Roboto 15 parity). With
 * [trimTrailingTracking], a non-ellipsized line drops the last tracking pixel.
 */
@Composable
fun RnRowText(
    text: String,
    style: TextStyle,
    maxLines: Int,
    modifier: Modifier = Modifier,
    overflow: TextOverflow = TextOverflow.Clip,
    trimTrailingTracking: Boolean = false,
) {
    var lineCount by remember(text) { mutableIntStateOf(maxLines) }
    val ellipsizedState = if (trimTrailingTracking) {
        remember(text) { mutableStateOf(false) }
    } else {
        null
    }
    val density = LocalDensity.current
    val lineHeightPx = with(density) { sPx(20).sp.toPx() }
    val shiftPx = with(density) { (-2f / 3f).dp.toPx() }
    Text(
        text = text,
        modifier = modifier
            .graphicsLayer { translationY = shiftPx }
            .layout { measurable, constraints ->
                val placeable = measurable.measure(constraints)
                val exactHeight = (lineCount * lineHeightPx).toInt().coerceAtLeast(0)
                val width = if (trimTrailingTracking && ellipsizedState?.value != true) {
                    (placeable.width - 1).coerceAtLeast(0)
                } else {
                    placeable.width
                }
                layout(width, exactHeight) { placeable.place(0, 0) }
            },
        style = style,
        maxLines = maxLines,
        overflow = overflow,
        onTextLayout = { result ->
            lineCount = result.lineCount
            if (ellipsizedState != null) {
                val next = result.isLineEllipsized(0)
                if (next != ellipsizedState.value) ellipsizedState.value = next
            }
        },
    )
}
