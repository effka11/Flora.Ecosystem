package social.flora.mobile.shell.chrome

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.dp

/**
 * Local compose glyphs approximating the Ionicons outline icons of
 * `apps/mobile/app/(tabs)/feed/compose.tsx` and
 * `components/compose/compose_toolbar.tsx` on a 24 viewport: `chevron-back`,
 * `ellipsis-vertical`, `attach-outline`, `happy-outline`, `save-outline` and
 * `trash-outline`.
 */
internal object FloraComposeIcons {

    val Back: ImageVector = outlined("FloraComposeBack", "M15 18l-6-6 6-6")

    val More: ImageVector = filled(
        "FloraComposeMore",
        "M10.65 6.5a1.35 1.35 0 1 0 2.7 0a1.35 1.35 0 1 0 -2.7 0z",
        "M10.65 12a1.35 1.35 0 1 0 2.7 0a1.35 1.35 0 1 0 -2.7 0z",
        "M10.65 17.5a1.35 1.35 0 1 0 2.7 0a1.35 1.35 0 1 0 -2.7 0z",
    )

    val Attach: ImageVector = outlined(
        "FloraComposeAttach",
        "M16.5 6.5V18c0 2.49-2.01 4.5-4.5 4.5S7.5 20.49 7.5 18V5" +
            "c0-1.66 1.34-3 3-3s3 1.34 3 3v11c0 .83-.67 1.5-1.5 1.5" +
            "s-1.5-.67-1.5-1.5V6.5",
    )

    val Emoji: ImageVector = ImageVector.Builder(
        "FloraComposeEmoji",
        24.dp,
        24.dp,
        24f,
        24f,
    ).apply {
        addPath(
            pathData = addPathNodes("M12 3a9 9 0 1 0 0 18a9 9 0 1 0 0-18z"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 1.8f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
        addPath(
            pathData = addPathNodes("M8.5 10.25a1 1 0 1 0 2 0a1 1 0 1 0 -2 0z"),
            fill = SolidColor(Color.Black),
        )
        addPath(
            pathData = addPathNodes("M13.5 10.25a1 1 0 1 0 2 0a1 1 0 1 0 -2 0z"),
            fill = SolidColor(Color.Black),
        )
        addPath(
            pathData = addPathNodes("M8.2 14.2c.9 1.4 2.2 2.1 3.8 2.1s2.9-.7 3.8-2.1"),
            stroke = SolidColor(Color.Black),
            strokeLineWidth = 1.8f,
            strokeLineCap = StrokeCap.Round,
            strokeLineJoin = StrokeJoin.Round,
        )
    }.build()

    val Save: ImageVector = outlined(
        "FloraComposeSave",
        "M5 3.5h10l5.5 5.5v11.5h-17V3.5z",
        "M7.5 3.5v6h9v-6",
        "M8 20.5V14h8v6.5",
    )

    val Clear: ImageVector = outlined(
        "FloraComposeClear",
        "M4 7h16",
        "M10 7V4h4v3",
        "M6 7l1 13h10l1-13",
        "M10 11v5M14 11v5",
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
                strokeLineWidth = 1.8f,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
            )
        }
        return builder.build()
    }
}
