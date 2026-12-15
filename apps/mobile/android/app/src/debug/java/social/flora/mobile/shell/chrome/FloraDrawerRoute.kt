package social.flora.mobile.shell.chrome

import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellScreen

/**
 * Drawer destinations of the source `components/feed_hamburger_menu.tsx`
 * (`MENU_ITEMS`, source order). The plan wording «6 маршрутов» maps to six
 * visible rows: logo, four destinations and the account card.
 */
internal enum class FloraDrawerRoute(val labelRes: Int, val screen: FloraShellScreen) {
    People(R.string.flora_shell_drawer_people, FloraShellScreen.People),
    Communities(R.string.flora_shell_drawer_communities, FloraShellScreen.Communities),
    Settings(R.string.flora_shell_drawer_settings, FloraShellScreen.Settings),
    Contribute(R.string.flora_shell_drawer_contribute, FloraShellScreen.Contribute),
}

/** Source `openAccountSettings`: the account card targets Settings. */
internal val FLORA_DRAWER_ACCOUNT_SCREEN = FloraShellScreen.Settings
