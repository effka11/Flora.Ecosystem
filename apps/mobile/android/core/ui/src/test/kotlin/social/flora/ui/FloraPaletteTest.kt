package social.flora.ui

import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraPalette
import social.flora.design.FloraThemeId
import social.flora.design.parseFloraColorHex
import social.flora.tokens.FloraDesignTokens
import social.flora.tokens.FloraThemePalette

class FloraPaletteTest {

    private fun assertColorHex(hex: String, color: Color) {
        val rgb = hex.removePrefix("#")
        val expected = rgb.toInt(16)
        assertEquals("red $hex", ((expected shr 16) and 0xFF) / 255f, color.red, 1e-4f)
        assertEquals("green $hex", ((expected shr 8) and 0xFF) / 255f, color.green, 1e-4f)
        assertEquals("blue $hex", (expected and 0xFF) / 255f, color.blue, 1e-4f)
        assertEquals("alpha $hex", 1f, color.alpha, 1e-4f)
    }

    @Test
    fun `generated themes expose all 32 tokens for dark light and flora`() {
        val generated = FloraDesignTokens.FLORA_THEME_PALETTES
        assertEquals(setOf("dark", "light", "flora"), generated.keys)
        assertEquals(32, FloraPalette.TOKEN_NAMES.size)

        for ((id, generatedPalette) in generated) {
            assertEquals("$id token count", 32, generatedPalette.tokens.size)
            assertEquals(
                "$id key set matches generated tokens",
                FloraPalette.TOKEN_NAMES.toSet(),
                generatedPalette.tokens.keys,
            )
            val palette = FloraPalette.parse(generatedPalette)
            assertEquals(id, palette.id)
            assertEquals(generatedPalette.tokens, palette.tokenHex)
            assertEquals(32, palette.tokenColors.size)

            for ((token, hex) in generatedPalette.tokens) {
                assertColorHex(hex, palette.color(token))
            }
        }
    }

    @Test
    fun `three palettes parse to the generated token values and differ`() {
        val dark = FloraPalette.forTheme(FloraThemeId.DARK)
        val light = FloraPalette.forTheme(FloraThemeId.LIGHT)
        val flora = FloraPalette.forTheme(FloraThemeId.FLORA)

        assertColorHex("#0a0a0a", dark.bg)
        assertColorHex("#dde2e8", dark.whiteTemplate)
        assertColorHex("#f3f5f8", light.bg)
        assertColorHex("#0a0a0a", light.whiteTemplate)
        assertColorHex("#0c0c0c", flora.bg)
        assertColorHex("#fafafa", flora.whiteTemplate)

        assertEquals(FloraThemeId.DARK, dark.themeId)
        assertEquals(FloraThemeId.LIGHT, light.themeId)
        assertEquals(FloraThemeId.FLORA, flora.themeId)
        assertTrue(dark.isDark)
        assertTrue(!light.isDark)
        assertTrue(flora.isDark)

        assertNotEquals(dark, light)
        assertNotEquals(dark, flora)
        assertNotEquals(light, flora)
        assertNotEquals(dark.bg, light.bg)
        assertNotEquals(dark.bg, flora.bg)
        assertNotEquals(light.bg, flora.bg)

        assertEquals(FloraDesignTokens.FLORA_THEME_PALETTES.getValue("flora").tokens, flora.tokenHex)
        assertSame(FloraPalette.Dark, dark)
        assertEquals(3, FloraPalette.all().size)
    }

