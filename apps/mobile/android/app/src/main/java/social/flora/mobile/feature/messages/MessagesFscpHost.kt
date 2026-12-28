package social.flora.mobile.feature.messages

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import kotlinx.coroutines.CoroutineScope
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.shell.FloraShellFixture

/**
 * Builds and runs the FSCP controller for the message surfaces: a deterministic
 * fixture controller in preview mode, the FFI-backed real controller otherwise.
 * The controller starts when composed and closes on dispose or key change.
 */
@Composable
internal fun rememberFscpController(
    runtime: FloraRuntime,
    fixture: FloraShellFixture,
    fixtureMode: Boolean,
    scope: CoroutineScope,
): FscpController {
    val controller = remember(runtime, fixture, fixtureMode) {
        if (fixtureMode) {
            FscpController.fixture(fscpScenarioForFixture(fixture))
        } else {
            FscpController.real(
                ffiClient = runtime.ffiClient,
                ownerProvider = { runtime.resolveAuthenticatedOwner() },
                scope = scope,
                apiClient = runtime.apiClient,
                provisioner = runtime.v2Provisioner,
                ownerDeviceIds = runtime.ownerDeviceIds,
                historyBackup = runtime.v2HistoryBackup,
            )
        }
    }
    DisposableEffect(controller) {
        controller.start()
        onDispose { controller.close() }
    }
    return controller
}
