package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.platform.PushDeepLinks

class FloraShellDeepLinkTest {
    private val conversationUuid = "01900000-0000-7000-8000-0000000000aa"

    @Test
    fun `intent data wins over the debug extra fallback`() {
        assertEquals(
            "flora://messages",
            floraShellDeepLinkRaw("flora://messages", "flora://notifications"),
        )
        assertEquals(
            "flora://notifications",
            floraShellDeepLinkRaw(null, "flora://notifications"),
        )
        assertEquals(
            "flora://notifications",
            floraShellDeepLinkRaw("", "flora://notifications"),
        )
        assertNull(floraShellDeepLinkRaw(null, null))
        assertNull(floraShellDeepLinkRaw("", ""))
    }

    @Test
    fun `valid shell links resolve to navigator routes`() {
        assertEquals(
            FloraRoute(
                FloraSurface.MESSAGES_THREAD,
                mapOf("conversationUuid" to conversationUuid),
            ),
            resolveValidShellDeepLink("flora://messages/$conversationUuid"),
        )
        assertEquals(
            FloraRoute(
                FloraSurface.NOTIFICATIONS,
            ),
            resolveValidShellDeepLink("flora-dev://notifications"),
        )
        assertEquals(
            FloraRoute(FloraSurface.SETTINGS_FEED),
            resolveValidShellDeepLink("flora://settings?section=feed"),
        )
        assertEquals(
            FloraRoute(
                FloraSurface.PROFILE_USERNAME,
                mapOf("username" to "alice"),
            ),
            resolveValidShellDeepLink("https://flora.social/profile/Alice"),
        )
        assertEquals(
            FloraRoute(
                FloraSurface.COMMUNITY,
                mapOf("slug" to "flora-team"),
            ),
            resolveValidShellDeepLink("flora://communities/Flora-Team"),
        )
    }

    @Test
    fun `dev scheme is honored only in debug builds`() {
        assertEquals(
            FloraRoute(FloraSurface.NOTIFICATIONS),
            resolveValidShellDeepLink("flora-dev://notifications", debugBuild = true),
        )
        assertNull(resolveValidShellDeepLink("flora-dev://notifications", debugBuild = false))
        assertEquals(
            FloraRoute(FloraSurface.NOTIFICATIONS),
            resolveValidShellDeepLink("flora://notifications", debugBuild = false),
        )
    }

    @Test
    fun `invalid foreign and native-shell links are rejected`() {
        val rejected = listOf(
            null,
            "",
            "flora://native-shell",
            "flora://evil.example/messages",
            "https://evil.example/profile/alice",
            "evil://messages",
            "flora://messages/not-a-uuid",
            "flora://messages/$conversationUuid?x=1",
            "flora://messages/$conversationUuid#frag",
            "flora://messages/../notifications",
            "flora://unknown",
            "not a url",
        )
        for (raw in rejected) {
            assertNull("expected rejection for $raw", resolveValidShellDeepLink(raw))
        }
        assertNull(floraShellDeepLinkRoute("flora://native-shell"))
        assertNull(floraShellDeepLinkRoute(null))
    }

    @Test
    fun `unknown links keep the legacy not_found fallback for the routing helper`() {
        assertEquals(
            FloraRoute(FloraSurface.NOT_FOUND),
            floraShellDeepLinkRoute("flora://unknown"),
        )
        assertEquals(
            FloraRoute(FloraSurface.NOT_FOUND),
            floraShellDeepLinkRoute("https://evil.example/profile/alice"),
        )
    }

    @Test
    fun `push built deep links open the conversation thread and notifications`() {
        val threadLink = PushDeepLinks.messageThread("social.flora.mobile.dev", conversationUuid)
        val threadRoute = resolveValidShellDeepLink(threadLink)
        assertNotNull(threadRoute)
        assertEquals(FloraSurface.MESSAGES_THREAD, threadRoute!!.surface)
        assertEquals(conversationUuid, threadRoute.param("conversationUuid"))

        val notificationRoute = resolveValidShellDeepLink(
            PushDeepLinks.notifications("social.flora.mobile.dev"),
        )
        assertEquals(FloraRoute(FloraSurface.NOTIFICATIONS), notificationRoute)
    }
}
