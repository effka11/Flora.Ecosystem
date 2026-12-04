package social.flora.mobile.shell

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellSessionState

internal enum class FloraShellTab(val labelRes: Int) {
    Chats(R.string.flora_shell_tab_chats),
    Feed(R.string.flora_shell_tab_feed),
    Profile(R.string.flora_shell_tab_profile),
}

@Composable
internal fun FloraShellTabBar(selected: FloraShellTab, onSelect: (FloraShellTab) -> Unit) {
    NavigationBar {
        FloraShellTab.entries.forEach { item ->
            val label = stringResource(item.labelRes)
            NavigationBarItem(
                selected = selected == item,
                onClick = { onSelect(item) },
                icon = {
                    Icon(imageVector = iconFor(item), contentDescription = label)
                },
                label = { Text(label) },
            )
        }
    }
}

@Composable
internal fun TabsScreen(
    modifier: Modifier,
    tab: FloraShellTab,
    session: ShellSessionState,
    onSignIn: () -> Unit,
    onSignOut: () -> Unit,
) {
    Column(
        modifier = modifier.padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = stringResource(tab.labelRes),
            style = MaterialTheme.typography.headlineSmall,
            textAlign = TextAlign.Center,
        )
        Text(
            text = stringResource(R.string.flora_shell_tab_empty),
            modifier = Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
            textAlign = TextAlign.Center,
        )
        if (tab == FloraShellTab.Profile) {
            ProfileSessionBlock(
                modifier = Modifier.padding(top = 24.dp),
                session = session,
                onSignIn = onSignIn,
                onSignOut = onSignOut,
            )
        }
    }
}

@Composable
private fun ProfileSessionBlock(
    modifier: Modifier,
    session: ShellSessionState,
    onSignIn: () -> Unit,
    onSignOut: () -> Unit,
) {
    Column(
        modifier = modifier,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        when (session) {
            is ShellSessionState.SignedIn -> {
                Text(
                    text = stringResource(R.string.flora_shell_profile_signed_in_as, session.email),
                    style = MaterialTheme.typography.bodyMedium,
                    textAlign = TextAlign.Center,
                )
                Button(
                    onClick = onSignOut,
                    modifier = Modifier.padding(top = 16.dp),
                ) {
                    Text(stringResource(R.string.flora_shell_profile_sign_out))
                }
            }

            ShellSessionState.SignedOut,
            is ShellSessionState.Failed,
            -> {
                Text(
                    text = stringResource(R.string.flora_shell_profile_signed_out),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.secondary,
                    textAlign = TextAlign.Center,
                )
                Button(
                    onClick = onSignIn,
                    modifier = Modifier.padding(top = 16.dp),
                ) {
                    Text(stringResource(R.string.flora_shell_profile_sign_in))
                }
            }

            ShellSessionState.SigningIn -> Unit
        }
    }
}

private fun iconFor(tab: FloraShellTab): ImageVector = when (tab) {
    FloraShellTab.Chats -> Icons.Filled.Email
    FloraShellTab.Feed -> Icons.Filled.Home
    FloraShellTab.Profile -> Icons.Filled.Person
}
