package social.flora.design

import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import kotlin.math.roundToInt
import social.flora.tokens.FloraDesignTokens
import social.flora.tokens.FloraThemePalette

/**
 * The three Flora color themes defined in `design/colors.json` (`themes`).
 *
 * [labelKey] and [descriptionKey] point into the mobile i18n catalog; [label]
 * and [description] are the English fallback metadata from the same catalog.
 */
enum class FloraThemeId(
    val id: String,
    val isDark: Boolean,
    val label: String,
    val description: String,
) {
    DARK(
        id = "dark",
        isDark = true,
        label = "Dark",
        description = "Neutral black and cool silver",
    ),
    LIGHT(
        id = "light",
        isDark = false,
        label = "Light",
        description = "Light canvas and ink",
    ),
    FLORA(
        id = "flora",
        isDark = true,
        label = "Flora (old)",
        description = "Green accent of the former Flora",
    );

    val labelKey: String get() = "mobile.settings_customization.theme_$id"
    val descriptionKey: String get() = "mobile.settings_customization.theme_${id}_description"

    companion object {
        val ALL: List<FloraThemeId> = entries
        val DEFAULT: FloraThemeId = DARK

        fun fromId(id: String): FloraThemeId? = entries.firstOrNull { it.id == id }
    }
}

/** Parses a `#RRGGBB` design token from the generated palette map. */
fun parseFloraColorHex(hex: String): Color {
    val rgb = hex.removePrefix("#")
    require(rgb.length == 6) { "Expected #RRGGBB design token, got \"$hex\"" }
    val value = rgb.toIntOrNull(16)
        ?: throw IllegalArgumentException("Invalid hex color token \"$hex\"")
    return Color(
        red = ((value shr 16) and 0xFF) / 255f,
        green = ((value shr 8) and 0xFF) / 255f,
        blue = (value and 0xFF) / 255f,
        alpha = 1f,
    )
}

/**
 * One resolved theme palette: all 32 generated tokens plus semantic aliases.
 *
 * Color values are parsed from `FloraDesignTokens.FLORA_THEME_PALETTES`; no
 * color literal lives in Kotlin. Every generated token name is available as a
 * property (`reserveHoverSurface`, `messagesBubbleThemBg`, ...) and through
 * [color]; screens should prefer the semantic aliases ([surface], [accent],
 * [textPrimary], [bubbleThemBg], ...).
 */
