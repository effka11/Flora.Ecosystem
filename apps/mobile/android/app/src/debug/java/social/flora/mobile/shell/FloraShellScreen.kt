package social.flora.mobile.shell

/**
 * Debug-only intent extra that starts the shell on a fixed screen.
 *
 * The value is a snake_case screen id (`not_found`, `upgrade_required`,
 * `signin`, `register`, `contribute`, `complete_profile`, `notifications`,
 * `feed`, `feed_compose`, `community_settings`, `communities`, `community`,
 * `messages`, `messages_thread`, `people`,
 * `music`, `music_genre`, `music_subgenre`, `music_artist`, `music_playlist`,
 * `profile`, `profile_username`, `settings`); anything else opens the shell
 * [FloraShellScreen.Welcome].
 * The extra exists only in the debug source set: release has no shell activity.
 */
internal const val FLORA_SHELL_SCREEN_EXTRA = "flora_shell_screen"

/** Screens of the debug native shell. */
internal enum class FloraShellScreen {
    Welcome,
    SignIn,
    Register,
    Tabs,
    About,
    NotFound,
    UpgradeRequired,
    Contribute,
    CompleteProfile,
    Notifications,
    Feed,
    FeedCompose,
    CommunitySettings,
    Communities,
    People,
    Music,
    MusicGenre,
    MusicSubgenre,
    MusicArtist,
    MusicPlaylist,
    Profile,
    ProfileUsername,
    Settings,
    Community,
    Messages,
    MessagesThread,
}

private val EXTRA_SCREENS: Map<String, FloraShellScreen> = mapOf(
    "signin" to FloraShellScreen.SignIn,
    "register" to FloraShellScreen.Register,
    "not_found" to FloraShellScreen.NotFound,
    "upgrade_required" to FloraShellScreen.UpgradeRequired,
    "contribute" to FloraShellScreen.Contribute,
    "complete_profile" to FloraShellScreen.CompleteProfile,
    "notifications" to FloraShellScreen.Notifications,
    "feed" to FloraShellScreen.Feed,
    "feed_compose" to FloraShellScreen.FeedCompose,
    "community_settings" to FloraShellScreen.CommunitySettings,
    "communities" to FloraShellScreen.Communities,
    "people" to FloraShellScreen.People,
    "music" to FloraShellScreen.Music,
    "music_genre" to FloraShellScreen.MusicGenre,
    "music_subgenre" to FloraShellScreen.MusicSubgenre,
    "music_artist" to FloraShellScreen.MusicArtist,
    "music_playlist" to FloraShellScreen.MusicPlaylist,
    "profile" to FloraShellScreen.Profile,
    "profile_username" to FloraShellScreen.ProfileUsername,
    "settings" to FloraShellScreen.Settings,
    "community" to FloraShellScreen.Community,
    "messages" to FloraShellScreen.Messages,
    "messages_thread" to FloraShellScreen.MessagesThread,
)

/** Maps the [FLORA_SHELL_SCREEN_EXTRA] value to a start screen; unknown opens Welcome. */
internal fun floraShellScreenFromExtra(value: String?): FloraShellScreen =
    EXTRA_SCREENS[value] ?: FloraShellScreen.Welcome
