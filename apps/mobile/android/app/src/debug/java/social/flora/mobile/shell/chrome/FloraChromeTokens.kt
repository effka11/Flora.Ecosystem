package social.flora.mobile.shell.chrome

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.ui.graphics.Color

/**
 * Chrome tokens of the debug shell, mirrored from the Expo reference:
 * `apps/mobile/lib/theme.ts` (`floraMotion`), `lib/flora_theme_runtime.ts` and
 * `packages/flora_client_core/src/display/flora_theme_tokens.ts` (dark palette).
 *
 * The chrome layer is the native counterpart of
 * `components/tab_screen_search_header.tsx`, `components/tabbar`,
 * `components/feed_hamburger_menu.tsx` and `components/chrome`.
 * [FloraChromeTokensTest] pins every value.
 */
internal object FloraChrome {

    /** Dark palette of `lib/flora_theme_runtime.ts`. */
    object Colors {
        /** `floraColors.bg` — Neutral Black. */
        val Bg = Color(0xFF0A0A0A)

        /** `floraColors.whiteTemplate` (also `greenLight` and `accent`). */
        val WhiteTemplate = Color(0xFFDDE2E8)

        /** `floraColors.textSecondary`. */
        val TextSecondary = Color(0xFFB3B7BC)

        /** `floraColors.gray` (also `textMuted`). */
        val Gray = Color(0xFF979A9E)

        /** `floraColors.greenDark`; search-box and composer borders. */
        val GreenDark = Color(0xFF303132)

        /** `floraColors.surface` (`reserveHoverSurface`). */
        val Surface = Color(0xFF1B1B1C)

        /** `floraColors.border` (`grayDivider`). */
        val Border = Color(0xFF1E1E1F)

        /** `floraColors.signal`; errors, destructive actions, badges, likes. */
        val Signal = Color(0xFFFF9688)

        /** `floraColors.signalSolid`; blocked-account stroke and status dots. */
        val SignalSolid = Color(0xFFE8382C)

        /** `floraColors.hairline` — white template at 8 %. */
        val Hairline = WhiteTemplate.copy(alpha = 0.08f)

        /** `floraColors.overlay(a)` — white template at [alpha]. */
        fun overlay(alpha: Float): Color = WhiteTemplate.copy(alpha = alpha)
    }

    /** Source dp metrics (`lib/theme.ts` grid 15 / fine 5). */
    object Metrics {
        const val TITLE_ROW_DP = 45
        const val ICON_SLOT_DP = 45
        const val AVATAR_DP = 45
        const val CHIP_STRIP_DP = 35
        const val SEARCH_BOX_DP = 45
        const val SEARCH_BOX_RADIUS_DP = 12
        const val ICON_DP = 24
        const val SEARCH_ICON_DP = 20
        const val TAB_BAR_DP = 49
        const val TAB_BAR_TOP_PAD_DP = 10
        const val DRAWER_DP = 288
        const val HAIRLINE_DP = 1
    }

    /** Source type scale (`kegl` / `tracking` values). */
    object Type {
        const val TITLE_SP = 22f
        const val TITLE_LINE_SP = 28f
        const val TITLE_TRACKING_SP = 0.88f
        const val BODY_SP = 15f
        const val BODY_TRACKING_SP = 0.45f
        const val CHIP_LABEL_SP = 15f
        const val AVATAR_INITIALS_RATIO = 0.36f
    }

    /** Source motion constants (`floraMotion`, `search_chrome_layers`, `chat_push_transition`). */
    object Motion {
        const val BASE_MS = 150
        const val TAB_DELAY_MS = 20
        const val TAB_REVEAL_MS = 450
        const val SEARCH_MS = 200
        const val ROUTE_FADE_MS = 180
        const val PRESSED_ALPHA = 0.72f
        const val CHAT_PARALLAX = 0.3f
        const val CHAT_DIM = 0.32f
    }

    /** `ENERGETIC_OPEN_EASING` — `cubic-bezier(0.33, 1, 0.2, 1)`. */
    val EnergeticOpenEasing: Easing = CubicBezierEasing(0.33f, 1f, 0.2f, 1f)

    /** `ENERGETIC_CLOSE_EASING` — `cubic-bezier(0.36, 0, 0.64, 1)`. */
    val EnergeticCloseEasing: Easing = CubicBezierEasing(0.36f, 0f, 0.64f, 1f)
}