@Immutable
class FloraPalette internal constructor(
    val themeId: FloraThemeId,
    val tokenHex: Map<String, String>,
) {
    private val colors: Map<String, Color> = run {
        require(tokenHex.keys == TOKEN_SET) {
            "Theme \"${themeId.id}\" must declare exactly the generated tokens: " +
                "missing=${TOKEN_SET - tokenHex.keys}, extra=${tokenHex.keys - TOKEN_SET}"
        }
        tokenHex.mapValues { (_, hex) -> parseFloraColorHex(hex) }
    }

    val id: String get() = themeId.id
    val isDark: Boolean get() = themeId.isDark

    /** Every token as a parsed [Color], keyed by generated token name. */
    val tokenColors: Map<String, Color> get() = colors

    fun color(tokenName: String): Color =
        colors[tokenName] ?: error("Unknown flora color token \"$tokenName\" in theme \"$id\"")

    // Generated tokens (names mirror design/colors.json).
    val bg: Color get() = color("bg")
    val whiteTemplate: Color get() = color("whiteTemplate")
    val textSecondary: Color get() = color("textSecondary")
    val greenLight: Color get() = color("greenLight")
    val greenDark: Color get() = color("greenDark")
    val signalSolid: Color get() = color("signalSolid")
    val signal: Color get() = color("signal")
    val accentFillSubtle: Color get() = color("accentFillSubtle")
    val accentFillSubtleHover: Color get() = color("accentFillSubtleHover")
    val greenBubble: Color get() = color("greenBubble")
    val reserveSurfaceThem: Color get() = color("reserveSurfaceThem")
    val reserveSubstrateTemplate: Color get() = color("reserveSubstrateTemplate")
    val reserveSubstrateGrayMuted: Color get() = color("reserveSubstrateGrayMuted")
    val reservePopoverInset: Color get() = color("reservePopoverInset")
    val reservePopoverAccentSelected: Color get() = color("reservePopoverAccentSelected")
    val reservePopoverAccentChip: Color get() = color("reservePopoverAccentChip")
    val reservePopoverDivider: Color get() = color("reservePopoverDivider")
    val reserveSurfaceThemHover: Color get() = color("reserveSurfaceThemHover")
    val reserveHoverSurface: Color get() = color("reserveHoverSurface")
    val reserveHoverOnSurfaceThem: Color get() = color("reserveHoverOnSurfaceThem")
    val gray: Color get() = color("gray")
    val grayHover: Color get() = color("grayHover")
    val grayDivider: Color get() = color("grayDivider")
    val gridLine: Color get() = color("gridLine")
    val gridLineFine: Color get() = color("gridLineFine")
    val textOnBubble: Color get() = color("textOnBubble")
    val messagesBubbleThemBg: Color get() = color("messagesBubbleThemBg")
    val messagesBubbleThemText: Color get() = color("messagesBubbleThemText")
    val messagesBubbleThemTime: Color get() = color("messagesBubbleThemTime")
    val accentGreenOverlay20: Color get() = color("accentGreenOverlay20")
    val accentTint14OnSurfaceThem: Color get() = color("accentTint14OnSurfaceThem")
    val accentTint18OnSurfaceThem: Color get() = color("accentTint18OnSurfaceThem")

    // Semantic aliases (mirror apps/mobile/lib/flora_theme_runtime.ts).
    val textPrimary: Color get() = whiteTemplate
    val text: Color get() = whiteTemplate
    val textMuted: Color get() = gray
    val accent: Color get() = greenLight
    val accentDark: Color get() = greenDark
    val surface: Color get() = reserveHoverSurface
    val surfaceElevated: Color get() = reserveSurfaceThem
    val surfaceHover: Color get() = reserveHoverOnSurfaceThem
    val border: Color get() = grayDivider
    val error: Color get() = signal
    val grayLight: Color get() = whiteTemplate
    val popoverRail: Color get() = reserveSubstrateGrayMuted
    val popoverInset: Color get() = reservePopoverInset
    val popoverDivider: Color get() = reservePopoverDivider
    val bubbleThemBg: Color get() = messagesBubbleThemBg
    val bubbleThemText: Color get() = messagesBubbleThemText
    val bubbleThemTime: Color get() = messagesBubbleThemTime

    /** Chrome hairline: `whiteTemplate` at 8% alpha (RN `floraColors.hairline`). */
    val hairline: Color get() = whiteTemplate.copy(alpha = HAIRLINE_ALPHA)

    /** `whiteTemplate` at [alpha], used for hairlines and overlays. */
    fun overlay(alpha: Float): Color = whiteTemplate.copy(alpha = alpha.coerceIn(0f, 1f))

    override fun equals(other: Any?): Boolean =
        other is FloraPalette && other.themeId == themeId && other.tokenHex == tokenHex

    override fun hashCode(): Int = 31 * themeId.hashCode() + tokenHex.hashCode()

    companion object {
        const val HAIRLINE_ALPHA: Float = 0.08f

        /** All 32 generated theme token names. */
        val TOKEN_NAMES: List<String> = listOf(
            "bg",
            "whiteTemplate",
            "textSecondary",
            "greenLight",
            "greenDark",
            "signalSolid",
            "signal",
            "accentFillSubtle",
            "accentFillSubtleHover",
            "greenBubble",
            "reserveSurfaceThem",
            "reserveSubstrateTemplate",
            "reserveSubstrateGrayMuted",
            "reservePopoverInset",
            "reservePopoverAccentSelected",
            "reservePopoverAccentChip",
            "reservePopoverDivider",
            "reserveSurfaceThemHover",
            "reserveHoverSurface",
            "reserveHoverOnSurfaceThem",
            "gray",
            "grayHover",
            "grayDivider",
            "gridLine",
            "gridLineFine",
            "textOnBubble",
            "messagesBubbleThemBg",
            "messagesBubbleThemText",
            "messagesBubbleThemTime",
            "accentGreenOverlay20",
            "accentTint14OnSurfaceThem",
            "accentTint18OnSurfaceThem",
        )

        private val TOKEN_SET: Set<String> = TOKEN_NAMES.toSet()

        private val cache: Map<FloraThemeId, FloraPalette> by lazy {
            FloraThemeId.entries.associateWith { themeId ->
                val generated = FloraDesignTokens.FLORA_THEME_PALETTES[themeId.id]
                    ?: error("Missing generated theme palette \"${themeId.id}\"")
                fromGenerated(generated, themeId)
            }
        }

        val Dark: FloraPalette get() = forTheme(FloraThemeId.DARK)
        val Light: FloraPalette get() = forTheme(FloraThemeId.LIGHT)
        val Flora: FloraPalette get() = forTheme(FloraThemeId.FLORA)

        fun all(): List<FloraPalette> = FloraThemeId.entries.map { forTheme(it) }

        fun forTheme(themeId: FloraThemeId): FloraPalette = cache.getValue(themeId)

        private fun fromGenerated(
            generated: FloraThemePalette,
            expected: FloraThemeId? = null,
        ): FloraPalette {
            val themeId = FloraThemeId.fromId(generated.id)
                ?: throw IllegalArgumentException("Unknown generated theme palette \"${generated.id}\"")
            if (expected != null) {
                require(themeId == expected) {
                    "Generated palette \"${generated.id}\" does not match ${expected.id}"
                }
            }
            require(generated.isDark == themeId.isDark) {
                "Generated palette \"${generated.id}\" polarity disagrees with ${themeId.isDark}"
            }
            return FloraPalette(themeId, LinkedHashMap(generated.tokens))
        }

        /** Parses a generated palette directly; used by drift tests. */
        fun parse(generated: FloraThemePalette): FloraPalette = fromGenerated(generated)
    }
}

