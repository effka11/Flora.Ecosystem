package social.flora.mobile.shell

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Eye glyphs for the password visibility toggle. `material-icons-core` ships no
 * visibility icon and the M1 slice keeps the Compose dependency set unchanged,
 * so both icons are drawn here on a 24x24 viewport and tinted by `Icon`.
 */
internal object ShellIcons {

    val Visibility: ImageVector = eye(slashed = false)

    val VisibilityOff: ImageVector = eye(slashed = true)

    private fun eye(slashed: Boolean): ImageVector = ImageVector.Builder(
        name = if (slashed) "ShellVisibilityOff" else "ShellVisibility",
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    ).apply {
        path(stroke = SolidColor(Color.Black), strokeLineWidth = 1.6f) {
            moveTo(2f, 12f)
            curveTo(5f, 7f, 19f, 7f, 22f, 12f)
            curveTo(19f, 17f, 5f, 17f, 2f, 12f)
            close()
        }
        path(fill = SolidColor(Color.Black)) {
            moveTo(15f, 12f)
            curveTo(15f, 13.657f, 13.657f, 15f, 12f, 15f)
            curveTo(10.343f, 15f, 9f, 13.657f, 9f, 12f)
            curveTo(9f, 10.343f, 10.343f, 9f, 12f, 9f)
            curveTo(13.657f, 9f, 15f, 10.343f, 15f, 12f)
            close()
        }
        if (slashed) {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = 1.6f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            ) {
                moveTo(3f, 3f)
                lineTo(21f, 21f)
            }
        }
    }.build()
}
