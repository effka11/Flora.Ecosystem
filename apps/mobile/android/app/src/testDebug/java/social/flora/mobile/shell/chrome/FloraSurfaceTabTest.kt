package social.flora.mobile.shell.chrome

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellScreen

/**
 * Pins the five bottom tab surfaces to
 * `apps/mobile/components/tabbar/tab_bar_nav_icons.tsx` order and to the
 * existing surface bar titles; every secondary screen has no tab.
 */
class FloraSurfaceTabTest {

    @Test
    fun `tabs keep the source order`() {
        assertEquals(
            listOf(
                FloraSurfaceTab.Feed,
                FloraSurfaceTab.Music,
                FloraSurfaceTab.Messages,
                FloraSurfaceTab.Notifications,
                FloraSurfaceTab.Profile,
            ),
            FloraSurfaceTab.entries,
        )
    }

    @Test
    fun `labels reuse the surface bar titles`() {
        assertEquals(
            listOf(
                R.string.flora_shell_feed_bar_title,
                R.string.flora_shell_music_bar_title,
                R.string.flora_shell_messages_bar_title,
                R.string.flora_shell_notifications_bar_title,
                R.string.flora_shell_profile_bar_title,
            ),
            FloraSurfaceTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `every tab screen maps back to its tab`() {
        for (tab in FloraSurfaceTab.entries) {
            assertEquals(tab, tab.screen.surfaceTabOrNull())
        }
    }

    @Test
    fun `secondary screens have no surface tab`() {
        assertNull(FloraShellScreen.Welcome.surfaceTabOrNull())
        assertNull(FloraShellScreen.Settings.surfaceTabOrNull())
        assertNull(FloraShellScreen.MessagesThread.surfaceTabOrNull())
        assertNull(FloraShellScreen.Tabs.surfaceTabOrNull())
        assertNull(FloraShellScreen.FeedCompose.surfaceTabOrNull())
        assertNull(FloraShellScreen.People.surfaceTabOrNull())
    }
}
