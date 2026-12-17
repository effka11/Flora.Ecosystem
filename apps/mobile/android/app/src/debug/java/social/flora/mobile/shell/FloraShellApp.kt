package social.flora.mobile.shell

import androidx.activity.compose.BackHandler
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import social.flora.mobile.R
import social.flora.mobile.shell.auth.DebugShellAuthGateway
import social.flora.mobile.shell.auth.ShellSessionController
import social.flora.mobile.shell.auth.ShellSessionState
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraComposeHeader
import social.flora.mobile.shell.chrome.FloraDetailHeader
import social.flora.mobile.shell.chrome.FloraDrawer
import social.flora.mobile.shell.chrome.FloraSettingsHeader
import social.flora.mobile.shell.chrome.FloraSurfaceHeader
import social.flora.mobile.shell.chrome.FloraSurfaceTab
import social.flora.mobile.shell.chrome.FloraTabBar
import social.flora.mobile.shell.chrome.FloraThreadHeader
import social.flora.mobile.shell.chrome.surfaceTabOrNull

/**
 * Debug-only native shell: Welcome -> SignIn/Register/Tabs/About/NotFound/
 * UpgradeRequired/Contribute/CompleteProfile/Notifications/Feed/FeedCompose/
 * CommunitySettings/Communities/People/Music/MusicGenre/MusicSubgenre/
 * MusicArtist/MusicPlaylist/Profile/ProfileUsername/Settings/Community/
 * Messages/MessagesThread over a pure session reducer.
 * Authentication is not implemented; [DebugShellAuthGateway] always reports
 * `Unavailable` until the DPoP token-binding gate closes.
 *
 * The shell chrome (`shell/chrome`) mirrors the Expo reference: the five tab
 * surfaces (feed, music, messages, notifications, profile) get the source
 * surface header inside the 17-cell `top_bar`, an absolute bottom [FloraTabBar]
 * and the hamburger [FloraDrawer]; a switch between two tab surfaces plays the
 * cover -> reveal transition (1 -> 20 ms delay -> 450 ms fade), every other
 * route change fades the content in over 180 ms. Secondary screens keep the
 * Material top bar.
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
    var drawerOpen by remember { mutableStateOf(false) }
    // The header search query is hoisted so tab surfaces can filter their
    // fixture content; each surface starts with an empty query.
    var chromeSearchQuery by remember(screen) { mutableStateOf("") }
    val settingsState = remember(screen) { FloraSettingsScreenState() }
    var previousScreen by remember { mutableStateOf(screen) }
    val coverAlpha = remember { Animatable(0f) }
    val contentAlpha = remember { Animatable(1f) }

    fun returnToWelcome() {
        onScreenChange(FloraShellScreen.Welcome)
    }

    BackHandler(enabled = drawerOpen || screen != FloraShellScreen.Welcome) {
        if (drawerOpen) {
            drawerOpen = false
        } else {
            returnToWelcome()
        }
    }

    LaunchedEffect(screen) {
        val previous = previousScreen
        previousScreen = screen
        if (previous == screen) return@LaunchedEffect
        val previousTab = previous.surfaceTabOrNull()
        val nextTab = screen.surfaceTabOrNull()
        if (previousTab != null && nextTab != null) {
            contentAlpha.snapTo(1f)
            coverAlpha.snapTo(1f)
            delay(FloraChrome.Motion.TAB_DELAY_MS.toLong())
            coverAlpha.animateTo(
                targetValue = 0f,
                animationSpec = tween(
                    durationMillis = FloraChrome.Motion.TAB_REVEAL_MS,
                    easing = FloraChrome.EnergeticOpenEasing,
                ),
            )
        } else {
            coverAlpha.snapTo(0f)
            contentAlpha.snapTo(0f)
            contentAlpha.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraChrome.Motion.ROUTE_FADE_MS,
                    easing = FloraChrome.EnergeticOpenEasing,
                ),
            )
        }
    }

    val navigationBarBottom = WindowInsets.navigationBars
        .asPaddingValues()
        .calculateBottomPadding()

    Box(
        modifier = Modifier
            .fillMaxSize()
            .semantics { testTagsAsResourceId = true },
    ) {
        Scaffold(
            modifier = Modifier
                .fillMaxSize()
                .semantics { testTagsAsResourceId = true }
                .testTag("shell_root"),
            topBar = {
                ShellTopBar(
                    screen = screen,
                    searchQuery = chromeSearchQuery,
                    onSearchQueryChange = { chromeSearchQuery = it },
                    settingsState = settingsState,
                    onMenu = { drawerOpen = true },
                    onBack = { returnToWelcome() },
                    onScreenChange = onScreenChange,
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
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .graphicsLayer { alpha = contentAlpha.value },
            ) {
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
                        onCreate = { onScreenChange(FloraShellScreen.Register) },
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

                    FloraShellScreen.Notifications -> NotificationsScreen(
                        modifier = fullFrameModifier,
                        searchQuery = chromeSearchQuery,
                    )

                    FloraShellScreen.Feed -> FeedScreen(
                        modifier = fullFrameModifier,
                        searchQuery = chromeSearchQuery,
                    )

                    FloraShellScreen.FeedCompose -> FeedComposeScreen(modifier = contentModifier)

                    FloraShellScreen.CommunitySettings -> CommunitySettingsScreen(
                        modifier = contentModifier,
                        onBack = { onScreenChange(COMMUNITY_SETTINGS_BACK_TARGET) },
                    )

                    FloraShellScreen.Communities -> CommunitiesScreen(
                        modifier = fullFrameModifier,
                        searchQuery = chromeSearchQuery,
                    )

                    FloraShellScreen.People -> PeopleScreen(
                        modifier = fullFrameModifier,
                        searchQuery = chromeSearchQuery,
                    )

                    FloraShellScreen.Music -> MusicScreen(
                        modifier = fullFrameModifier,
                        searchQuery = chromeSearchQuery,
                    )

                    FloraShellScreen.MusicGenre -> MusicGenreScreen(modifier = fullFrameModifier)

                    FloraShellScreen.MusicSubgenre -> MusicSubgenreScreen(modifier = fullFrameModifier)

                    FloraShellScreen.MusicArtist -> MusicArtistScreen(modifier = fullFrameModifier)

                    FloraShellScreen.MusicPlaylist -> MusicPlaylistScreen(modifier = fullFrameModifier)

                    FloraShellScreen.Profile -> ProfileScreen(modifier = fullFrameModifier)

                    FloraShellScreen.ProfileUsername -> ProfileUsernameScreen(modifier = fullFrameModifier)

                    FloraShellScreen.Settings -> SettingsScreen(
                        modifier = fullFrameModifier,
                        state = settingsState,
                    )

                    FloraShellScreen.Community -> CommunityScreen(modifier = fullFrameModifier)

                    FloraShellScreen.Messages -> MessagesScreen(
                        modifier = fullFrameModifier,
                        searchQuery = chromeSearchQuery,
                    )

                    FloraShellScreen.MessagesThread -> MessagesThreadScreen(modifier = contentModifier)
                }
            }
        }

        // Tab switch cover: opaque `bg` from the top edge down to the tab bar
        // (59 dp + navigation-bar inset); the tab bar stays visible above it.
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(
                    bottom = (FloraChrome.Metrics.TAB_BAR_DP + FloraChrome.Metrics.TAB_BAR_TOP_PAD_DP).dp +
                        navigationBarBottom,
                )
                .graphicsLayer { alpha = coverAlpha.value }
                .background(FloraChrome.Colors.Bg),
        )

        screen.surfaceTabOrNull()?.let { surfaceTab ->
            FloraTabBar(
                selected = surfaceTab,
                onSelect = { onScreenChange(it.screen) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )
        }

        FloraDrawer(
            open = drawerOpen,
            onDismiss = { drawerOpen = false },
            onNavigate = onScreenChange,
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ShellTopBar(
    screen: FloraShellScreen,
    searchQuery: String,
    onSearchQueryChange: (String) -> Unit,
    settingsState: FloraSettingsScreenState,
    onMenu: () -> Unit,
    onBack: () -> Unit,
    onScreenChange: (FloraShellScreen) -> Unit,
) {
    val tab = screen.surfaceTabOrNull()
    if (tab != null) {
        TabSurfaceTopBar(
            tab = tab,
            searchQuery = searchQuery,
            onSearchQueryChange = onSearchQueryChange,
            onMenu = onMenu,
            onScreenChange = onScreenChange,
        )
        return
    }
    if (screen == FloraShellScreen.Communities) {
        SearchHeaderTopBar(
            key = screen,
            title = stringResource(R.string.flora_shell_communities_bar_title),
            searchPlaceholder = stringResource(R.string.flora_shell_communities_search_placeholder),
            createContentDescription = stringResource(R.string.flora_shell_communities_create),
            searchQuery = searchQuery,
            onSearchQueryChange = onSearchQueryChange,
            onMenu = onMenu,
            onCreate = {},
        )
        return
    }
    if (screen == FloraShellScreen.Contribute) {
        ChromeHostBox {
            key(screen) {
                FloraSurfaceHeader(
                    title = stringResource(R.string.flora_shell_contribute_bar_title),
                    onMenu = onMenu,
                    modifier = Modifier.statusBarsPadding().padding(top = 15.dp),
                )
            }
        }
        return
    }
    if (screen == FloraShellScreen.MessagesThread) {
        ChromeHostBox {
            FloraThreadHeader(
                onBack = onBack,
                onMore = {},
            )
        }
        return
    }
    if (screen == FloraShellScreen.FeedCompose) {
        ChromeHostBox {
            FloraComposeHeader(
                onBack = onBack,
                onMenu = {},
                modifier = Modifier.statusBarsPadding().padding(top = 15.dp),
            )
        }
        return
    }
    if (screen == FloraShellScreen.Settings) {
        ChromeHostBox {
            FloraSettingsHeader(
                state = settingsState,
                onMenu = onMenu,
                modifier = Modifier.statusBarsPadding().padding(top = 15.dp),
            )
        }
        return
    }
    if (
        screen == FloraShellScreen.SignIn ||
        screen == FloraShellScreen.Register ||
        screen == FloraShellScreen.CompleteProfile
    ) {
        ChromeHostBox()
        return
    }
    if (
        screen == FloraShellScreen.MusicArtist ||
        screen == FloraShellScreen.MusicGenre ||
        screen == FloraShellScreen.MusicPlaylist ||
        screen == FloraShellScreen.MusicSubgenre
    ) {
        ChromeHostBox {
            FloraDetailHeader(
                screen = screen,
                onBack = onBack,
            )
        }
        return
    }
    if (screen == FloraShellScreen.People) {
        SearchHeaderTopBar(
            key = screen,
            title = stringResource(R.string.flora_shell_people_bar_title),
            searchPlaceholder = stringResource(R.string.flora_shell_people_search_placeholder),
            createContentDescription = null,
            searchQuery = searchQuery,
            onSearchQueryChange = onSearchQueryChange,
            onMenu = onMenu,
            onCreate = null,
        )
        return
    }
    if (screen == FloraShellScreen.ProfileUsername || screen == FloraShellScreen.Community) {
        ChromeHostBox()
        return
    }
    TopAppBar(
        modifier = Modifier
            .height(FloraShellGrid.cells(FloraShellGrid.TOP_BAR_HEIGHT))
            .testTag("top_bar"),
        title = { Text(titleFor(screen)) },
        navigationIcon = {
            if (screen != FloraShellScreen.Welcome && screen != FloraShellScreen.Tabs) {
                IconButton(onClick = onBack) {
                    Icon(
                        imageVector = Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.flora_shell_back),
                    )
                }
            }
        },
    )
}

@Composable
private fun ChromeHostBox(content: @Composable () -> Unit = {}) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(FloraShellGrid.cells(FloraShellGrid.TOP_BAR_HEIGHT))
            .testTag("top_bar"),
    ) {
        content()
    }
}

@Composable
private fun SearchHeaderTopBar(
    key: Any,
    title: String,
    searchPlaceholder: String?,
    createContentDescription: String?,
    searchQuery: String,
    onSearchQueryChange: (String) -> Unit,
    onMenu: () -> Unit,
    onCreate: (() -> Unit)?,
) {
    ChromeHostBox {
        if (searchPlaceholder != null) {
            key(key) {
                FloraSurfaceHeader(
                    title = title,
                    onMenu = onMenu,
                    modifier = Modifier.statusBarsPadding().padding(top = 15.dp),
                    searchPlaceholder = searchPlaceholder,
                    searchQuery = searchQuery,
                    onSearchQueryChange = onSearchQueryChange,
                    onCreate = onCreate,
                    createContentDescription = createContentDescription,
                )
            }
        }
    }
}

@Composable
private fun TabSurfaceTopBar(
    tab: FloraSurfaceTab,
    searchQuery: String,
    onSearchQueryChange: (String) -> Unit,
    onMenu: () -> Unit,
    onScreenChange: (FloraShellScreen) -> Unit,
) {
    val searchPlaceholderRes = tab.searchPlaceholderResOrNull()
    val createDescriptionRes = tab.createContentDescriptionResOrNull()
    SearchHeaderTopBar(
        key = tab,
        title = stringResource(tab.labelRes),
        searchPlaceholder = searchPlaceholderRes?.let { stringResource(it) },
        createContentDescription = createDescriptionRes?.let { stringResource(it) },
        searchQuery = searchQuery,
        onSearchQueryChange = onSearchQueryChange,
        onMenu = onMenu,
        onCreate = when (tab) {
            FloraSurfaceTab.Feed -> {
                { onScreenChange(FloraShellScreen.FeedCompose) }
            }

            FloraSurfaceTab.Music,
            FloraSurfaceTab.Messages,
            -> {
                {}
            }

            FloraSurfaceTab.Notifications,
            FloraSurfaceTab.Profile,
            -> null
        },
    )
}

private fun FloraSurfaceTab.searchPlaceholderResOrNull(): Int? = when (this) {
    FloraSurfaceTab.Feed -> R.string.flora_shell_feed_search_placeholder
    FloraSurfaceTab.Music -> R.string.flora_shell_music_search_placeholder
    FloraSurfaceTab.Messages -> R.string.flora_shell_messages_search_placeholder
    FloraSurfaceTab.Notifications -> R.string.flora_shell_notifications_search_placeholder
    FloraSurfaceTab.Profile -> null
}

private fun FloraSurfaceTab.createContentDescriptionResOrNull(): Int? = when (this) {
    FloraSurfaceTab.Feed -> R.string.flora_shell_feed_create
    FloraSurfaceTab.Music -> R.string.flora_shell_music_create
    FloraSurfaceTab.Messages -> R.string.flora_shell_messages_create
    FloraSurfaceTab.Notifications,
    FloraSurfaceTab.Profile,
    -> null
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
