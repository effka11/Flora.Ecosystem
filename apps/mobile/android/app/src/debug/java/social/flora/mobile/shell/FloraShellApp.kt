package social.flora.mobile.shell

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.mobile.R
import social.flora.mobile.shell.auth.DebugShellAuthGateway
import social.flora.mobile.shell.auth.ShellSessionController
import social.flora.mobile.shell.auth.ShellSessionState

private enum class FloraShellScreen {
    Welcome,
    SignIn,
    Tabs,
    About,
}

/**
 * Debug-only native shell: Welcome -> SignIn/Tabs/About over a pure session
 * reducer. Authentication is not implemented; [DebugShellAuthGateway] always
 * reports `Unavailable` until the DPoP token-binding gate closes.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FloraShellApp() {
    val session = remember { mutableStateOf<ShellSessionState>(ShellSessionState.SignedOut) }
    val controller = remember {
        ShellSessionController(DebugShellAuthGateway) { next -> session.value = next }
    }
    val scope = rememberCoroutineScope()

    var screen by remember { mutableStateOf(FloraShellScreen.Welcome) }
    var tab by remember { mutableStateOf(FloraShellTab.Chats) }

    fun returnToWelcome() {
        screen = FloraShellScreen.Welcome
    }

    BackHandler(enabled = screen != FloraShellScreen.Welcome) {
        returnToWelcome()
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(titleFor(screen)) },
                navigationIcon = {
                    if (screen == FloraShellScreen.SignIn || screen == FloraShellScreen.About) {
                        IconButton(onClick = { returnToWelcome() }) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Filled.ArrowBack,
                                contentDescription = stringResource(R.string.flora_shell_back),
                            )
                        }
                    }
                },
            )
        },
        bottomBar = {
            if (screen == FloraShellScreen.Tabs) {
                FloraShellTabBar(selected = tab, onSelect = { tab = it })
            }
        },
    ) { innerPadding ->
        val contentModifier = Modifier
            .fillMaxSize()
            .padding(innerPadding)
        when (screen) {
            FloraShellScreen.Welcome -> WelcomeScreen(
                modifier = contentModifier,
                onSignIn = { screen = FloraShellScreen.SignIn },
                onContinue = { screen = FloraShellScreen.Tabs },
                onAbout = { screen = FloraShellScreen.About },
            )

            FloraShellScreen.SignIn -> SignInScreen(
                modifier = contentModifier,
                session = session.value,
                onSubmit = { email, password ->
                    scope.launch { controller.signIn(email, password) }
                },
            )

            FloraShellScreen.Tabs -> TabsScreen(
                modifier = contentModifier,
                tab = tab,
                session = session.value,
                onSignIn = { screen = FloraShellScreen.SignIn },
                onSignOut = {
                    controller.signOut()
                    returnToWelcome()
                },
            )

            FloraShellScreen.About -> AboutScreen(modifier = contentModifier)
        }
    }
}

@Composable
private fun titleFor(screen: FloraShellScreen): String = stringResource(
    when (screen) {
        FloraShellScreen.Welcome, FloraShellScreen.Tabs -> R.string.flora_shell_title
        FloraShellScreen.SignIn -> R.string.flora_shell_sign_in_title
        FloraShellScreen.About -> R.string.flora_shell_about_title
    },
)

@Composable
private fun WelcomeScreen(
    modifier: Modifier,
    onSignIn: () -> Unit,
    onContinue: () -> Unit,
    onAbout: () -> Unit,
) {
    Column(
        modifier = modifier.padding(horizontal = 24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = stringResource(R.string.flora_shell_title),
            style = MaterialTheme.typography.headlineLarge,
        )
        Text(
            text = stringResource(R.string.flora_shell_welcome_subtitle),
            modifier = Modifier.padding(top = 12.dp),
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.secondary,
        )
        Text(
            text = stringResource(R.string.flora_shell_welcome_body),
            modifier = Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
            textAlign = TextAlign.Center,
        )
        Button(
            onClick = onSignIn,
            modifier = Modifier.padding(top = 32.dp),
        ) {
            Text(stringResource(R.string.flora_shell_welcome_sign_in))
        }
        OutlinedButton(
            onClick = onContinue,
            modifier = Modifier.padding(top = 12.dp),
        ) {
            Text(stringResource(R.string.flora_shell_welcome_continue))
        }
        TextButton(onClick = onAbout) {
            Text(stringResource(R.string.flora_shell_welcome_about))
        }
    }
}

@Composable
private fun AboutScreen(modifier: Modifier) {
    Column(
        modifier = modifier.padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = stringResource(R.string.flora_shell_title),
            style = MaterialTheme.typography.headlineSmall,
        )
        Text(
            text = stringResource(R.string.flora_shell_about_shell_label),
            modifier = Modifier.padding(top = 12.dp),
            style = MaterialTheme.typography.titleMedium,
        )
        Text(
            text = stringResource(R.string.flora_shell_about_application),
            modifier = Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
            textAlign = TextAlign.Center,
        )
        Text(
            text = stringResource(R.string.flora_shell_about_slice),
            modifier = Modifier.padding(top = 4.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
            textAlign = TextAlign.Center,
        )
    }
}
