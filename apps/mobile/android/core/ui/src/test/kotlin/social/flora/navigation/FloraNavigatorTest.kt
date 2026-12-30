package social.flora.navigation

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ui.FloraTab

class FloraNavigatorTest {

    @Test
    fun `initial route is the feed tab root`() {
        val nav = FloraNavController()
        assertEquals(FloraRoute.FEED, nav.currentRoute)
        assertEquals(FloraRoute.FEED, nav.route.value)
        assertEquals(FloraTab.FEED, nav.selectedTab)
        assertFalse(nav.canGoBack)
    }

    @Test
    fun `nested navigation keeps one stack per tab and back pops`() {
        val nav = FloraNavController()
        val artist = FloraRoute(
            FloraSurface.MUSIC_ARTIST,
            mapOf("artistUuid" to "0190b1a0-8d3f-7a4b-8c5d-7b6c1f2a3b4c"),
        )
        nav.navigate(FloraRoute(FloraSurface.MUSIC_GENRE, mapOf("genreId" to "rock")))
        assertEquals(FloraTab.MUSIC, nav.selectedTab)
        nav.navigate(artist)
        assertEquals(artist, nav.currentRoute)
        assertTrue(nav.canGoBack)

        assertTrue(nav.back())
        assertEquals(FloraSurface.MUSIC_GENRE, nav.currentRoute.surface)
        assertTrue(nav.back())
        assertEquals(FloraRoute(FloraSurface.MUSIC), nav.currentRoute)
        assertTrue(nav.back())
        assertEquals(FloraRoute.FEED, nav.currentRoute)
        assertFalse(nav.canGoBack)
    }

    @Test
    fun `selecting a tab restores its stack and reselecting pops to root`() {
        val nav = FloraNavController()
        val thread = FloraRoute(
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        nav.navigate(FloraRoute(FloraSurface.MESSAGES))
        nav.navigate(thread)
        assertEquals(thread, nav.currentRoute)

        assertTrue(nav.selectTab(FloraTab.FEED))
        assertEquals(FloraRoute.FEED, nav.currentRoute)

        assertTrue(nav.selectTab(FloraTab.MESSAGES))
        assertEquals(thread, nav.currentRoute)
        assertEquals(FloraTab.MESSAGES, nav.selectedTab)

        assertTrue(nav.selectTab(FloraTab.MESSAGES))
        assertEquals(FloraRoute(FloraSurface.MESSAGES), nav.currentRoute)
        assertFalse(nav.selectTab(FloraTab.MESSAGES))
    }

    @Test
    fun `tab root pushed first gets its root underneath`() {
        val nav = FloraNavController()
        val thread = FloraRoute(
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        nav.navigate(thread)
        assertEquals(thread, nav.currentRoute)
        assertEquals(FloraTab.MESSAGES, nav.selectedTab)
        assertTrue(nav.back())
        assertEquals(FloraRoute(FloraSurface.MESSAGES), nav.currentRoute)
        assertTrue(nav.back())
        assertEquals(FloraRoute.FEED, nav.currentRoute)
    }

    @Test
    fun `drawer stacks return to the active tab on back`() {
        val nav = FloraNavController()
        nav.selectTab(FloraTab.PROFILE)
        nav.navigate(FloraRoute(FloraSurface.SETTINGS))
        assertEquals(FloraTab.PROFILE, nav.selectedTab)
        nav.navigate(FloraRoute(FloraSurface.SETTINGS_ACCOUNT))
        assertEquals(FloraTab.PROFILE, nav.selectedTab)
        assertTrue(nav.back())
        assertEquals(FloraRoute(FloraSurface.SETTINGS), nav.currentRoute)
        assertTrue(nav.back())
        assertEquals(FloraRoute(FloraSurface.PROFILE), nav.currentRoute)
        assertEquals(FloraTab.PROFILE, nav.selectedTab)
    }

    @Test
    fun `replace swaps the top route without growing the stack`() {
        val nav = FloraNavController()
        nav.navigate(FloraRoute(FloraSurface.LOGIN))
        nav.navigate(FloraRoute(FloraSurface.REGISTER), replace = true)
        assertEquals(FloraRoute(FloraSurface.REGISTER), nav.currentRoute)
        assertTrue(nav.back())
        assertEquals(FloraRoute.FEED, nav.currentRoute)
    }

    @Test
    fun `save and restore round trip stacks and params`() {
        val nav = FloraNavController()
        val thread = FloraRoute(
            FloraSurface.MESSAGES_THREAD,
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
        )
        val community = FloraRoute(
            FloraSurface.COMMUNITY,
            mapOf("slug" to "flora-community"),
        )
        nav.navigate(FloraRoute(FloraSurface.MESSAGES))
        nav.navigate(thread)
        nav.selectTab(FloraTab.FEED)
        nav.navigate(community)
        nav.navigate(
            FloraRoute(
                FloraSurface.COMMUNITY_SETTINGS,
                mapOf("slug" to "flora-community"),
            ),
        )
        val saved = nav.save()
        assertTrue(saved.keys.all { it.startsWith("nav.") })

        val restored = FloraNavController()
        restored.restore(saved)
        assertEquals(nav.currentRoute, restored.currentRoute)
        assertEquals(nav.selectedTab, restored.selectedTab)
        assertTrue(restored.back())
        assertEquals(community, restored.currentRoute)
        assertTrue(restored.back())
        assertEquals(FloraRoute.FEED, restored.currentRoute)
        assertTrue(restored.selectTab(FloraTab.MESSAGES))
        assertEquals(thread, restored.currentRoute)
        assertEquals(
            mapOf("conversationUuid" to "01900000-0000-7000-8000-0000000000aa"),
            restored.currentRoute.params,
        )
    }

    @Test
    fun `restore ignores malformed snapshots`() {
        val nav = FloraNavController()
        nav.navigate(FloraRoute(FloraSurface.PROFILE_USERNAME, mapOf("username" to "alice")))
        val before = nav.currentRoute
        nav.restore(emptyMap())
        assertEquals(before, nav.currentRoute)
        nav.restore(mapOf("nav.version" to "9", "nav.stack.count" to "1"))
        assertEquals(before, nav.currentRoute)
        nav.restore(
            mapOf(
                "nav.version" to "1",
                "nav.stack.count" to "1",
                "nav.stack.0.key" to "feed",
                "nav.stack.0.count" to "2",
                "nav.stack.0.0.surface" to "unknown_surface",
                "nav.stack.0.0.params" to "",
                "nav.stack.0.1.surface" to "feed",
                "nav.stack.0.1.params" to "",
                "nav.activeStack" to "missing",
                "nav.activeTab" to "nope",
            ),
        )
        // Only the valid feed route survives.
        assertEquals(FloraRoute.FEED, nav.currentRoute)
        assertTrue(nav.restoreTruncatedForTest())
    }

    @Test
    fun `reset starts a fresh stack at the route`() {
        val nav = FloraNavController()
        nav.navigate(FloraRoute(FloraSurface.MUSIC))
        nav.navigate(FloraRoute(FloraSurface.MUSIC_GENRE, mapOf("genreId" to "rock")))
        nav.reset(FloraRoute(FloraSurface.UPGRADE_REQUIRED))
        assertEquals(FloraRoute.UPGRADE_REQUIRED, nav.currentRoute)
        assertTrue(nav.back())
        assertEquals(FloraRoute.FEED, nav.currentRoute)
    }
}

private fun FloraNavController.restoreTruncatedForTest(): Boolean = !canGoBack
