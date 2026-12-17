package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Auth-field glyphs drawn on the Compose classpath on a 24 viewport, as
 * outline strokes approximating the Ionicons glyphs of
 * `components/auth/auth_field.tsx`: `mail-outline`, `lock-closed-outline`,
 * `person-outline`, `at`, `eye-outline` and `eye-off-outline`. Tint is applied
 * by `Icon`.
 */
internal object FloraAuthIcons {

    val Mail: ImageVector = outlined(
        "FloraAuthMail",
        "M4 5h16a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z",
        "M3 7l9 6 9-6",
    )

    val Lock: ImageVector = outlined(
        "FloraAuthLock",
        "M6 10h12a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2z",
        "M8 10V7a4 4 0 0 1 8 0v3",
    )

    val User: ImageVector = outlined(
        "FloraAuthUser",
        "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
        "M4 21a8 8 0 0 1 16 0",
    )

    val At: ImageVector = outlined(
        "FloraAuthAt",
        "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8z",
        "M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8",
    )

    val Eye: ImageVector = outlined(
        "FloraAuthEye",
        "M2 12C5 7 19 7 22 12C19 17 5 17 2 12Z",
        "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
    )

    val EyeOff: ImageVector = outlined(
        "FloraAuthEyeOff",
        "M2 12C5 7 19 7 22 12C19 17 5 17 2 12Z",
        "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
        "M3 3L21 21",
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
