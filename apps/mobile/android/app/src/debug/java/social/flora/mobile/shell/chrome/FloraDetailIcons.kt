package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Local detail-header glyphs on a 24 viewport: the Ionicons `chevron-back`
 * polyline of `components/music/music_detail_layout.tsx` and a stroke
 * approximation of `trash-outline` for the playlist delete action.
 */
internal object FloraDetailIcons {

    val Back: ImageVector = ImageVector.Builder(
        "FloraDetailBack",
        24.dp,
        24.dp,
        24f,
        24f,
    ).apply {
        addPath(
            pathData = addPathNodes("M15 5l-7 7 7 7"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
    }.build()

    val Trash: ImageVector = ImageVector.Builder(
        "FloraDetailTrash",
        24.dp,
        24.dp,
        24f,
        24f,
    ).apply {
        addPath(
            pathData = addPathNodes("M4 7h16"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
        addPath(
            pathData = addPathNodes("M10 7V4h4v3"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
        addPath(
            pathData = addPathNodes("M6 7l1 13h10l1-13"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
        addPath(
            pathData = addPathNodes("M10 11v5M14 11v5"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 2f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
    }.build()
}
