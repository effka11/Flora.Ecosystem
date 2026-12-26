package social.flora.ui

import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.tracking

/**
 * Builds a [TextStyle] from the live grid: kegel size, line-height ratio and
 * tracking. Sizes are content tokens; layout frames stay on the grid.
 */
@Composable
fun floraTextStyle(
    n: Int,
    lineHeightRatio: Float = 1.35f,
    letterSpacingN: Double = 0.0,
    weight: FontWeight = FontWeight.Normal,
    family: FontFamily = FloraFonts.Sans,
    color: Color = LocalFloraPalette.current.textPrimary,
    textAlign: TextAlign? = null,
): TextStyle {
    val sizePx = kegl(n)
    return TextStyle(
        color = color,
        fontSize = sizePx.sp,
        fontWeight = weight,
        fontFamily = family,
        letterSpacing = tracking(letterSpacingN).sp,
        lineHeight = (sizePx * lineHeightRatio).sp,
        textAlign = textAlign ?: TextAlign.Unspecified,
    )
}

/** Core text roles used by Flora screens and chrome. */
object FloraTextStyles {
    @Composable
    fun title(): TextStyle = floraTextStyle(
        n = 20,
        lineHeightRatio = 1.25f,
        weight = FontWeight.SemiBold,
    )

    @Composable
    fun sectionTitle(): TextStyle = floraTextStyle(
        n = 15,
        lineHeightRatio = 1.3f,
        weight = FontWeight.SemiBold,
    )

    @Composable
    fun body(): TextStyle = floraTextStyle(
        n = 15,
        lineHeightRatio = 1.45f,
    )

    @Composable
    fun bodyStrong(): TextStyle = floraTextStyle(
        n = 15,
        lineHeightRatio = 1.45f,
        weight = FontWeight.Medium,
    )

    @Composable
    fun secondary(): TextStyle = floraTextStyle(
        n = 15,
        lineHeightRatio = 1.45f,
        color = LocalFloraPalette.current.textSecondary,
    )

    @Composable
    fun caption(): TextStyle = floraTextStyle(
        n = 12,
        lineHeightRatio = 1.35f,
        color = LocalFloraPalette.current.textSecondary,
    )

    @Composable
    fun label(): TextStyle = floraTextStyle(
        n = 13,
        lineHeightRatio = 1.3f,
        weight = FontWeight.Medium,
    )

    @Composable
    fun button(): TextStyle = floraTextStyle(
        n = 15,
        lineHeightRatio = 1.2f,
        letterSpacingN = 0.2,
        weight = FontWeight.Medium,
    )

    @Composable
    fun overline(): TextStyle = floraTextStyle(
        n = 11,
        lineHeightRatio = 1.3f,
        letterSpacingN = 1.4,
        color = LocalFloraPalette.current.textSecondary,
    )

    @Composable
    fun tabLabel(): TextStyle = floraTextStyle(
        n = 11,
        lineHeightRatio = 1.2f,
        letterSpacingN = 0.3,
    )

    @Composable
    fun mono(n: Int = 13): TextStyle = floraTextStyle(
        n = n,
        lineHeightRatio = 1.4f,
        family = FloraFonts.Mono,
    )
}

/** Text wrapper with Flora styling defaults; colors default to the active palette. */
@Composable
fun FloraText(
    text: String,
    modifier: Modifier = Modifier,
    style: TextStyle = FloraTextStyles.body(),
    color: Color = Color.Unspecified,
    maxLines: Int = Int.MAX_VALUE,
    overflow: TextOverflow = TextOverflow.Clip,
    textAlign: TextAlign? = null,
) {
    Text(
        text = text,
        modifier = modifier,
        color = color,
        maxLines = maxLines,
        overflow = overflow,
        textAlign = textAlign,
        style = style,
    )
}
