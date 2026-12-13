package social.flora.mobile.shell

/**
 * Debug-only intent extra that starts the shell on a fixed screen.
 *
 * The value is a snake_case screen id (`not_found`, `upgrade_required`,
 * `signin`, `contribute`, `complete_profile`); anything else opens the shell
 * [FloraShellScreen.Welcome]. The extra exists only in the debug source set:
 * release has no shell activity.
 */
internal const val FLORA_SHELL_SCREEN_EXTRA = "flora_shell_screen"

/** Screens of the debug native shell. */
internal enum class FloraShellScreen {
    Welcome,
    SignIn,
    Tabs,
    About,
    NotFound,
    UpgradeRequired,
    Contribute,
    CompleteProfile,
}

private val EXTRA_SCREENS: Map<String, FloraShellScreen> = mapOf(
    "signin" to FloraShellScreen.SignIn,
    "not_found" to FloraShellScreen.NotFound,
    "upgrade_required" to FloraShellScreen.UpgradeRequired,
    "contribute" to FloraShellScreen.Contribute,
    "complete_profile" to FloraShellScreen.CompleteProfile,
)

/** Maps the [FLORA_SHELL_SCREEN_EXTRA] value to a start screen; unknown opens Welcome. */
internal fun floraShellScreenFromExtra(value: String?): FloraShellScreen =
    EXTRA_SCREENS[value] ?: FloraShellScreen.Welcome
