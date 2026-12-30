package social.flora.navigation

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraDeepLinksTest {

    private fun assertRoute(
        raw: String,
        surface: FloraSurface,
        params: Map<String, String> = emptyMap(),
    ) {
        val route = FloraDeepLinks.parse(raw)
        assertEquals("surface for $raw", surface, route.surface)
        assertEquals("params for $raw", params, route.params)
    }

    private fun assertNotFound(raw: String?) {
        val route = FloraDeepLinks.parse(raw)
        assertEquals("expected not_found for $raw", FloraSurface.NOT_FOUND, route.surface)
        assertTrue("not_found must not carry params: $raw", route.params.isEmpty())
    }

    @Test
    fun `custom scheme maps every screen path`() {
        assertRoute("flora://login", FloraSurface.LOGIN)
        assertRoute("flora://register", FloraSurface.REGISTER)
        assertRoute("flora://complete-profile", FloraSurface.COMPLETE_PROFILE)
        assertRoute("flora://feed", FloraSurface.FEED)
        assertRoute("flora://feed/compose", FloraSurface.FEED_COMPOSE)
        assertRoute("flora://compose", FloraSurface.FEED_COMPOSE)
        assertRoute("flora://communities", FloraSurface.COMMUNITIES)
        assertRoute(
            "flora://communities/Flora-Team",
            FloraSurface.COMMUNITY,
            mapOf("slug" to "flora-team"),
        )
        assertRoute(
            "flora://community-settings/My_Group",
            FloraSurface.COMMUNITY_SETTINGS,
            mapOf("slug" to "my_group"),
        )
        assertRoute("flora://messages", FloraSurface.MESSAGES)
        assertRoute(
            "flora://messages/01900000-0000-7000-8000-0000000000AA",
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        assertRoute("flora://music", FloraSurface.MUSIC)
        assertRoute(
            "flora://music/genre/rock",
            FloraSurface.MUSIC_GENRE,
            mapOf("genreId" to "rock"),
        )
        assertRoute(
            "flora://music/genre/rock/lofi",
            FloraSurface.MUSIC_SUBGENRE,
            mapOf("genreId" to "rock", "subgenreId" to "lofi"),
        )
        assertRoute(
            "flora://music/artist/0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c",
            FloraSurface.MUSIC_ARTIST,
            mapOf("artistUuid" to "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c"),
        )
        assertRoute(
            "flora://music/playlist/uploaded-personal",
            FloraSurface.MUSIC_PLAYLIST,
            mapOf("playlistId" to "uploaded-personal"),
        )
        assertRoute("flora://notifications", FloraSurface.NOTIFICATIONS)
        assertRoute("flora://people", FloraSurface.PEOPLE)
        assertRoute("flora://profile", FloraSurface.PROFILE)
        assertRoute(
            "flora://profile/Alice",
            FloraSurface.PROFILE_USERNAME,
            mapOf("username" to "alice"),
        )
        assertRoute("flora://contribute", FloraSurface.CONTRIBUTE)
        assertRoute("flora://settings", FloraSurface.SETTINGS)
        assertRoute("flora://settings/account", FloraSurface.SETTINGS_ACCOUNT)
        assertRoute("flora://settings/customization", FloraSurface.SETTINGS_CUSTOMIZATION)
        assertRoute("flora://settings/feed", FloraSurface.SETTINGS_FEED)
        assertRoute("flora://settings/notifications", FloraSurface.SETTINGS_NOTIFICATIONS)
        assertRoute("flora://settings/privacy", FloraSurface.SETTINGS_PRIVACY)
        assertRoute("flora://settings/security", FloraSurface.SETTINGS_SECURITY)
        assertRoute("flora://settings/updates", FloraSurface.SETTINGS_UPDATES)
        assertRoute("flora://upgrade-required", FloraSurface.UPGRADE_REQUIRED)
    }

    @Test
    fun `dev scheme and empty authority are accepted`() {
        assertRoute(
            "flora-dev://messages/01900000-0000-7000-8000-0000000000aa",
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        assertRoute(
            "flora:///messages/01900000-0000-7000-8000-0000000000aa",
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        assertRoute("flora-dev://settings?section=feed", FloraSurface.SETTINGS_FEED)
    }

    @Test
    fun `release callers can reject the dev scheme`() {
        assertEquals(
            FloraSurface.NOT_FOUND,
            FloraDeepLinks.parse("flora-dev://notifications", allowDevScheme = false).surface,
        )
        assertEquals(
            FloraSurface.NOTIFICATIONS,
            FloraDeepLinks.parse("flora://notifications", allowDevScheme = false).surface,
        )
    }

    @Test
    fun `settings section query maps onto the split settings surfaces`() {
        val sections = mapOf(
            "account" to FloraSurface.SETTINGS_ACCOUNT,
            "customization" to FloraSurface.SETTINGS_CUSTOMIZATION,
            "feed" to FloraSurface.SETTINGS_FEED,
            "notifications" to FloraSurface.SETTINGS_NOTIFICATIONS,
            "privacy" to FloraSurface.SETTINGS_PRIVACY,
            "security" to FloraSurface.SETTINGS_SECURITY,
            "updates" to FloraSurface.SETTINGS_UPDATES,
        )
        for ((section, surface) in sections) {
            assertRoute("flora://settings?section=$section", surface)
        }
        assertRoute("flora://settings?", FloraSurface.SETTINGS)
        assertNotFound("flora://settings?section=unknown")
        assertNotFound("flora://settings?section=account&tab=1")
        assertNotFound("flora://settings?tab=account")
        assertNotFound("flora://settings?section=")
    }

    @Test
    fun `https app links accept profile and post only`() {
        assertRoute(
            "https://flora.social/profile/Alice",
            FloraSurface.PROFILE_USERNAME,
            mapOf("username" to "alice"),
        )
        assertRoute("https://flora.social/profile", FloraSurface.PROFILE)
        assertRoute(
            "https://flora.social/post/01900000-0000-7000-8000-0000000000AA",
            FloraSurface.FEED,
            mapOf("postUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        assertNotFound("https://flora.social/post/not-a-uuid")
        assertNotFound("https://flora.social/messages/01900000-0000-7000-8000-0000000000aa")
        assertNotFound("http://flora.social/profile/alice")
        assertNotFound("https://evil.example/profile/alice")
        assertNotFound("https://flora.social:443/profile/alice")
        assertNotFound("https://user@flora.social/profile/alice")
        assertNotFound("https://flora.social/profile/ab")
        assertNotFound("https://flora.social/profile/alice/extra")
        assertNotFound("https://flora.social/profile/alice?x=1")
    }

    @Test
    fun `foreign and malformed schemes are rejected`() {
        assertNotFound(null)
        assertNotFound("")
        assertNotFound("not a url")
        assertNotFound("evil://messages")
        assertNotFound("Flora://messages")
        assertNotFound("FLORA://notifications")
        assertNotFound("flora:/messages")
        assertNotFound("flora://")
        assertNotFound("flora://evil.example/messages")
        assertNotFound("flora://user@messages")
        assertNotFound("flora://messages:8080")
        assertNotFound("flora://user:pass@notifications")
    }

    @Test
    fun `path hardening rejects traversal encoding and noise`() {
        assertNotFound("flora://messages/../notifications")
        assertNotFound("flora://messages/./notifications")
        assertNotFound("flora://messages/%2e%2e/notifications")
        assertNotFound("flora://messages/01900000-0000-7000-8000-0000000000aa%2Fextra")
        assertNotFound("flora://messages\\notifications")
        assertNotFound("flora://messages/01900000-0000-7000-8000-0000000000aa#section")
        assertNotFound("flora://messages/01900000-0000-7000-8000-0000000000aa?sender=1")
        assertNotFound("flora://notifications/")
        assertNotFound("flora://messages/")
        assertNotFound("flora://feed//compose")
        assertNotFound("flora://feed/compose/extra")
        assertNotFound("flora://\tlogin")
        assertNotFound("flora://messages/01900000-0000-7000-8000-0000000000aa\n")
        assertNotFound("flora://messages/" + "a".repeat(512))
    }

    @Test
    fun `parameter validation rejects malformed values`() {
        assertNotFound("flora://messages/not-a-uuid")
        assertNotFound("flora://messages/01900000-0000-7000")
        assertNotFound("flora://messages/01900000-0000-7000-8000-0000000000a")
        assertNotFound("flora://music/artist/not-a-uuid")
        assertNotFound("flora://music/playlist/bad/id")
        assertNotFound("flora://music/playlist/${"p".repeat(65)}")
        assertNotFound("flora://music/genre/rock!")
        assertNotFound("flora://music/genre/rock/lofi/extra")
        assertNotFound("flora://profile/ab")
        assertNotFound("flora://profile/alice-1")
        assertNotFound("flora://profile/${"a".repeat(51)}")
        assertNotFound("flora://profile/@@alice")
        assertNotFound("flora://communities/bad.slug")
        assertNotFound("flora://communities/" + "a".repeat(101))
        assertNotFound("flora://community-settings/")
        assertNotFound("flora://unknown")
        assertNotFound("flora://index")
        assertNotFound("flora://feed/unknown")
    }

    @Test
    fun `unknown paths and the root entry resolve to not_found`() {
        assertNotFound("flora://")
        assertNotFound("flora:///")
        assertNotFound("flora://+not-found")
        assertNotFound("https://flora.social/")
    }
}
