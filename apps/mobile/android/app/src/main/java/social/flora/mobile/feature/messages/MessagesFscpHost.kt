package social.flora.mobile.feature.messages

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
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
                bootstrapCache = runtime.fscpBootstrapCache,
                messageCache = runtime.fscpMessageCache,
            )
        }
    }
    DisposableEffect(controller) {
        controller.start()
        onDispose { controller.close() }
    }
    return controller
}

/**
 * Retries an unresolved FSCP bootstrap check while the screen is in the foreground.
 *
 * A transient network or FFI failure settles the initial check as FAILED (the banner with the
 * manual retry button); this effect retries with backoff, so the banner heals itself once the
 * network is reachable again and disappears on returning to the foreground. The retry runs on
 * the screen scope so the state flip to CHECKING (which restarts this effect) cannot cancel it.
 */
@Composable
internal fun FscpBootstrapAutoRetry(
    controller: FscpController,
    initialCheck: FscpInitialCheck,
    fixtureMode: Boolean,
    sessionAuthenticated: Boolean,
    scope: CoroutineScope,
) {
    if (fixtureMode) return
    val lifecycleOwner = LocalLifecycleOwner.current
    val settled = initialCheck == FscpInitialCheck.SETTLED
    val attempts = remember(controller, settled) { intArrayOf(0) }
    LaunchedEffect(controller, initialCheck, fixtureMode, sessionAuthenticated) {
        if (!sessionAuthenticated || !fscpInitialCheckRetryable(initialCheck)) return@LaunchedEffect
        lifecycleOwner.repeatOnLifecycle(Lifecycle.State.STARTED) {
            val delayMs = fscpBootstrapRetryDelayMs(attempts[0])
            attempts[0] += 1
            delay(delayMs)
            scope.launch { controller.retryProvisioning() }
        }
    }
}
