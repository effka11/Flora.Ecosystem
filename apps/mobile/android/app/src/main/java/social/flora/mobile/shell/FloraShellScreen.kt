package social.flora.mobile.shell

/**
 * Debug-only intent extra that starts the shell on a fixed surface so trellis
 * measurements are deterministic. The extra exists only in the debug source
 * set; release carries no shell activity.
 */
internal const val FLORA_SHELL_SCREEN_EXTRA = "flora_shell_screen"

/** Surfaces exposed by the native Compose shell. */
internal enum class FloraShellScreen(val surface: String) {
    NotFound("not_found"),
}

private val EXTRA_SCREENS: Map<String, FloraShellScreen> = mapOf(
    "not_found" to FloraShellScreen.NotFound,
)

/**
 * Maps the [FLORA_SHELL_SCREEN_EXTRA] value to a start surface.
 *
 * `not_found` opens the not-found surface; an absent or unknown value lands
 * on `not_found` as well until more surfaces are migrated.
 */
internal fun floraShellScreenFromExtra(value: String?): FloraShellScreen =
    EXTRA_SCREENS[value] ?: FloraShellScreen.NotFound
