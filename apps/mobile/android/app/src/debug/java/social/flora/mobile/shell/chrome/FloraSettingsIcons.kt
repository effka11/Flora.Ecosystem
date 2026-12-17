package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Action glyphs of the settings header on a 24 viewport: the Ionicons
 * `close-outline` discard glyph and `checkmark` save glyph of
 * `components/tab_screen_search_header.tsx`.
 */
internal object FloraSettingsIcons {

    val CloseOutline: ImageVector = outlined(
        "FloraSettingsCloseOutline",
        "M5.5 5.5l13 13",
        "M18.5 5.5l-13 13",
    )

    val Checkmark: ImageVector = outlined(
        "FloraSettingsCheckmark",
        "M5 12.5l4.5 4.5L19 7",
    )

    private fun outlined(name: String, vararg pathData: String): ImageVector {
        val builder = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        pathData.forEach { data ->
            builder.addPath(
                pathData = addPathNodes(data),
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 2f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
        return builder.build()
    }
}
