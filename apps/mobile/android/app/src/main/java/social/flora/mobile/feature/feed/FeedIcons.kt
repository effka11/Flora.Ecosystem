package social.flora.mobile.feature.feed

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * RN feed post action glyphs from `components/feed/feed_post_icons.tsx`:
 * Feather paths on a 24x24 viewport with stroke 1.5. Built as black vectors
 * so `Icon(tint = color)` paints fill/stroke exactly like `react-native-svg`.
 */
internal object FeedIcons {
    private const val STROKE = 1.5f
    private val SVG_TOKEN_PATTERN =
        Regex("[MmLlHhVvAaZz]|[-+]?(?:\\d+\\.?\\d*|\\.\\d+)(?:[eE][-+]?\\d+)?")

    private const val HEART =
        "M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"

    private const val COMMENT = "M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"

    private val heartIcons: Map<Boolean, ImageVector> by lazy {
        mapOf(false to buildHeart(filled = false), true to buildHeart(filled = true))
    }

    fun heart(filled: Boolean): ImageVector = heartIcons.getValue(filled)

    val comment: ImageVector by lazy { buildComment() }

    val repost: ImageVector by lazy { buildRepost() }

    private fun buildHeart(filled: Boolean): ImageVector = base(
        if (filled) "FeedHeartFilled" else "FeedHeartOutline",
    ).apply {
        path(
            fill = if (filled) SolidColor(Color.Black) else null,
            stroke = SolidColor(Color.Black),
            strokeLineWidth = STROKE,
            strokeLineCap = StrokeCap.Butt,
            strokeLineJoin = StrokeJoin.Miter,
        ) {
            svgPath(HEART)
        }
    }.build()

    private fun buildComment(): ImageVector = base("FeedComment").apply {
        path(
            fill = null,
            stroke = SolidColor(Color.Black),
            strokeLineWidth = STROKE,
            strokeLineCap = StrokeCap.Butt,
            strokeLineJoin = StrokeJoin.Miter,
        ) {
            svgPath(COMMENT)
        }
    }.build()

    private fun buildRepost(): ImageVector = base("FeedRepost").apply {
        path(
            fill = null,
            stroke = SolidColor(Color.Black),
            strokeLineWidth = STROKE,
            strokeLineCap = StrokeCap.Butt,
            strokeLineJoin = StrokeJoin.Miter,
        ) {
            // M17 1l4 4-4 4
            moveTo(17f, 1f)
            lineTo(21f, 5f)
            lineTo(17f, 9f)
            // M3 11V9a4 4 0 0 1 4-4h14
            moveTo(3f, 11f)
            lineTo(3f, 9f)
            arcTo(4f, 4f, 0f, isMoreThanHalf = false, isPositiveArc = true, x1 = 7f, y1 = 5f)
            lineTo(21f, 5f)
            // M7 23l-4-4 4-4
            moveTo(7f, 23f)
            lineTo(3f, 19f)
            lineTo(7f, 15f)
            // M21 13v2a4 4 0 0 1-4 4H3
            moveTo(21f, 13f)
            lineTo(21f, 15f)
            arcTo(4f, 4f, 0f, isMoreThanHalf = false, isPositiveArc = true, x1 = 17f, y1 = 19f)
            lineTo(3f, 19f)
        }
    }.build()

    private fun base(name: String): ImageVector.Builder = ImageVector.Builder(
        name = name,
        defaultWidth = 24.dp,
        defaultHeight = 24.dp,
        viewportWidth = 24f,
        viewportHeight = 24f,
    )

    /**
     * Minimal SVG path parser for the subset used by the feed icons: M/m, L/l,
     * H/h, V/v, A/a and z (absolute/relative moves, lines and elliptical arcs).
     */
    private fun androidx.compose.ui.graphics.vector.PathBuilder.svgPath(data: String) {
        val tokens = SVG_TOKEN_PATTERN
            .findAll(data)
            .map { it.value }
            .toList()
        var index = 0
        var command = ' '
        var x = 0f
        var y = 0f
        var startX = 0f
        var startY = 0f

        fun nextNumber(): Float = tokens[index++].toFloat()
        fun nextFlag(): Boolean {
            val token = tokens[index++]
            return token == "1"
        }

        fun readCommand() {
            if (index < tokens.size && tokens[index].length == 1 && tokens[index].first().isLetter()) {
                command = tokens[index++].first()
            }
        }

        while (index < tokens.size) {
            readCommand()
            when (command) {
                'M' -> {
                    x = nextNumber(); y = nextNumber()
                    moveTo(x, y); startX = x; startY = y
                    command = 'L'
                }

                'm' -> {
                    x += nextNumber(); y += nextNumber()
                    moveTo(x, y); startX = x; startY = y
                    command = 'l'
                }

                'L' -> {
                    x = nextNumber(); y = nextNumber()
                    lineTo(x, y)
                }

                'l' -> {
                    x += nextNumber(); y += nextNumber()
                    lineTo(x, y)
                }

                'H' -> {
                    x = nextNumber()
                    lineTo(x, y)
                }

                'h' -> {
                    x += nextNumber()
                    lineTo(x, y)
                }

                'V' -> {
                    y = nextNumber()
                    lineTo(x, y)
                }

                'v' -> {
                    y += nextNumber()
                    lineTo(x, y)
                }

                'A', 'a' -> {
                    val rx = nextNumber()
                    val ry = nextNumber()
                    val theta = nextNumber()
                    val largeArc = nextFlag()
                    val sweep = nextFlag()
                    val ex = nextNumber()
                    val ey = nextNumber()
                    if (command == 'a') {
                        x += ex; y += ey
                    } else {
                        x = ex; y = ey
                    }
                    arcTo(rx, ry, theta, largeArc, sweep, x, y)
                }

                'Z', 'z' -> {
                    close()
                    x = startX; y = startY
                }

                else -> break
            }
        }
    }
}
