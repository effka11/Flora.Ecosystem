package social.flora.ui

import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight

/** Flora typography families: system Roboto (sans) and bundled Space Mono. */
object FloraFonts {
    val Sans: FontFamily = FontFamily.SansSerif

    val Mono: FontFamily = FontFamily(
        Font(
            resId = R.font.space_mono_regular,
            weight = FontWeight.Normal,
            style = FontStyle.Normal,
        ),
    )
}
