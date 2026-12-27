package social.flora.design

import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.runtime.Immutable

/**
 * Motion timings captured from the current Expo/RN app (plan §4.8, D8).
 * Values mirror `apps/mobile/lib/theme.ts`, `energetic_settle.ts` and the
 * motion catalogue in `documents/design/visual_parity.md` §4.2.
 */
object FloraMotion {
    const val BASE_MS: Int = 150

    /** Tab switch reveal (`baseMs * 3`) and the frame delay before it. */
    const val TAB_TRANSITION_DURATION_MS: Int = BASE_MS * 3
    const val TAB_TRANSITION_DELAY_MS: Int = 20
    const val ROUTE_TRANSITION_CLEAR_MS: Int = TAB_TRANSITION_DURATION_MS + TAB_TRANSITION_DELAY_MS + 50

    const val PAGER_SNAP_VX: Float = 220f
    const val CHIP_GRAB_VELOCITY_PX_PER_SEC: Float = 320f

    /** Layer open/close (sheets, drawer, dialog): `baseMs * 3` / `baseMs * 2`. */
    const val OPEN_MS: Int = BASE_MS * 3
    const val CLOSE_MS: Int = BASE_MS * 2

    /** Energetic settle clamp. */
    const val SETTLE_MIN_MS: Int = BASE_MS
    const val SETTLE_MAX_MS: Int = BASE_MS * 3
    const val SETTLE_MIN_VELOCITY_PX_PER_SEC: Float = 180f

    /** Sheet dim backdrop opacity. */
    const val SHEET_DIM_ALPHA: Float = 0.32f

    /** Theme crossfade (`platform/theme` wrapper watches for stalls). */
    const val THEME_CROSSFADE_MS: Int = 240
    const val THEME_CROSSFADE_WATCHDOG_MS: Int = 1500

    /** Lightbox/overlay fade (`baseMs * 2`). */
    const val LIGHTBOX_FADE_MS: Int = BASE_MS * 2

    /** Auth panels and error toast. */
    const val AUTH_EXIT_MS: Int = BASE_MS
    const val AUTH_ENTER_MS: Int = 850
    const val AUTH_TOAST_ENTER_MS: Int = 260
    const val AUTH_TOAST_EXIT_MS: Int = 180
    const val AUTH_TOAST_DURATION_MS: Int = 4500
    const val AUTH_LAYOUT_MS: Int = 700

    /** Chat push claim timeout. */
    const val CHAT_CLAIM_TIMEOUT_MS: Int = 1200
    const val CHAT_PUSH_PARALLAX: Float = 0.3f
    const val CHAT_PUSH_DIM: Float = 0.32f
    const val CHAT_INSERT_LIFT_MS: Int = 220

    const val MENU_MOTION_MS: Int = BASE_MS
    const val MENU_SCALE_FROM: Float = 0.92f
    const val ONLINE_DOT_FADE_MS: Int = 220
    const val SEARCH_CHROME_MS: Int = (BASE_MS * 4f / 3f).toInt()
    const val AUTH_FIELD_FOCUS_MS: Int = 180

    /** Chat compose field grow/shrink. */
    const val COMPOSE_GROW_MS: Int = 180
}

/** A cubic-bezier curve specification; [toEasing] builds the Compose easing. */
@Immutable
data class FloraBezier(
    val x1: Float,
    val y1: Float,
    val x2: Float,
    val y2: Float,
) {
    fun toEasing(): Easing = CubicBezierEasing(x1, y1, x2, y2)
}

/**
 * Easing curves from the RN motion reference (`documents/design/visual_parity.md`
 * §4.2). New curves are not introduced; screens reuse these constants.
 */
object FloraEasing {
    /** `--flora-ease-out` / `ENERGETIC_OPEN_EASING`. */
    val OpenSpec: FloraBezier = FloraBezier(0.33f, 1f, 0.2f, 1f)

    /** `--flora-ease-in` / `ENERGETIC_CLOSE_EASING` (also theme crossfade). */
    val CloseSpec: FloraBezier = FloraBezier(0.36f, 0f, 0.64f, 1f)

    /** Auth panel exit `cubic-bezier(0.4, 0, 1, 1)`. */
    val AuthExitSpec: FloraBezier = FloraBezier(0.4f, 0f, 1f, 1f)

    /** Auth panel enter `cubic-bezier(0.22, 1, 0.36, 1)`. */
    val AuthEnterSpec: FloraBezier = FloraBezier(0.22f, 1f, 0.36f, 1f)

    /** RN `Easing.out(Easing.cubic)`. */
    val CubicOutSpec: FloraBezier = FloraBezier(0.215f, 0.61f, 0.355f, 1f)

    /** RN `Easing.in(Easing.cubic)`. */
    val CubicInSpec: FloraBezier = FloraBezier(0.55f, 0.055f, 0.675f, 0.19f)

    /** Reanimated `withTiming` default, RN `Easing.inOut(Easing.quad)`. */
    val ReanimatedDefaultSpec: FloraBezier = FloraBezier(0.455f, 0.03f, 0.515f, 0.955f)

    val Open: Easing = OpenSpec.toEasing()
    val Close: Easing = CloseSpec.toEasing()
    val AuthExit: Easing = AuthExitSpec.toEasing()
    val AuthEnter: Easing = AuthEnterSpec.toEasing()
    val CubicOut: Easing = CubicOutSpec.toEasing()
    val CubicIn: Easing = CubicInSpec.toEasing()
    val ReanimatedDefault: Easing = ReanimatedDefaultSpec.toEasing()
    val AnimatedDefault: Easing = Easing { fraction ->
        val ease = CubicBezierEasing(0.42f, 0f, 1f, 1f)
        if (fraction < 0.5f) {
            ease.transform(fraction * 2f) / 2f
        } else {
            1f - ease.transform((1f - fraction) * 2f) / 2f
        }
    }
    val Linear: Easing = LinearEasing
}
