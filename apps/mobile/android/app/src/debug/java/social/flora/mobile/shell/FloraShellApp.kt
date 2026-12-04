package social.flora.mobile.shell

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Person
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

private enum class FloraShellScreen(val title: String) {
    Welcome("Flora"),
    Tabs("Flora"),
    About("О приложении"),
}

private enum class FloraShellTab(val label: String) {
    Chats("Чаты"),
    Feed("Лента"),
    Profile("Профиль"),
}

/**
 * Native shell skeleton: Welcome -> Tabs/About with no network or business
 * logic. M1 auth and real tab content arrive in the next slices.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FloraShellApp() {
    var screen by remember { mutableStateOf(FloraShellScreen.Welcome) }
    var tab by remember { mutableStateOf(FloraShellTab.Chats) }

    BackHandler(enabled = screen != FloraShellScreen.Welcome) {
        screen = FloraShellScreen.Welcome
    }

    Scaffold(
        topBar = {
            TopAppBar(title = { Text(screen.title) })
        },
        bottomBar = {
            if (screen == FloraShellScreen.Tabs) {
                NavigationBar {
                    FloraShellTab.entries.forEach { item ->
                        NavigationBarItem(
                            selected = tab == item,
                            onClick = { tab = item },
                            icon = {
                                Icon(
                                    imageVector = iconFor(item),
                                    contentDescription = item.label,
                                )
                            },
                            label = { Text(item.label) },
                        )
                    }
                }
            }
        },
    ) { innerPadding ->
        when (screen) {
            FloraShellScreen.Welcome -> WelcomeScreen(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding),
                onContinue = { screen = FloraShellScreen.Tabs },
                onAbout = { screen = FloraShellScreen.About },
            )

            FloraShellScreen.Tabs -> TabsScreen(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding),
                tab = tab,
            )

            FloraShellScreen.About -> AboutScreen(
                modifier = Modifier
                    .fillMaxSize()
                    .padding(innerPadding),
            )
        }
    }
}

@Composable
private fun WelcomeScreen(
    modifier: Modifier,
    onContinue: () -> Unit,
    onAbout: () -> Unit,
) {
    Column(
        modifier = modifier.padding(horizontal = 24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("Flora", style = MaterialTheme.typography.headlineLarge)
        Text(
            text = "Нативный каркас M1",
            modifier = Modifier.padding(top = 12.dp),
            style = MaterialTheme.typography.titleMedium,
            color = MaterialTheme.colorScheme.secondary,
        )
        Text(
            text = "Вход и содержимое вкладок появятся в следующих срезах.",
            modifier = Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
            textAlign = TextAlign.Center,
        )
        Button(
            onClick = onContinue,
            modifier = Modifier.padding(top = 32.dp),
        ) {
            Text("Продолжить")
        }
        TextButton(onClick = onAbout) {
            Text("О приложении")
        }
    }
}

@Composable
private fun TabsScreen(modifier: Modifier, tab: FloraShellTab) {
    Column(
        modifier = modifier.padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(tab.label, style = MaterialTheme.typography.headlineSmall)
        Text(
            text = "Экран появится в нативном M2.",
            modifier = Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun AboutScreen(modifier: Modifier) {
    Column(
        modifier = modifier.padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text("Flora", style = MaterialTheme.typography.headlineSmall)
        Text(
            text = "Нативная оболочка M1",
            modifier = Modifier.padding(top = 12.dp),
            style = MaterialTheme.typography.titleMedium,
        )
        Text(
            text = "Приложение: social.flora.mobile",
            modifier = Modifier.padding(top = 8.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
        )
        Text(
            text = "Срез: Compose shell foundation",
            modifier = Modifier.padding(top = 4.dp),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.secondary,
        )
    }
}

private fun iconFor(tab: FloraShellTab): ImageVector = when (tab) {
    FloraShellTab.Chats -> Icons.Filled.Email
    FloraShellTab.Feed -> Icons.Filled.Home
    FloraShellTab.Profile -> Icons.Filled.Person
}
