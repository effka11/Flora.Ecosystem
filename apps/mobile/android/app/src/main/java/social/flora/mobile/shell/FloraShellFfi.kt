package social.flora.mobile.shell

import social.flora.ffi.HandshakeOutcome

/** Prefix of the `ui_build_id` sent in the debug shell handshake. */
internal const val SHELL_UI_BUILD_ID_PREFIX = "native-debug-"

/** Builds the handshake `ui_build_id` from the app version name. */
internal fun shellUiBuildId(versionName: String): String = SHELL_UI_BUILD_ID_PREFIX + versionName

/** UI state of the debug shell FFI handshake. */
internal sealed interface ShellFfiStatus {
    data object Handshaking : ShellFfiStatus

    data class Ready(val bridgeAbiVersion: Long) : ShellFfiStatus

    data class Rejected(val errorCode: Int?) : ShellFfiStatus

    data object Unavailable : ShellFfiStatus

    data object TimedOut : ShellFfiStatus
}

/**
 * Maps the typed handshake outcome to a shell status. Raw error text stays
 * out of the UI: only the stable numeric error code is kept.
 */
internal fun shellFfiStatus(outcome: HandshakeOutcome): ShellFfiStatus = when (outcome) {
    is HandshakeOutcome.Ready -> ShellFfiStatus.Ready(outcome.handshake.bridgeAbiVersion)
    is HandshakeOutcome.Rejected -> ShellFfiStatus.Rejected(outcome.errorCode)
    HandshakeOutcome.Unavailable -> ShellFfiStatus.Unavailable
    HandshakeOutcome.TimedOut -> ShellFfiStatus.TimedOut
}
