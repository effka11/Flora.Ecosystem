package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Community membership glyphs of the `communities` rows: outline strokes on a
 * 24 viewport that approximate the Ionicons `person-add-outline` and
 * `person-remove-outline` glyphs of `app/(tabs)/communities/index.tsx`
 * (`18 dp`).
 */
internal object FloraCommunitiesIcons {

    val PersonAdd: ImageVector = outlined(
        "FloraCommunitiesPersonAdd",
        "M16 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2",
        "M8.5 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
        "M20 8v6",
        "M23 11h-6",
    )

    val PersonRemove: ImageVector = outlined(
        "FloraCommunitiesPersonRemove",
        "M16 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2",
        "M8.5 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
        "M23 11h-6",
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
