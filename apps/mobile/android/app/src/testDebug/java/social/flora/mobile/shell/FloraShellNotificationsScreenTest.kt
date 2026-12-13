package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `notifications` surface start state and the pure category/search
 * logic of `apps/mobile/app/(tabs)/notifications/index.tsx`: the debug extra,
 * the three source tabs and the `emptyMessage(activeTab, hasSearch)` precedence.
 */
class FloraShellNotificationsScreenTest {

    @Test
    fun `notifications extra maps to the notifications screen`() {
        assertEquals(
            FloraShellScreen.Notifications,
            floraShellScreenFromExtra("notifications"),
        )
    }

    @Test
    fun `notifications extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Notifications"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("notification"))
        assertEquals(FloraShellScreen.Register, floraShellScreenFromExtra("register"))
    }

    @Test
    fun `category tabs keep the source order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_notifications_tab_all,
                R.string.flora_shell_notifications_tab_social,
                R.string.flora_shell_notifications_tab_developer,
            ),
            FloraNotificationsCategory.entries.map { it.labelRes },
        )
    }

    @Test
    fun `each category shows its own empty message`() {
        assertEquals(
            R.string.flora_shell_notifications_empty_all,
            notificationsEmptyMessageRes(FloraNotificationsCategory.All, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_notifications_empty_social,
            notificationsEmptyMessageRes(FloraNotificationsCategory.Social, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_notifications_empty_developer,
            notificationsEmptyMessageRes(FloraNotificationsCategory.Developer, hasSearch = false),
        )
    }

    @Test
    fun `non empty search wins over every category`() {
        for (category in FloraNotificationsCategory.entries) {
            assertEquals(
                "$category must fall back to the search empty text",
                R.string.flora_shell_notifications_empty_search,
                notificationsEmptyMessageRes(category, hasSearch = true),
            )
        }
    }

    @Test
    fun `blank search keeps the category message`() {
        assertFalse(notificationsHasSearch(""))
        assertFalse(notificationsHasSearch("   "))
        assertTrue(notificationsHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_notifications_empty_social,
            notificationsEmptyMessageRes(
                FloraNotificationsCategory.Social,
                hasSearch = notificationsHasSearch("   "),
            ),
        )
    }
}