/** Active theme palette; defaults to the dark palette outside [social.flora.ui.FloraTheme]. */
val LocalFloraPalette = staticCompositionLocalOf { FloraPalette.forTheme(FloraThemeId.DEFAULT) }

/** Active theme id; defaults to [FloraThemeId.DARK]. */
val LocalFloraThemeId = staticCompositionLocalOf { FloraThemeId.DEFAULT }

/**
 * Interpolates every design token between two palettes. Used by the 240 ms
 * theme crossfade; returns one of the operands at the endpoints so the resting
 * palette is the exact generated one.
 */
fun blendFloraPalettes(
    from: FloraPalette,
    to: FloraPalette,
    fraction: Float,
): FloraPalette {
    val f = fraction.coerceIn(0f, 1f)
    if (f <= 0f) return from
    if (f >= 1f) return to
    val tokens = LinkedHashMap<String, String>(FloraPalette.TOKEN_NAMES.size)
    for (name in FloraPalette.TOKEN_NAMES) {
        val a = from.color(name)
        val b = to.color(name)
        tokens[name] = blendColor(a, b, f).toTokenHex()
    }
    return FloraPalette(to.themeId, tokens)
}

private fun blendColor(from: Color, to: Color, fraction: Float): Color = Color(
    red = from.red + (to.red - from.red) * fraction,
    green = from.green + (to.green - from.green) * fraction,
    blue = from.blue + (to.blue - from.blue) * fraction,
    alpha = 1f,
)

private fun Color.toTokenHex(): String =
    "#" + channelHex(red) + channelHex(green) + channelHex(blue)

private fun channelHex(value: Float): String =
    (value.coerceIn(0f, 1f) * 255f).roundToInt().coerceIn(0, 255).toString(16).padStart(2, '0')
