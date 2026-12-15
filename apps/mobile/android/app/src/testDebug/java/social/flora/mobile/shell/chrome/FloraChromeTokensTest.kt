package social.flora.mobile.shell.chrome

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.ui.graphics.Color
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Test

/**
 * Pins the chrome token table to the Expo reference: the dark palette of
 * `apps/mobile/lib/flora_theme_runtime.ts`, the dp metrics of
 * `components/tab_screen_search_header.tsx` / `components/tabbar`, the type
 * scale, `floraMotion` and `lib/energetic_settle.ts` bezier curves.
 */
class FloraChromeTokensTest {

    @Test
    fun `dark palette matches the source tokens`() {
        assertEquals(Color(0xFF0A0A0A), FloraChrome.Colors.Bg)
        assertEquals(Color(0xFFDDE2E8), FloraChrome.Colors.WhiteTemplate)
        assertEquals(Color(0xFFB3B7BC), FloraChrome.Colors.TextSecondary)
        assertEquals(Color(0xFF979A9E), FloraChrome.Colors.Gray)
        assertEquals(Color(0xFF303132), FloraChrome.Colors.GreenDark)
        assertEquals(Color(0xFF1B1B1C), FloraChrome.Colors.Surface)
        assertEquals(Color(0xFF1E1E1F), FloraChrome.Colors.Border)
        assertEquals(Color(0xFFFF9688), FloraChrome.Colors.Signal)
        assertEquals(Color(0xFFE8382C), FloraChrome.Colors.SignalSolid)
    }

    @Test
    fun `hairline and overlay derive from the white template`() {
        // Compose Color stores channels as 8-bit values, so an alpha token is
        // pinned to the nearest 1/255 step.
        val channelStep = 1f / 255f
        val hairline = FloraChrome.Colors.Hairline
        assertEquals(0.08f, hairline.alpha, channelStep)
        assertEquals(FloraChrome.Colors.WhiteTemplate.red, hairline.red, 0f)
        assertEquals(FloraChrome.Colors.WhiteTemplate.green, hairline.green, 0f)
        assertEquals(FloraChrome.Colors.WhiteTemplate.blue, hairline.blue, 0f)

        for (alpha in listOf(0.04f, 0.06f, 0.08f, 0.12f, 0.2f, 0.28f)) {
            val overlay = FloraChrome.Colors.overlay(alpha)
            assertEquals("alpha $alpha", alpha, overlay.alpha, channelStep)
            assertEquals(FloraChrome.Colors.WhiteTemplate.red, overlay.red, 0f)
            assertEquals(FloraChrome.Colors.WhiteTemplate.green, overlay.green, 0f)
            assertEquals(FloraChrome.Colors.WhiteTemplate.blue, overlay.blue, 0f)
        }
    }

    @Test
    fun `metrics match the source dp`() {
        assertEquals(45, FloraChrome.Metrics.TITLE_ROW_DP)
        assertEquals(45, FloraChrome.Metrics.ICON_SLOT_DP)
        assertEquals(45, FloraChrome.Metrics.AVATAR_DP)
        assertEquals(35, FloraChrome.Metrics.CHIP_STRIP_DP)
        assertEquals(45, FloraChrome.Metrics.SEARCH_BOX_DP)
        assertEquals(12, FloraChrome.Metrics.SEARCH_BOX_RADIUS_DP)
        assertEquals(24, FloraChrome.Metrics.ICON_DP)
        assertEquals(20, FloraChrome.Metrics.SEARCH_ICON_DP)
        assertEquals(49, FloraChrome.Metrics.TAB_BAR_DP)
        assertEquals(10, FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP)
        assertEquals(288, FloraChrome.Metrics.DRAWER_DP)
        assertEquals(1, FloraChrome.Metrics.HAIRLINE_DP)
    }

    @Test
    fun `type scale matches the source`() {
        assertEquals(22f, FloraChrome.Type.TITLE_SP)
        assertEquals(28f, FloraChrome.Type.TITLE_LINE_SP)
        assertEquals(0.88f, FloraChrome.Type.TITLE_TRACKING_SP)
        assertEquals(15f, FloraChrome.Type.BODY_SP)
        assertEquals(0.45f, FloraChrome.Type.BODY_TRACKING_SP)
        assertEquals(15f, FloraChrome.Type.CHIP_LABEL_SP)
        assertEquals(0.36f, FloraChrome.Type.AVATAR_INITIALS_RATIO)
    }

    @Test
    fun `motion constants match the source`() {
        assertEquals(150, FloraChrome.Motion.BASE_MS)
        assertEquals(20, FloraChrome.Motion.TAB_DELAY_MS)
        assertEquals(450, FloraChrome.Motion.TAB_REVEAL_MS)
        assertEquals(200, FloraChrome.Motion.SEARCH_MS)
        assertEquals(180, FloraChrome.Motion.ROUTE_FADE_MS)
        assertEquals(0.72f, FloraChrome.Motion.PRESSED_ALPHA)
        assertEquals(0.3f, FloraChrome.Motion.CHAT_PARALLAX)
        assertEquals(0.32f, FloraChrome.Motion.CHAT_DIM)
    }

    @Test
    fun `energetic easings match the source bezier curves`() {
        val open = CubicBezierEasing(0.33f, 1f, 0.2f, 1f)
        val close = CubicBezierEasing(0.36f, 0f, 0.64f, 1f)
        assertEasing(open, FloraChrome.EnergeticOpenEasing)
        assertEasing(close, FloraChrome.EnergeticCloseEasing)
        assertNotEquals(
            FloraChrome.EnergeticOpenEasing.transform(0.25f),
            FloraChrome.EnergeticCloseEasing.transform(0.25f),
        )
    }

    private fun assertEasing(expected: Easing, actual: Easing) {
        for (step in 0..10) {
            val progress = step / 10f
            assertEquals(
                "easing at $progress",
                expected.transform(progress),
                actual.transform(progress),
                0.0001f,
            )
        }
    }
}
