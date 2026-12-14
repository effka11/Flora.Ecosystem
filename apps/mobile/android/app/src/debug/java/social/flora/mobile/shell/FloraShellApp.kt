package social.flora.mobile.shell

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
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
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import social.flora.mobile.R
import social.flora.mobile.shell.auth.DebugShellAuthGateway
import social.flora.mobile.shell.auth.ShellSessionController
import social.flora.mobile.shell.auth.ShellSessionState

/**
 * Debug-only native shell: Welcome -> SignIn/Register/Tabs/About/NotFound/
 * UpgradeRequired/Contribute/CompleteProfile/Notifications/Feed/FeedCompose/
 * CommunitySettings/Communities/People/Music/MusicGenre/MusicSubgenre/
 * MusicArtist/MusicPlaylist/Profile/ProfileUsername/Settings over a pure session
 * reducer.
 * Authentication is not implemented; [DebugShellAuthGateway] always reports
 * `Unavailable` until the DPoP token-binding gate closes.
 *
 * Navigation state is hoisted to the host (`FloraShellActivity`), so the
 * debug-only `flora_shell_screen` intent extra can start and re-target the shell
 * deterministically.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class)
@Composable
internal fun FloraShellApp(screen: FloraShellScreen, onScreenChange: (FloraShellScreen) -> Unit) {
    val session = remember { mutableStateOf<ShellSessionState>(ShellSessionState.SignedOut) }
    val controller = remember {
        ShellSessionController(DebugShellAuthGateway) { next -> session.value = next }
    }
    val scope = rememberCoroutineScope()

    var tab by remember { mutableStateOf(FloraShellTab.Chats) }

    fun returnToWelcome() {
        onScreenChange(FloraShellScreen.Welcome)
    }

    BackHandler(enabled = screen != FloraShellScreen.Welcome) {
        returnToWelcome()
    }

    Scaffold(
        modifier = Modifier
            .fillMaxSize()
            .semantics { testTagsAsResourceId = true }
            .testTag("shell_root"),
        topBar = {
            TopAppBar(
                modifier = Modifier
                    .height(FloraShellGrid.cells(FloraShellGrid.TOP_BAR_HEIGHT))
                    .testTag("top_bar"),
                title = { Text(titleFor(screen)) },
                navigationIcon = {
                    if (screen != FloraShellScreen.Welcome && screen != FloraShellScreen.Tabs) {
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
        // The settings hub is laid out against the full 156-cell frame
        // (`design/layout/mobile/settings.json` ends at cell 153), so the
        // navigation-bar inset must not shrink its declared rows.
        val fullFrameModifier = Modifier
            .fillMaxSize()
            .padding(top = innerPadding.calculateTopPadding())
        when (screen) {
            FloraShellScreen.Welcome -> WelcomeScreen(
                modifier = contentModifier,
                onSignIn = { onScreenChange(FloraShellScreen.SignIn) },
                onContinue = { onScreenChange(FloraShellScreen.Tabs) },
                onAbout = { onScreenChange(FloraShellScreen.About) },
            )

            FloraShellScreen.SignIn -> SignInScreen(
                modifier = contentModifier,
                session = session.value,
                onSubmit = { email, password ->
                    scope.launch { controller.signIn(email, password) }
                },
            )

            FloraShellScreen.Register -> RegisterScreen(
                modifier = contentModifier,
                onSignIn = { onScreenChange(REGISTER_FOOTER_TARGET) },
            )

            FloraShellScreen.Tabs -> TabsScreen(
                modifier = contentModifier,
                tab = tab,
                session = session.value,
                onSignIn = { onScreenChange(FloraShellScreen.SignIn) },
                onSignOut = {
                    controller.signOut()
                    returnToWelcome()
                },
            )

            FloraShellScreen.About -> AboutScreen(modifier = contentModifier)

            FloraShellScreen.NotFound -> NotFoundScreen(
                modifier = contentModifier,
                onHome = { returnToWelcome() },
            )

            FloraShellScreen.UpgradeRequired -> UpgradeRequiredScreen(modifier = contentModifier)

            FloraShellScreen.Contribute -> ContributeScreen(modifier = contentModifier)

            FloraShellScreen.CompleteProfile -> CompleteProfileScreen(
                modifier = contentModifier,
                onBack = { onScreenChange(FloraShellScreen.SignIn) },
            )

            FloraShellScreen.Notifications -> NotificationsScreen(modifier = contentModifier)

            FloraShellScreen.Feed -> FeedScreen(modifier = contentModifier)

            FloraShellScreen.FeedCompose -> FeedComposeScreen(modifier = contentModifier)

            FloraShellScreen.CommunitySettings -> CommunitySettingsScreen(
                modifier = contentModifier,
                onBack = { onScreenChange(COMMUNITY_SETTINGS_BACK_TARGET) },
            )

            FloraShellScreen.Communities -> CommunitiesScreen(modifier = contentModifier)

            FloraShellScreen.People -> PeopleScreen(modifier = contentModifier)

            FloraShellScreen.Music -> MusicScreen(modifier = contentModifier)

            FloraShellScreen.MusicGenre -> MusicGenreScreen(modifier = contentModifier)

            FloraShellScreen.MusicSubgenre -> MusicSubgenreScreen(modifier = contentModifier)

            FloraShellScreen.MusicArtist -> MusicArtistScreen(modifier = contentModifier)

            FloraShellScreen.MusicPlaylist -> MusicPlaylistScreen(modifier = contentModifier)

            FloraShellScreen.Profile -> ProfileScreen(modifier = contentModifier)

            FloraShellScreen.ProfileUsername -> ProfileUsernameScreen(modifier = contentModifier)

            FloraShellScreen.Settings -> SettingsScreen(modifier = fullFrameModifier)

            FloraShellScreen.Community -> CommunityScreen(modifier = contentModifier)

            FloraShellScreen.Messages -> MessagesScreen(modifier = contentModifier)

            FloraShellScreen.MessagesThread -> MessagesThreadScreen(modifier = contentModifier)
        }
    }
}

@Composable
private fun titleFor(screen: FloraShellScreen): String = stringResource(
    when (screen) {
        FloraShellScreen.Welcome, FloraShellScreen.Tabs -> R.string.flora_shell_title
        FloraShellScreen.SignIn -> R.string.flora_shell_sign_in_title
        FloraShellScreen.Register -> R.string.flora_shell_register_bar_title
        FloraShellScreen.About -> R.string.flora_shell_about_title
        FloraShellScreen.NotFound -> R.string.flora_shell_not_found_bar_title
        FloraShellScreen.UpgradeRequired -> R.string.flora_shell_upgrade_bar_title
        FloraShellScreen.Contribute -> R.string.flora_shell_contribute_bar_title
        FloraShellScreen.CompleteProfile -> R.string.flora_shell_complete_profile_bar_title
        FloraShellScreen.Notifications -> R.string.flora_shell_notifications_bar_title
        FloraShellScreen.Feed -> R.string.flora_shell_feed_bar_title
        FloraShellScreen.FeedCompose -> R.string.flora_shell_feed_compose_bar_title
        FloraShellScreen.CommunitySettings -> R.string.flora_shell_community_settings_bar_title
        FloraShellScreen.Communities -> R.string.flora_shell_communities_bar_title
        FloraShellScreen.People -> R.string.flora_shell_people_bar_title
        FloraShellScreen.Music -> R.string.flora_shell_music_bar_title
        FloraShellScreen.MusicGenre -> R.string.flora_shell_music_genre_bar_title
        FloraShellScreen.MusicSubgenre -> R.string.flora_shell_music_subgenre_bar_title
        FloraShellScreen.MusicArtist -> R.string.flora_shell_music_artist_bar_title
        FloraShellScreen.MusicPlaylist -> R.string.flora_shell_music_playlist_bar_title
        FloraShellScreen.Profile -> R.string.flora_shell_profile_bar_title
        FloraShellScreen.ProfileUsername -> R.string.flora_shell_profile_username_bar_title
        FloraShellScreen.Settings -> R.string.flora_shell_settings_bar_title
        FloraShellScreen.Community -> R.string.flora_shell_community_bar_title
        FloraShellScreen.Messages -> R.string.flora_shell_messages_bar_title
        FloraShellScreen.MessagesThread -> R.string.flora_shell_messages_thread_bar_title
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
