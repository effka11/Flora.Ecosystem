package social.flora.mobile.shell

import androidx.compose.runtime.staticCompositionLocalOf

/**
 * Debug-only intent extra that selects a deterministic preview fixture for a
 * surface. Absent (`null`) or unknown values keep the real FFI/API path.
 */
internal const val FLORA_SHELL_FIXTURE_EXTRA = "flora_shell_fixture"

/** Deterministic preview data sets available to the debug shell. */
enum class FloraShellFixture(val extraValue: String) {
    None(""),
    Notifications("notifications"),
    People("people"),
    Feed("feed"),
    FeedScrolled("feed_scrolled"),
    FeedMenuSheet("feed_menu_sheet"),
    FeedAfterScrollMedia("feed_after_scroll_media"),
    FeedLightbox("feed_lightbox"),
    FeedCompose("feed_compose"),
    FeedComposeMenu("feed_compose_menu"),
    Profile("profile"),
    ProfileBioModal("profile_bio_modal"),
    ProfileUsername("profile_username"),
    Communities("communities"),
    CommunitiesSubscribed("communities_subscribed"),
    CommunitiesSearchResults("communities_search_results"),
    CommunitiesCreateSheet("communities_create_sheet"),
    Community("community"),
    CommunitySettings("community_settings"),
    CommunitySettingsNoAccess("community_settings_no_access"),
    CommunitySettingsLoading("community_settings_loading"),
    Music("music"),
    MusicMyMusic("music_my_music"),
    MusicMyMusicLibrary("music_my_music_library"),
    MusicGenre("music_genre"),
    MusicGenreError("music_genre_error"),
    MusicSubgenre("music_subgenre"),
    MusicSubgenreError("music_subgenre_error"),
    MusicArtist("music_artist"),
    MusicArtistError("music_artist_error"),
    MusicPlaylist("music_playlist"),
    MusicPlaylistError("music_playlist_error"),
    Settings("settings"),
    SettingsAccount("settings_account"),
    SettingsCustomization("settings_customization"),
    SettingsCustomizationSaveConfirm("settings_customization_save_confirm_modal"),
    SettingsFeed("settings_feed"),
    SettingsNotifications("settings_notifications"),
    SettingsPrivacy("settings_privacy"),
    SettingsSecurity("settings_security"),
    SettingsUpdates("settings_updates"),
    Messages("messages"),
    MessagesSearch("messages_search"),
    MessagesSelection("messages_selection"),
    MessagesMoreMenu("messages_more_menu"),
    MessagesCreateMenu("messages_create_menu"),
    MessagesCreateFolder("messages_create_folder"),
    MessagesCreateGroup("messages_create_group"),
    MessagesFscpUnlock("messages_fscp_unlock"),
    MessagesFscpBanner("messages_fscp_banner"),
    MessagesFolders("messages_folders"),
    MessagesEmpty("messages_empty"),
    MessagesLoading("messages_loading"),
    MessagesError("messages_error"),
    MessagesThread("messages_thread"),
    MessagesThreadKeyboard("messages_thread_keyboard"),
    MessagesThreadMoreMenu("messages_thread_more_menu"),
    MessagesThreadBubbleMenu("messages_thread_bubble_menu"),
    MessagesThreadReport("messages_thread_report"),
    MessagesThreadMembers("messages_thread_members"),
    MessagesThreadSafety("messages_thread_safety"),
    MessagesThreadSafetyVerified("messages_thread_safety_verified"),
    MessagesThreadIdentityWarning("messages_thread_identity_warning"),
    MessagesThreadUnlock("messages_thread_unlock"),
    MessagesThreadVoice("messages_thread_voice"),
    MessagesThreadEmoji("messages_thread_emoji"),
    MessagesThreadReply("messages_thread_reply"),
    MessagesThreadPhoto("messages_thread_photo"),
    MessagesThreadStates("messages_thread_states"),
    ;

    companion object {
        fun fromExtra(value: String?): FloraShellFixture =
            entries.firstOrNull { it.extraValue.isNotEmpty() && it.extraValue == value } ?: None
    }
}

/** Active debug fixture of the current shell composition. */
val LocalFloraShellFixture = staticCompositionLocalOf { FloraShellFixture.None }
