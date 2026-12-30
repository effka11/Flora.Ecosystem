package social.flora.mobile.shell

/**
 * Debug-only intent extra that starts the shell on a fixed surface so trellis
 * measurements are deterministic. The extra exists only in the debug source
 * set; release carries no shell activity.
 */
internal const val FLORA_SHELL_SCREEN_EXTRA = "flora_shell_screen"
