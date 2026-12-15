package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Profile-card glyphs drawn on the Compose classpath on a 24 viewport, as
 * Feather-style strokes approximating the Ionicons `chatbox-outline` details
 * glyph (`20 dp`) and the `person-add-outline` follow glyph (`18 dp`) of
 * `components/profile/profile_card_header.tsx` and `profile_card_actions.tsx`.
 */
internal object FloraProfileIcons {

    val Details: ImageVector = outlined(
        "FloraProfileDetails",
        "M6 4h12a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-5.5L8 20v-3H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z",
    )

    val PersonAdd: ImageVector = outlined(
        "FloraProfilePersonAdd",
        "M10 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
        "M3 20a7 7 0 0 1 14 0",
        "M19 8v6",
        "M16 11h6",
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
