package social.flora.ui

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.layout
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextMotion
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.design.tracking

/**
 * RN `ReactTextView` enables `Paint.SUBPIXEL_TEXT_FLAG` with font-hinted
 * metrics for any explicit non-normal fontWeight; Compose's `TextMotion.Static`
 * has no subpixel positioning and `TextMotion.Animated` switches to linear
 * metrics. Build the hinted+subpixel motion once (Linearity.FontHinting = 2).
 */
val RnSubpixelHintedMotion: TextMotion = runCatching {
    val ctor = TextMotion::class.java.getDeclaredConstructor(
        Int::class.javaPrimitiveType,
        Boolean::class.javaPrimitiveType,
    )
    ctor.isAccessible = true
    ctor.newInstance(2, true)
}.getOrDefault(TextMotion.Static)

/**
 * RN React Native text metrics translated to Compose: kegl font size,
 * tracking letter spacing, dp line height and Android font padding. Normal
 * weight keeps Compose's hinted static motion (RN does not set the subpixel
 * flag for plain normal text).
 */
@Composable
fun rnTextStyle(
    fontSize: Int,
    weight: FontWeight,
    color: Color,
    letterSpacing: Double = 0.0,
    lineHeight: Int? = null,
    includeFontPadding: Boolean = true,
    textAlign: TextAlign = TextAlign.Start,
    lineHeightStyle: LineHeightStyle? = null,
        fontFamily: FontFamily = FontFamily.SansSerif,
        subpixel: Boolean = weight != FontWeight.Normal,
): TextStyle {
    val base = TextStyle(
        color = color,
        fontSize = kegl(fontSize).sp,
        fontWeight = weight,
        fontFamily = fontFamily,
        letterSpacing = tracking(letterSpacing).sp,
        lineHeight = if (lineHeight != null) sPx(lineHeight).sp else TextUnit.Unspecified,
        textAlign = textAlign,
        platformStyle = PlatformTextStyle(includeFontPadding = includeFontPadding),
        textMotion = if (subpixel) RnSubpixelHintedMotion else TextMotion.Static,
    )
    return if (lineHeightStyle != null) base.copy(lineHeightStyle = lineHeightStyle) else base
}

/** Compose includes the trailing letterSpacing advance; RN text width does not. */
fun Modifier.rnTrimTrailingTrackingPx(): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints)
    val trimmed = (placeable.width - 1).coerceAtLeast(0)
    layout(trimmed, placeable.height) { placeable.place(0, 0) }
}
