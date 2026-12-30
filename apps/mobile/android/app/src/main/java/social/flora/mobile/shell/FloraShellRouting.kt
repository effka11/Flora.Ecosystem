package social.flora.mobile.shell

import social.flora.design.FloraThemeId
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.platform.DeepLinkRouter

/**
 * Resolves the `flora_shell_screen` debug extra:
 * - `null` (extra absent) returns `null`, keeping the normal session gate;
 * - any of the 30 surface ids forces that surface;
 * - any other present value lands on `not_found`.
 */
internal fun floraShellRouteFromExtra(value: String?): FloraRoute? = when (value) {
    null -> null
    else -> FloraRoute(FloraSurface.fromId(value) ?: FloraSurface.NOT_FOUND)
}

/**
 * Debug-only intent extras (`flora_shell_*`) are honoured only in debug builds; release
 * builds ignore them so an external intent cannot force a surface, fixture or theme.
 */
internal fun floraShellDebugExtra(value: String?, debugBuild: Boolean): String? =
    if (debugBuild) value else null

/** Debug extra that selects the theme of deterministic captures (dark/light/flora). */
internal const val FLORA_SHELL_THEME_EXTRA = "flora_shell_theme"

/** Debug extra carrying a deep link when adb cannot set `intent.data`. */
internal const val FLORA_SHELL_DEEPLINK_EXTRA = "flora_shell_deeplink"

/** Resolves the `flora_shell_theme` extra; absent or unknown keeps the default dark theme. */
internal fun floraShellThemeFromExtra(value: String?): FloraThemeId =
    FloraThemeId.fromId(value ?: "") ?: FloraThemeId.DEFAULT

/** Resolves a theme override only when the `flora_shell_theme` extra is actually present. */
internal fun floraShellThemeOverride(value: String?): FloraThemeId? =
    if (value == null) null else floraShellThemeFromExtra(value)

/** The activity's own `flora://native-shell` entry link is not a screen route. */
internal fun isNativeShellDeepLink(raw: String?): Boolean {
    if (raw == null) return false
    if (raw == "flora://native-shell") return true
    return raw.startsWith("flora://native-shell/") ||
        raw.startsWith("flora://native-shell?") ||
        raw.startsWith("flora://native-shell#")
}

/** Chooses the intent data link first, then the debug extra fallback. */
internal fun floraShellDeepLinkRaw(intentData: String?, extra: String?): String? =
    intentData?.takeIf { it.isNotEmpty() } ?: extra?.takeIf { it.isNotEmpty() }

/**
 * Validates and resolves an inbound shell deep link. Returns `null` for
 * invalid, foreign or unknown links and for the native-shell entry link; the
 * activity treats `null` as rejected and never navigates on it.
 */
internal fun resolveValidShellDeepLink(raw: String?, debugBuild: Boolean = true): FloraRoute? {
    if (raw == null || isNativeShellDeepLink(raw)) return null
    val resolved = DeepLinkRouter.resolve(raw, allowDevScheme = debugBuild) ?: return null
    val surface = FloraSurface.fromId(resolved.surfaceId) ?: return null
    return FloraRoute(surface, resolved.params)
}

/** Parses an inbound intent data link; the native-shell entry link returns `null`. */
internal fun floraShellDeepLinkRoute(raw: String?, debugBuild: Boolean = true): FloraRoute? {
    if (raw == null || isNativeShellDeepLink(raw)) return null
    return resolveValidShellDeepLink(raw, debugBuild) ?: FloraRoute(FloraSurface.NOT_FOUND)
}
