package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Folder glyphs of the `messages` swap row: outline strokes on a 24 viewport
 * that approximate the Ionicons `folder-outline` and `archive-outline` glyphs
 * of `components/messages/messages_chat_folders.tsx` (`18 dp`).
 */
internal object FloraMessagesIcons {

    val Folder: ImageVector = outlined(
        "FloraMessagesFolder",
        "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z",
    )

    val Archive: ImageVector = outlined(
        "FloraMessagesArchive",
        "M20 8v12H4V8",
        "M3 3h18v5H3z",
        "M10 12h4",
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
