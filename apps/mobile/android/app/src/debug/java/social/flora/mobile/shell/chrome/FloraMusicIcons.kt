package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Music-hub glyphs on a 24 viewport: the filled play triangle, sparkles and
 * musical note that approximate the Ionicons `play`, `sparkles` and
 * `musical-note` glyphs of `components/music/music_sections.tsx` and
 * `music_track_row.tsx`, plus a stroke target for the genre `radio-outline`.
 * The create-playlist card reuses [FloraChromeIcons.Add].
 */
internal object FloraMusicIcons {

    val Play: ImageVector = filled("FloraMusicPlay", "M8 5v14l11-7z")

    val Sparkles: ImageVector = filled(
        "FloraMusicSparkles",
        "M12 2l2.2 6.8L21 11l-6.8 2.2L12 20l-2.2-6.8L3 11l6.8-2.2z",
        "M19 2.5l.8 1.9 1.9.8-1.9.8-.8 1.9-.8-1.9-1.9-.8 1.9-.8z",
        "M5 15l.7 1.6 1.6.7-1.6.7L5 19.6l-.7-1.6L2.7 17.3l1.6-.7z",
    )

    val Radio: ImageVector = outlined(
        "FloraMusicRadio",
        "M12 20a8 8 0 1 0 0-16 8 8 0 0 0 0 16z",
        "M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2z",
    )

    val MusicNote: ImageVector = outlined(
        "FloraMusicNote",
        "M9 18V5l12-2v13",
        "M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
        "M21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z",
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
