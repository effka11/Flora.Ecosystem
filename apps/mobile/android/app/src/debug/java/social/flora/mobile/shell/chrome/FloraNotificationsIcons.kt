package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Notification-row glyphs of the `notifications` surface: a filled heart and
 * outline strokes on a 24 viewport approximating the Ionicons `heart`,
 * `arrow-undo`, `cloud-download-outline` and `globe-outline` glyphs of
 * `components/notifications/notification_row.tsx` (`20 dp`). The filter chevron
 * and the clear close glyph re-use [FloraChromeIcons].
 */
internal object FloraNotificationsIcons {

    val Heart: ImageVector = filled("FloraNotificationsHeart", HEART_FILLED)

    val Undo: ImageVector = outlined(
        "FloraNotificationsUndo",
        "M9 14L4 9l5-5",
        "M4 9h10a6 6 0 0 1 6 6v4",
    )

    val CloudDownload: ImageVector = outlined(
        "FloraNotificationsCloudDownload",
        "M18 10h-1.26A8 8 0 1 0 9 20h9a5 5 0 0 0 0-10z",
        "M12 12v6",
        "M9 15l3 3 3-3",
    )

    val Globe: ImageVector = outlined(
        "FloraNotificationsGlobe",
        "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20z",
        "M2 12h20",
        "M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z",
    )

    private fun filled(name: String, vararg pathData: String): ImageVector {
        val builder = ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f)
        pathData.forEach { data ->
            builder.addPath(
                pathData = addPathNodes(data),
                fill = SolidColor(Color.Black),
            )
        }
        return builder.build()
    }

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

private const val HEART_FILLED =
    "M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z"
