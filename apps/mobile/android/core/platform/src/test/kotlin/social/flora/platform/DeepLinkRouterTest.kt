package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeepLinkRouterTest {
    private val uuid = "01900000-0000-7000-8000-0000000000aa"

    private fun assertRoute(raw: String, surface: String, params: Map<String, String> = emptyMap()) {
        val route = DeepLinkRouter.resolve(raw)
        assertNotNull("expected route for $raw", route)
        assertEquals("surface for $raw", surface, route!!.surfaceId)
        assertEquals("params for $raw", params, route.params)
    }

    @Test
    fun `custom scheme maps every shell path`() {
        assertRoute("flora://login", "login")
        assertRoute("flora://register", "register")
        assertRoute("flora://complete-profile", "complete_profile")
        assertRoute("flora://feed", "feed")
        assertRoute("flora://feed/compose", "feed_compose")
        assertRoute("flora://compose", "feed_compose")
        assertRoute("flora://communities", "communities")
        assertRoute("flora://communities/Flora-Team", "community", mapOf("slug" to "flora-team"))
        assertRoute(
            "flora://community-settings/My_Group",
            "community_settings",
            mapOf("slug" to "my_group"),
        )
        assertRoute("flora://messages", "messages")
        assertRoute(
            "flora://messages/${uuid.uppercase()}",
            "messages_thread",
            mapOf("conversationUuid" to uuid),
        )
        assertRoute("flora://music", "music")
        assertRoute("flora://music/genre/rock", "music_genre", mapOf("genreId" to "rock"))
        assertRoute(
            "flora://music/genre/rock/lofi",
            "music_subgenre",
            mapOf("genreId" to "rock", "subgenreId" to "lofi"),
        )
        assertRoute(
            "flora://music/artist/0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c",
            "music_artist",
            mapOf("artistUuid" to "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c"),
        )
        assertRoute(
            "flora://music/playlist/uploaded-personal",
            "music_playlist",
            mapOf("playlistId" to "uploaded-personal"),
        )
        assertRoute("flora://notifications", "notifications")
        assertRoute("flora://people", "people")
        assertRoute("flora://profile", "profile")
        assertRoute("flora://profile/Alice", "profile_username", mapOf("username" to "alice"))
        assertRoute("flora://contribute", "contribute")
        assertRoute("flora://settings", "settings")
        assertRoute("flora://settings/account", "settings_account")
        assertRoute("flora://settings/customization", "settings_customization")
        assertRoute("flora://settings/feed", "settings_feed")
        assertRoute("flora://settings/notifications", "settings_notifications")
        assertRoute("flora://settings/privacy", "settings_privacy")
        assertRoute("flora://settings/security", "settings_security")
        assertRoute("flora://settings/updates", "settings_updates")
        assertRoute("flora://upgrade-required", "upgrade_required")
    }

    @Test
    fun `dev scheme empty authority and settings query are accepted`() {
        assertRoute(
            "flora-dev://messages/$uuid",
            "messages_thread",
            mapOf("conversationUuid" to uuid),
        )
        assertRoute(
            "flora:///messages/$uuid",
            "messages_thread",
            mapOf("conversationUuid" to uuid),
        )
        assertRoute("flora-dev://settings?section=feed", "settings_feed")
        assertRoute("flora://settings?", "settings")
        assertNull(DeepLinkRouter.resolve("flora://settings?section=unknown"))
        assertNull(DeepLinkRouter.resolve("flora://settings?section=account&tab=1"))
        assertNull(DeepLinkRouter.resolve("flora://settings?tab=account"))
        assertNull(DeepLinkRouter.resolve("flora://settings?section="))
    }

    @Test
    fun `dev scheme is rejected when allowDevScheme is false`() {
        assertNull(DeepLinkRouter.resolve("flora-dev://messages/$uuid", allowDevScheme = false))
        assertNull(DeepLinkRouter.resolve("flora-dev://settings?section=feed", allowDevScheme = false))
        assertEquals(
            "notifications",
            DeepLinkRouter.resolve("flora://notifications", allowDevScheme = false)?.surfaceId,
        )
    }

    @Test
    fun `https app links accept profile and post only`() {
        assertRoute(
            "https://flora.social/profile/Alice",
            "profile_username",
            mapOf("username" to "alice"),
        )
        assertRoute("https://flora.social/profile", "profile")
        assertRoute(
            "https://flora.social/post/${uuid.uppercase()}",
            "feed",
            mapOf("postUuid" to uuid),
        )
        assertNull(DeepLinkRouter.resolve("https://flora.social/post/not-a-uuid"))
        assertNull(DeepLinkRouter.resolve("https://flora.social/messages/$uuid"))
        assertNull(DeepLinkRouter.resolve("http://flora.social/profile/alice"))
        assertNull(DeepLinkRouter.resolve("https://evil.example/profile/alice"))
        assertNull(DeepLinkRouter.resolve("https://flora.social:443/profile/alice"))
        assertNull(DeepLinkRouter.resolve("https://user@flora.social/profile/alice"))
        assertNull(DeepLinkRouter.resolve("https://flora.social/profile/ab"))
        assertNull(DeepLinkRouter.resolve("https://flora.social/profile/alice/extra"))
        assertNull(DeepLinkRouter.resolve("https://flora.social/profile/alice?x=1"))
        assertNull(DeepLinkRouter.resolve("https://flora.social/"))
    }

    @Test
    fun `foreign malformed and traversal links are rejected`() {
        val rejected = listOf(
            null,
            "",
            "not a url",
            "evil://messages",
            "Flora://messages",
            "FLORA://notifications",
            "flora:/messages",
            "flora://",
            "flora:///",
            "flora://evil.example/messages",
            "flora://user@messages",
            "flora://messages:8080",
            "flora://user:pass@notifications",
            "flora://messages/../notifications",
            "flora://messages/./notifications",
            "flora://messages/%2e%2e/notifications",
            "flora://messages/${uuid}%2Fextra",
            "flora://messages\\notifications",
            "flora://messages/$uuid#section",
            "flora://messages/$uuid?sender=1",
            "flora://notifications/",
            "flora://messages/",
            "flora://feed//compose",
            "flora://feed/compose/extra",
            "flora://\tlogin",
            "flora://messages/$uuid\n",
            "flora://messages/${"a".repeat(512)}",
            "flora://messages/not-a-uuid",
            "flora://messages/01900000-0000-7000",
            "flora://music/artist/not-a-uuid",
            "flora://music/playlist/bad/id",
            "flora://music/playlist/${"p".repeat(65)}",
            "flora://music/genre/rock!",
            "flora://music/genre/rock/lofi/extra",
            "flora://profile/ab",
            "flora://profile/alice-1",
            "flora://profile/${"a".repeat(51)}",
            "flora://profile/@@alice",
            "flora://communities/bad.slug",
            "flora://communities/${"a".repeat(101)}",
            "flora://community-settings/",
            "flora://unknown",
            "flora://index",
        )
        for (raw in rejected) {
            assertNull("expected rejection for $raw", DeepLinkRouter.resolve(raw))
        }
    }

    @Test
    fun `social route builders mirror the RN helpers`() {
        assertEquals(
            DeepLinkRoute("profile_username", mapOf("username" to "Alice")),
            DeepLinkRouter.profileRoute("Alice"),
        )
        assertEquals(
            DeepLinkRoute("profile"),
            DeepLinkRouter.profileRoute("@Me", "me"),
        )
        assertEquals(
            DeepLinkRoute("profile_username", mapOf("username" to "Alice")),
            DeepLinkRouter.profileRoute("  @Alice ", "bob"),
        )
        assertEquals(
            DeepLinkRoute("profile_username", mapOf("username" to "user")),
            DeepLinkRouter.profileRoute("   "),
        )
        assertTrue(DeepLinkRouter.isOwnUsername("@Alice", "alice"))
        assertFalse(DeepLinkRouter.isOwnUsername("alice", null))
        assertFalse(DeepLinkRouter.isOwnUsername("", ""))

        assertEquals(
            DeepLinkRoute("community", mapOf("slug" to "flora-team")),
            DeepLinkRouter.communityRoute(" Flora-Team!"),
        )
        assertEquals(
            DeepLinkRoute("community_settings", mapOf("slug" to "flora_team")),
            DeepLinkRouter.communitySettingsRoute("Flora_Team"),
        )
        assertEquals(
            DeepLinkRoute("feed_compose"),
            DeepLinkRouter.composeRoute(null),
        )
        assertEquals(
            DeepLinkRoute("feed_compose", mapOf("communityUuid" to "c-1")),
            DeepLinkRouter.composeRoute(" c-1 "),
        )
        assertEquals(DeepLinkRoute("messages"), DeepLinkRouter.messagesRoute())
        assertEquals(
            DeepLinkRoute("messages_thread", mapOf("conversationUuid" to uuid)),
            DeepLinkRouter.messagesThreadRoute(uuid.uppercase()),
        )
        assertNull(DeepLinkRouter.messagesThreadRoute("not-a-uuid"))
        assertEquals(DeepLinkRoute("notifications"), DeepLinkRouter.notificationsRoute())
    }

    @Test
    fun `push generated deep links round-trip through the router`() {
        assertEquals("flora", PushDeepLinks.schemeForPackage("social.flora.mobile"))
        assertEquals("flora-dev", PushDeepLinks.schemeForPackage("social.flora.mobile.dev"))
        val link = PushDeepLinks.messageThread("social.flora.mobile", uuid)
        assertEquals("flora://messages/$uuid", link)
        assertEquals(
            DeepLinkRoute("messages_thread", mapOf("conversationUuid" to uuid)),
            DeepLinkRouter.resolve(link),
        )
        val devLink = PushDeepLinks.messageThread("social.flora.mobile.dev", uuid)
        assertEquals("flora-dev://messages/$uuid", devLink)
        assertEquals(
            DeepLinkRoute("messages_thread", mapOf("conversationUuid" to uuid)),
            DeepLinkRouter.resolve(devLink),
        )
        assertEquals(
            DeepLinkRoute("notifications"),
            DeepLinkRouter.resolve(
                PushDeepLinks.notifications("social.flora.mobile.dev"),
            ),
        )
    }
}
