package social.flora.mobile.shell.chrome

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellScreen

/**
 * Pins the drawer destinations to `components/feed_hamburger_menu.tsx`
 * (`MENU_ITEMS` order) and the account card to the Settings target of
 * `openAccountSettings`.
 */
class FloraDrawerRouteTest {

    @Test
    fun `routes keep the source order and destinations`() {
        assertEquals(
            listOf(
                FloraDrawerRoute.People,
                FloraDrawerRoute.Communities,
                FloraDrawerRoute.Settings,
                FloraDrawerRoute.Contribute,
            ),
            FloraDrawerRoute.entries,
        )
        assertEquals(
            listOf(
                FloraShellScreen.People,
                FloraShellScreen.Communities,
                FloraShellScreen.Settings,
                FloraShellScreen.Contribute,
            ),
            FloraDrawerRoute.entries.map { it.screen },
        )
    }

    @Test
    fun `routes carry the source labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_drawer_people,
                R.string.flora_shell_drawer_communities,
                R.string.flora_shell_drawer_settings,
                R.string.flora_shell_drawer_contribute,
            ),
            FloraDrawerRoute.entries.map { it.labelRes },
        )
    }

    @Test
    fun `account card targets settings`() {
        assertEquals(FloraShellScreen.Settings, FLORA_DRAWER_ACCOUNT_SCREEN)
    }
}
