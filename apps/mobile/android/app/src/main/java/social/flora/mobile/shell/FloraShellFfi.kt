package social.flora.mobile.shell

/** Prefix of the `ui_build_id` sent in the debug shell handshake. */
internal const val SHELL_UI_BUILD_ID_PREFIX = "native-debug-"

/** Builds the handshake `ui_build_id` from the app version name. */
internal fun shellUiBuildId(versionName: String): String = SHELL_UI_BUILD_ID_PREFIX + versionName
