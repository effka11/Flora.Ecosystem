package social.flora.design

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertSame
import org.junit.Test

class FloraPaletteBlendTest {

    @Test
    fun `blend returns exact endpoints and interpolates every token`() {
        val dark = FloraPalette.forTheme(FloraThemeId.DARK)
        val light = FloraPalette.forTheme(FloraThemeId.LIGHT)

        assertSame(dark, blendFloraPalettes(dark, light, 0f))
        assertSame(light, blendFloraPalettes(dark, light, 1f))
        assertSame(dark, blendFloraPalettes(dark, light, -0.5f))
        assertSame(light, blendFloraPalettes(dark, light, 1.5f))

        val mid = blendFloraPalettes(dark, light, 0.5f)
        assertEquals(light.themeId, mid.themeId)
        assertEquals(FloraPalette.TOKEN_NAMES.size, mid.tokenColors.size)
        assertEquals(FloraPalette.TOKEN_NAMES.toSet(), mid.tokenHex.keys)

        val tolerance = 1f / 255f
        assertEquals((dark.bg.red + light.bg.red) / 2f, mid.bg.red, tolerance)
        assertEquals((dark.bg.green + light.bg.green) / 2f, mid.bg.green, tolerance)
        assertEquals((dark.bg.blue + light.bg.blue) / 2f, mid.bg.blue, tolerance)
        assertNotEquals(dark.tokenHex["bg"], mid.tokenHex["bg"])
        assertNotEquals(light.tokenHex["bg"], mid.tokenHex["bg"])
    }
}
