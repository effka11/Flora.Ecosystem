package social.flora.mobile.shell.chrome

import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellScreen

/**
 * The five bottom tab-bar surfaces of the source
 * (`apps/mobile/components/tabbar/tab_bar_nav_icons.tsx` order: feed, music,
 * messages, notifications, profile). Labels reuse the existing surface bar
 * titles so the tab bar speaks the same words as the header.
 */
internal enum class FloraSurfaceTab(val labelRes: Int, val screen: FloraShellScreen) {
    Feed(R.string.flora_shell_feed_bar_title, FloraShellScreen.Feed),
    Music(R.string.flora_shell_music_bar_title, FloraShellScreen.Music),
    Messages(R.string.flora_shell_messages_bar_title, FloraShellScreen.Messages),
    Notifications(R.string.flora_shell_notifications_bar_title, FloraShellScreen.Notifications),
    Profile(R.string.flora_shell_profile_bar_title, FloraShellScreen.Profile),
}

/** The tab of [this] screen, or `null` for every secondary/auth screen. */
internal fun FloraShellScreen.surfaceTabOrNull(): FloraSurfaceTab? = when (this) {
    FloraShellScreen.Feed -> FloraSurfaceTab.Feed
    FloraShellScreen.Music -> FloraSurfaceTab.Music
    FloraShellScreen.Messages -> FloraSurfaceTab.Messages
    FloraShellScreen.Notifications -> FloraSurfaceTab.Notifications
    FloraShellScreen.Profile -> FloraSurfaceTab.Profile
    else -> null
}
