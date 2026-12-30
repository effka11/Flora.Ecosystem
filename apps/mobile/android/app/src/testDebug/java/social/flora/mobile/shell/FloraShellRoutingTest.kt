package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.design.FloraThemeId
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface

class FloraShellRoutingTest {

    @Test
    fun `absent extra keeps the normal session gate`() {
        assertNull(floraShellRouteFromExtra(null))
    }

    @Test
    fun `every surface id is accepted by the debug extra`() {
        for (surface in FloraSurface.ALL) {
            assertEquals(
                FloraRoute(surface),
                floraShellRouteFromExtra(surface.id),
            )
        }
        assertEquals(30, FloraSurface.ALL.size)
    }

    @Test
    fun `unknown or empty extra opens not found`() {
        assertEquals(FloraRoute(FloraSurface.NOT_FOUND), floraShellRouteFromExtra(""))
        assertEquals(FloraRoute(FloraSurface.NOT_FOUND), floraShellRouteFromExtra("not-found"))
        assertEquals(FloraRoute(FloraSurface.NOT_FOUND), floraShellRouteFromExtra("NOT_FOUND"))
        assertEquals(FloraRoute(FloraSurface.NOT_FOUND), floraShellRouteFromExtra("feed/compose"))
    }

    @Test
    fun `fixture extra selects only known deterministic previews`() {
        assertEquals(FloraShellFixture.None, FloraShellFixture.fromExtra(null))
        assertEquals(FloraShellFixture.None, FloraShellFixture.fromExtra(""))
        assertEquals(FloraShellFixture.None, FloraShellFixture.fromExtra("unknown"))
        assertEquals(FloraShellFixture.Notifications, FloraShellFixture.fromExtra("notifications"))
        assertEquals(FloraShellFixture.People, FloraShellFixture.fromExtra("people"))
        assertEquals(FloraShellFixture.Feed, FloraShellFixture.fromExtra("feed"))
        assertEquals(FloraShellFixture.FeedScrolled, FloraShellFixture.fromExtra("feed_scrolled"))
        assertEquals(FloraShellFixture.FeedMenuSheet, FloraShellFixture.fromExtra("feed_menu_sheet"))
        assertEquals(
            FloraShellFixture.FeedAfterScrollMedia,
            FloraShellFixture.fromExtra("feed_after_scroll_media"),
        )
        assertEquals(FloraShellFixture.FeedLightbox, FloraShellFixture.fromExtra("feed_lightbox"))
        assertEquals(FloraShellFixture.FeedCompose, FloraShellFixture.fromExtra("feed_compose"))
        assertEquals(FloraShellFixture.FeedComposeMenu, FloraShellFixture.fromExtra("feed_compose_menu"))
        assertEquals(FloraShellFixture.Profile, FloraShellFixture.fromExtra("profile"))
        assertEquals(FloraShellFixture.ProfileBioModal, FloraShellFixture.fromExtra("profile_bio_modal"))
        assertEquals(FloraShellFixture.ProfileUsername, FloraShellFixture.fromExtra("profile_username"))
        assertEquals(FloraShellFixture.Communities, FloraShellFixture.fromExtra("communities"))
        assertEquals(
            FloraShellFixture.CommunitiesSubscribed,
            FloraShellFixture.fromExtra("communities_subscribed"),
        )
        assertEquals(
            FloraShellFixture.CommunitiesSearchResults,
            FloraShellFixture.fromExtra("communities_search_results"),
        )
        assertEquals(
            FloraShellFixture.CommunitiesCreateSheet,
            FloraShellFixture.fromExtra("communities_create_sheet"),
        )
        assertEquals(FloraShellFixture.Community, FloraShellFixture.fromExtra("community"))
        assertEquals(FloraShellFixture.CommunitySettings, FloraShellFixture.fromExtra("community_settings"))
        assertEquals(
            FloraShellFixture.CommunitySettingsNoAccess,
            FloraShellFixture.fromExtra("community_settings_no_access"),
        )
        assertEquals(
            FloraShellFixture.CommunitySettingsLoading,
            FloraShellFixture.fromExtra("community_settings_loading"),
        )
        assertEquals(FloraShellFixture.Music, FloraShellFixture.fromExtra("music"))
        assertEquals(FloraShellFixture.MusicMyMusic, FloraShellFixture.fromExtra("music_my_music"))
        assertEquals(
            FloraShellFixture.MusicMyMusicLibrary,
            FloraShellFixture.fromExtra("music_my_music_library"),
        )
        assertEquals(FloraShellFixture.MusicGenre, FloraShellFixture.fromExtra("music_genre"))
        assertEquals(
            FloraShellFixture.MusicGenreError,
            FloraShellFixture.fromExtra("music_genre_error"),
        )
        assertEquals(FloraShellFixture.MusicSubgenre, FloraShellFixture.fromExtra("music_subgenre"))
        assertEquals(
            FloraShellFixture.MusicSubgenreError,
            FloraShellFixture.fromExtra("music_subgenre_error"),
        )
        assertEquals(FloraShellFixture.MusicArtist, FloraShellFixture.fromExtra("music_artist"))
        assertEquals(
            FloraShellFixture.MusicArtistError,
            FloraShellFixture.fromExtra("music_artist_error"),
        )
        assertEquals(FloraShellFixture.MusicPlaylist, FloraShellFixture.fromExtra("music_playlist"))
        assertEquals(
            FloraShellFixture.MusicPlaylistError,
            FloraShellFixture.fromExtra("music_playlist_error"),
        )
        assertEquals(FloraShellFixture.Settings, FloraShellFixture.fromExtra("settings"))
        assertEquals(FloraShellFixture.SettingsAccount, FloraShellFixture.fromExtra("settings_account"))
        assertEquals(
            FloraShellFixture.SettingsCustomization,
            FloraShellFixture.fromExtra("settings_customization"),
        )
        assertEquals(
            FloraShellFixture.SettingsCustomizationSaveConfirm,
            FloraShellFixture.fromExtra("settings_customization_save_confirm_modal"),
        )
        assertEquals(FloraShellFixture.SettingsFeed, FloraShellFixture.fromExtra("settings_feed"))
        assertEquals(
            FloraShellFixture.SettingsNotifications,
            FloraShellFixture.fromExtra("settings_notifications"),
        )
        assertEquals(
            FloraShellFixture.SettingsPrivacy,
            FloraShellFixture.fromExtra("settings_privacy"),
        )
        assertEquals(
            FloraShellFixture.SettingsSecurity,
            FloraShellFixture.fromExtra("settings_security"),
        )
        assertEquals(
            FloraShellFixture.SettingsUpdates,
            FloraShellFixture.fromExtra("settings_updates"),
        )
        assertEquals(FloraShellFixture.Messages, FloraShellFixture.fromExtra("messages"))
        assertEquals(FloraShellFixture.MessagesSearch, FloraShellFixture.fromExtra("messages_search"))
        assertEquals(
            FloraShellFixture.MessagesSelection,
            FloraShellFixture.fromExtra("messages_selection"),
        )
        assertEquals(
            FloraShellFixture.MessagesMoreMenu,
            FloraShellFixture.fromExtra("messages_more_menu"),
        )
        assertEquals(
            FloraShellFixture.MessagesCreateMenu,
            FloraShellFixture.fromExtra("messages_create_menu"),
        )
        assertEquals(
            FloraShellFixture.MessagesCreateFolder,
            FloraShellFixture.fromExtra("messages_create_folder"),
        )
        assertEquals(
            FloraShellFixture.MessagesCreateGroup,
            FloraShellFixture.fromExtra("messages_create_group"),
        )
        assertEquals(
            FloraShellFixture.MessagesFscpUnlock,
            FloraShellFixture.fromExtra("messages_fscp_unlock"),
        )
        assertEquals(
            FloraShellFixture.MessagesFscpBanner,
            FloraShellFixture.fromExtra("messages_fscp_banner"),
        )
        assertEquals(
            FloraShellFixture.MessagesFolders,
            FloraShellFixture.fromExtra("messages_folders"),
        )
        assertEquals(FloraShellFixture.MessagesEmpty, FloraShellFixture.fromExtra("messages_empty"))
        assertEquals(
            FloraShellFixture.MessagesLoading,
            FloraShellFixture.fromExtra("messages_loading"),
        )
        assertEquals(
            FloraShellFixture.MessagesError,
            FloraShellFixture.fromExtra("messages_error"),
        )
        assertEquals(
            FloraShellFixture.MessagesThread,
            FloraShellFixture.fromExtra("messages_thread"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadKeyboard,
            FloraShellFixture.fromExtra("messages_thread_keyboard"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadMoreMenu,
            FloraShellFixture.fromExtra("messages_thread_more_menu"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadBubbleMenu,
            FloraShellFixture.fromExtra("messages_thread_bubble_menu"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadReport,
            FloraShellFixture.fromExtra("messages_thread_report"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadMembers,
            FloraShellFixture.fromExtra("messages_thread_members"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadSafety,
            FloraShellFixture.fromExtra("messages_thread_safety"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadSafetyVerified,
            FloraShellFixture.fromExtra("messages_thread_safety_verified"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadIdentityWarning,
            FloraShellFixture.fromExtra("messages_thread_identity_warning"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadUnlock,
            FloraShellFixture.fromExtra("messages_thread_unlock"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadVoice,
            FloraShellFixture.fromExtra("messages_thread_voice"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadEmoji,
            FloraShellFixture.fromExtra("messages_thread_emoji"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadReply,
            FloraShellFixture.fromExtra("messages_thread_reply"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadPhoto,
            FloraShellFixture.fromExtra("messages_thread_photo"),
        )
        assertEquals(
            FloraShellFixture.MessagesThreadStates,
            FloraShellFixture.fromExtra("messages_thread_states"),
        )
        assertEquals(FloraShellFixture.None, FloraShellFixture.fromExtra("feed_compose_unknown"))
    }

    @Test
    fun `theme extra selects theme and defaults to dark`() {
        assertEquals(FloraThemeId.DARK, floraShellThemeFromExtra(null))
        assertEquals(FloraThemeId.DARK, floraShellThemeFromExtra(""))
        assertEquals(FloraThemeId.DARK, floraShellThemeFromExtra("unknown"))
        assertEquals(FloraThemeId.DARK, floraShellThemeFromExtra("dark"))
        assertEquals(FloraThemeId.LIGHT, floraShellThemeFromExtra("light"))
        assertEquals(FloraThemeId.FLORA, floraShellThemeFromExtra("flora"))
    }

    @Test
    fun `theme override resolves only when the debug extra is present`() {
        assertNull(floraShellThemeOverride(null))
        assertNull(floraShellThemeOverride(floraShellDebugExtra("light", debugBuild = false)))
        assertEquals(FloraThemeId.DARK, floraShellThemeOverride(""))
        assertEquals(FloraThemeId.LIGHT, floraShellThemeOverride("light"))
    }

    @Test
    fun `release builds ignore debug-only shell extras`() {
        assertNull(floraShellDebugExtra("feed", debugBuild = false))
        assertEquals("feed", floraShellDebugExtra("feed", debugBuild = true))
        val routeValue = floraShellDebugExtra("feed", debugBuild = false)
        val fixtureValue = floraShellDebugExtra("feed", debugBuild = false)
        val themeValue = floraShellDebugExtra("light", debugBuild = false)
        val deeplinkValue = floraShellDebugExtra("flora://messages", debugBuild = false)
        assertNull(floraShellRouteFromExtra(routeValue))
        assertEquals(FloraShellFixture.None, FloraShellFixture.fromExtra(fixtureValue))
        assertEquals(FloraThemeId.DARK, floraShellThemeFromExtra(themeValue))
        assertNull(floraShellDeepLinkRaw(intentData = null, extra = deeplinkValue))
    }

    @Test
    fun `native shell entry link is not a screen route`() {
        assertTrue(isNativeShellDeepLink("flora://native-shell"))
        assertTrue(isNativeShellDeepLink("flora://native-shell?x=1"))
        assertTrue(isNativeShellDeepLink("flora://native-shell/feed"))
        assertFalse(isNativeShellDeepLink("flora://feed"))
        assertFalse(isNativeShellDeepLink("flora://native-shell-other"))
        assertFalse(isNativeShellDeepLink(null))
        assertNull(floraShellDeepLinkRoute("flora://native-shell"))
        assertNull(floraShellDeepLinkRoute(null))
    }

    @Test
    fun `screen deep links parse through the shared validator`() {
        val uuid = "01900000-0000-7000-8000-0000000000aa"
        assertEquals(
            FloraRoute(FloraSurface.MESSAGES_THREAD, mapOf("conversationUuid" to uuid)),
            floraShellDeepLinkRoute("flora://messages/$uuid"),
        )
        assertEquals(
            FloraRoute(FloraSurface.SETTINGS_FEED),
            floraShellDeepLinkRoute("flora://settings?section=feed"),
        )
        assertEquals(
            FloraRoute(FloraSurface.NOT_FOUND),
            floraShellDeepLinkRoute("flora://unknown"),
        )
        assertEquals(
            FloraDeepLinks.parse("flora://profile/alice"),
            floraShellDeepLinkRoute("flora://profile/alice"),
        )
    }
}
