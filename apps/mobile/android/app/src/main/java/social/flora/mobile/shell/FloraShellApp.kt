package social.flora.mobile.shell

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import social.flora.design.TrellisBox
import social.flora.design.TrellisFrame
import social.flora.ffi.FfiClient
import social.flora.mobile.R
import social.flora.ui.FloraScreenRoot

/** Debug native Compose shell over the declared `FloraTrellis` surfaces. */
@Composable
internal fun FloraShellApp(
    screen: FloraShellScreen,
    ffiClient: FfiClient,
    uiBuildId: String,
) {
    var ffiStatus by remember { mutableStateOf<ShellFfiStatus>(ShellFfiStatus.Handshaking) }

    DisposableEffect(ffiClient) {
        onDispose { ffiClient.unsubscribe() }
    }

    LaunchedEffect(ffiClient, uiBuildId) {
        ffiClient.subscribe()
        ffiStatus = shellFfiStatus(ffiClient.handshake(uiBuildId))
    }

    FloraScreenRoot {
        when (screen) {
            FloraShellScreen.NotFound -> NotFoundScreen(ffiStatus)
        }
    }
}

@Composable
private fun NotFoundScreen(ffiStatus: ShellFfiStatus) {
    TrellisFrame(surface = FloraShellScreen.NotFound.surface) {
        TrellisBox(id = "top_bar")
        TrellisBox(id = "title") {
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(
                    text = stringResource(R.string.flora_shell_not_found_title),
                    color = MaterialTheme.colorScheme.onBackground,
                    textAlign = TextAlign.Center,
                )
            }
        }
        TrellisBox(id = "link") {
            Box(modifier = Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(
                    text = shellFfiStatusText(ffiStatus),
                    color = MaterialTheme.colorScheme.primary,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

@Composable
private fun shellFfiStatusText(status: ShellFfiStatus): String = when (status) {
    ShellFfiStatus.Handshaking -> stringResource(R.string.flora_shell_ffi_handshaking)
    is ShellFfiStatus.Ready -> stringResource(
        R.string.flora_shell_ffi_ready,
        status.bridgeAbiVersion,
    )
    is ShellFfiStatus.Rejected -> stringResource(
        R.string.flora_shell_ffi_rejected,
        status.errorCode?.toString() ?: stringResource(R.string.flora_shell_ffi_error_unknown),
    )
    ShellFfiStatus.Unavailable -> stringResource(R.string.flora_shell_ffi_unavailable)
    ShellFfiStatus.TimedOut -> stringResource(R.string.flora_shell_ffi_timeout)
}
