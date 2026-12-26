package social.flora.design

import androidx.compose.ui.graphics.Color
import social.flora.tokens.FloraDesignTokens

/**
 * Color tokens of the design system, parsed from the generated
 * `FloraDesignTokens.COLOR_*` values. No palette literal lives in Kotlin.
 */
object FloraColors {
    val bg: Color = parseHex(FloraDesignTokens.COLOR_BG)
    val whiteTemplate: Color = parseHex(FloraDesignTokens.COLOR_WHITE_TEMPLATE)
    val textSecondary: Color = parseHex(FloraDesignTokens.COLOR_TEXT_SECONDARY)
    val accent: Color = parseHex(FloraDesignTokens.COLOR_ACCENT)
    val accentDark: Color = parseHex(FloraDesignTokens.COLOR_ACCENT_DARK)
    val onAccent: Color = parseHex(FloraDesignTokens.COLOR_ON_ACCENT)
    val textOnBubble: Color = parseHex(FloraDesignTokens.COLOR_TEXT_ON_BUBBLE)
    val signal: Color = parseHex(FloraDesignTokens.COLOR_SIGNAL)
    val signalSolid: Color = parseHex(FloraDesignTokens.COLOR_SIGNAL_SOLID)
    val gray: Color = parseHex(FloraDesignTokens.COLOR_GRAY)
    val grayHover: Color = parseHex(FloraDesignTokens.COLOR_GRAY_HOVER)

    /** White template at [alpha], used for hairlines and overlays. */
    fun overlay(alpha: Float): Color = whiteTemplate.copy(alpha = alpha)

    private fun parseHex(hex: String): Color {
        val rgb = hex.removePrefix("#")
        require(rgb.length == 6) { "Expected #RRGGBB design token, got \"$hex\"" }
        val value = rgb.toInt(16)
        return Color(
            red = ((value shr 16) and 0xFF) / 255f,
            green = ((value shr 8) and 0xFF) / 255f,
            blue = (value and 0xFF) / 255f,
        )
    }
}