    @Test
    fun `semantic aliases mirror the RN runtime mapping`() {
        for (palette in FloraPalette.all()) {
            assertEquals(palette.whiteTemplate, palette.textPrimary)
            assertEquals(palette.whiteTemplate, palette.text)
            assertEquals(palette.gray, palette.textMuted)
            assertEquals(palette.greenLight, palette.accent)
            assertEquals(palette.greenDark, palette.accentDark)
            assertEquals(palette.reserveHoverSurface, palette.surface)
            assertEquals(palette.reserveSurfaceThem, palette.surfaceElevated)
            assertEquals(palette.reserveHoverOnSurfaceThem, palette.surfaceHover)
            assertEquals(palette.grayDivider, palette.border)
            assertEquals(palette.signal, palette.error)
            assertEquals(palette.messagesBubbleThemBg, palette.bubbleThemBg)
            assertEquals(palette.messagesBubbleThemText, palette.bubbleThemText)
            assertEquals(palette.messagesBubbleThemTime, palette.bubbleThemTime)
            assertEquals(palette.reserveSubstrateGrayMuted, palette.popoverRail)
            assertEquals(palette.reservePopoverInset, palette.popoverInset)
            assertEquals(palette.reservePopoverDivider, palette.popoverDivider)
            assertEquals(palette.whiteTemplate.copy(alpha = 0.08f), palette.hairline)
            assertEquals(palette.whiteTemplate.copy(alpha = 0.5f), palette.overlay(0.5f))
            assertEquals(palette.whiteTemplate.copy(alpha = 1f), palette.overlay(5f))
        }
    }

    @Test
    fun `theme ids carry ids polarity and i18n keys`() {
        assertEquals(FloraThemeId.DARK, FloraThemeId.DEFAULT)
        assertEquals(3, FloraThemeId.ALL.size)
        assertEquals("dark", FloraThemeId.DARK.id)
        assertEquals(true, FloraThemeId.DARK.isDark)
        assertEquals("light", FloraThemeId.LIGHT.id)
        assertEquals(false, FloraThemeId.LIGHT.isDark)
        assertEquals("flora", FloraThemeId.FLORA.id)
        assertEquals(true, FloraThemeId.FLORA.isDark)

        assertEquals("mobile.settings_customization.theme_dark", FloraThemeId.DARK.labelKey)
        assertEquals(
            "mobile.settings_customization.theme_dark_description",
            FloraThemeId.DARK.descriptionKey,
        )
        assertEquals("mobile.settings_customization.theme_light", FloraThemeId.LIGHT.labelKey)
        assertEquals("mobile.settings_customization.theme_flora", FloraThemeId.FLORA.labelKey)

        assertEquals(FloraThemeId.DARK, FloraThemeId.fromId("dark"))
        assertEquals(FloraThemeId.LIGHT, FloraThemeId.fromId("light"))
        assertEquals(FloraThemeId.FLORA, FloraThemeId.fromId("flora"))
        assertEquals(null, FloraThemeId.fromId("sepia"))
        assertTrue(FloraThemeId.DARK.label.isNotBlank())
        assertTrue(FloraThemeId.DARK.description.isNotBlank())
    }

    @Test
    fun `hex parser and palette validation reject malformed input`() {
        assertColorHex("#ff9688", parseFloraColorHex("#ff9688"))
        assertColorHex("#ff9688", parseFloraColorHex("ff9688"))
        assertThrows(IllegalArgumentException::class.java) { parseFloraColorHex("#ff96") }
        assertThrows(IllegalArgumentException::class.java) { parseFloraColorHex("#gggggg") }

        assertThrows(IllegalArgumentException::class.java) {
            FloraPalette.parse(FloraThemePalette("dark", true, emptyMap()))
        }
        val missingOne = FloraDesignTokens.FLORA_THEME_PALETTES.getValue("dark").tokens - "bg"
        assertThrows(IllegalArgumentException::class.java) {
            FloraPalette.parse(FloraThemePalette("dark", true, missingOne))
        }
        assertThrows(IllegalArgumentException::class.java) {
            FloraPalette.parse(
                FloraThemePalette(
                    "dark",
                    true,
                    FloraDesignTokens.FLORA_THEME_PALETTES.getValue("dark").tokens + ("extra" to "#000000"),
                ),
            )
        }
        assertThrows(IllegalArgumentException::class.java) {
            FloraPalette.parse(
                FloraThemePalette(
                    "dark",
                    false,
                    FloraDesignTokens.FLORA_THEME_PALETTES.getValue("dark").tokens,
                ),
            )
        }
        assertThrows(IllegalArgumentException::class.java) {
            FloraPalette.parse(
                FloraThemePalette(
                    "sepia",
                    true,
                    FloraDesignTokens.FLORA_THEME_PALETTES.getValue("dark").tokens,
                ),
            )
        }
    }
}
