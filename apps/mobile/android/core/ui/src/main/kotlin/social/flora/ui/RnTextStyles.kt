package social.flora.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import social.flora.design.FloraPalette

/** Shared RN-parity text roles for list rows, sheets and headers. */

@Composable
fun rnRowTitleStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.whiteTemplate,
    letterSpacing = 0.45,
)

@Composable
fun rnRowSubtitleStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.45,
)

@Composable
fun rnRowTitleLineStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.whiteTemplate,
    letterSpacing = 0.45,
    lineHeight = 20,
)

@Composable
fun rnRowSubtitleLineStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.45,
    lineHeight = 20,
)

@Composable
fun rnPrimaryBodyStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.whiteTemplate,
)

@Composable
fun rnActionTextStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.greenLight,
    letterSpacing = 0.45,
)

@Composable
fun rnNoteStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 13,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.39,
)

@Composable
fun rnCaptionStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 12,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.36,
)

@Composable
fun rnBodyGrayStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 14,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.42,
)

@Composable
fun rnSheetBodyStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 14,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.42,
    lineHeight = 20,
    textAlign = TextAlign.Center,
)

@Composable
fun rnSheetTitleStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 17,
    weight = FontWeight.Medium,
    color = palette.whiteTemplate,
    letterSpacing = 0.34,
    lineHeight = 22,
    textAlign = TextAlign.Center,
)

@Composable
fun rnEmptyStateStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 15,
    weight = FontWeight.Light,
    color = palette.gray,
    letterSpacing = 0.45,
    lineHeight = 22,
    textAlign = TextAlign.Center,
)

@Composable
fun rnHeaderTitleStyle(palette: FloraPalette): TextStyle = rnTextStyle(
    fontSize = 22,
    weight = FontWeight.Light,
    color = palette.whiteTemplate,
    letterSpacing = 0.88,
    lineHeight = 28,
)
