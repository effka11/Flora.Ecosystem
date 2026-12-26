package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.ffi.FfiAbi
import social.flora.ffi.HandshakeOutcome
import social.flora.ffi.contracts.BridgeHandshake

class FloraShellFfiTest {

    @Test
    fun `ui build id prefixes the version name`() {
        assertEquals("native-debug-0.16.0-alpha", shellUiBuildId("0.16.0-alpha"))
        assertEquals("native-debug-", shellUiBuildId(""))
    }

    @Test
    fun `ready outcome maps the bridge abi version`() {
        val outcome = HandshakeOutcome.Ready(
            handshake = BridgeHandshake(
                bridgeAbiVersion = 2L,
                uiBuildId = "native-debug-0.16.0-alpha",
            ),
            state = null,
        )
        assertEquals(ShellFfiStatus.Ready(2L), shellFfiStatus(outcome))
    }

    @Test
    fun `rejected outcome keeps only the numeric error code`() {
        assertEquals(
            ShellFfiStatus.Rejected(FfiAbi.UNSUPPORTED_ABI_VERSION),
            shellFfiStatus(
                HandshakeOutcome.Rejected(
                    errorCode = FfiAbi.UNSUPPORTED_ABI_VERSION,
                    error = "sensitive detail",
                ),
            ),
        )
        assertEquals(
            ShellFfiStatus.Rejected(null),
            shellFfiStatus(HandshakeOutcome.Rejected(errorCode = null, error = null)),
        )
    }

    @Test
    fun `unavailable and timeout outcomes map to terminal states`() {
        assertEquals(ShellFfiStatus.Unavailable, shellFfiStatus(HandshakeOutcome.Unavailable))
        assertEquals(ShellFfiStatus.TimedOut, shellFfiStatus(HandshakeOutcome.TimedOut))
    }
}
