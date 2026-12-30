package social.flora.mobile.feature.feed

import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout

/** RN author line box: vertical text shift plus a fixed line-box height. */
internal fun Modifier.feedAuthorLineShift(authorShiftPx: Float, lineHeightPx: Float): Modifier =
    graphicsLayer { translationY = authorShiftPx }
        .layout { measurable, constraints ->
            val placeable = measurable.measure(constraints)
            layout(placeable.width, lineHeightPx.toInt()) { placeable.place(0, 0) }
        }
