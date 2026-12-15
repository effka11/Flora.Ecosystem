package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `notifications` surface fixture, the pure category/search logic of
 * `apps/mobile/app/(tabs)/notifications/index.tsx` and
 * `components/notifications/notification_category_picker.tsx` (the four
 * fixture rows, the `emptyMessage(activeTab, hasSearch)` precedence, category
 * filtering, search-wins filtering and the box test tags).
 */
class FloraShellNotificationsScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_notifications_fixture_like to "Аврора лайкнула ваш пост",
        R.string.flora_shell_notifications_fixture_follow to "Илья Ветров подписался на вас",
        R.string.flora_shell_notifications_fixture_reply to "Мира ответила на ваш комментарий",
        R.string.flora_shell_notifications_fixture_developer to
            "Flora: доступно обновление приложения",
    )

    private fun visible(
        category: FloraNotificationsCategory,
        query: String,
    ): List<FloraNotificationItem> = notificationsVisibleItems(
        category = category,
        allItems = notificationsFixture,
        searchQuery = query,
        textOf = { textRes -> fixtureTexts.getValue(textRes) },
    )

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

    @Test
    fun `notifications fixture keeps the four source-like rows`() {
        assertEquals(
            listOf("like", "follow", "reply", "developer"),
            notificationsFixture.map { it.type.sourceType },
        )
        assertEquals(
            listOf(
                R.string.flora_shell_notifications_fixture_like,
                R.string.flora_shell_notifications_fixture_follow,
                R.string.flora_shell_notifications_fixture_reply,
                R.string.flora_shell_notifications_fixture_developer,
            ),
            notificationsFixture.map { it.textRes },
        )
        assertEquals(
            listOf(
                R.string.flora_shell_notifications_time_like,
                R.string.flora_shell_notifications_time_follow,
                R.string.flora_shell_notifications_time_reply,
                R.string.flora_shell_notifications_time_developer,
            ),
            notificationsFixture.map { it.timeRes },
        )
        assertEquals(
            listOf(true, false, false, false),
            notificationsFixture.map { it.unread },
        )
    }

    @Test
    fun `fixture texts match the source-like Russian rows`() {
        assertEquals(
            listOf(
                "Аврора лайкнула ваш пост",
                "Илья Ветров подписался на вас",
                "Мира ответила на ваш комментарий",
                "Flora: доступно обновление приложения",
            ),
            notificationsFixture.map { fixtureTexts.getValue(it.textRes) },
        )
    }

    @Test
    fun `notification types map to the source category filters`() {
        assertEquals(
            FloraNotificationsCategory.Social,
            notificationsCategoryForType(FloraNotificationType.Like),
        )
        assertEquals(
            FloraNotificationsCategory.Social,
            notificationsCategoryForType(FloraNotificationType.Follow),
        )
        assertEquals(
            FloraNotificationsCategory.Social,
            notificationsCategoryForType(FloraNotificationType.Reply),
        )
        assertEquals(
            FloraNotificationsCategory.Developer,
            notificationsCategoryForType(FloraNotificationType.Developer),
        )
    }

    @Test
    fun `blank search lists the fixture filtered by category`() {
        assertEquals(4, notificationsFixture.size)
        assertEquals(
            notificationsFixture,
            visible(FloraNotificationsCategory.All, ""),
        )
        assertEquals(
            listOf(
                R.string.flora_shell_notifications_fixture_like,
                R.string.flora_shell_notifications_fixture_follow,
                R.string.flora_shell_notifications_fixture_reply,
            ),
            visible(FloraNotificationsCategory.Social, "   ").map { it.textRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_notifications_fixture_developer),
            visible(FloraNotificationsCategory.Developer, "").map { it.textRes },
        )
    }

    @Test
    fun `non empty search searches the whole fixture union and ignores category`() {
        assertEquals(
            listOf(R.string.flora_shell_notifications_fixture_like),
            visible(FloraNotificationsCategory.Developer, "АВРОРА").map { it.textRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_notifications_fixture_developer),
            visible(FloraNotificationsCategory.Social, "FLORA").map { it.textRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_notifications_fixture_follow),
            visible(FloraNotificationsCategory.All, "илья ветров").map { it.textRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_notifications_fixture_reply),
            visible(FloraNotificationsCategory.Developer, "комментарий").map { it.textRes },
        )
    }

    @Test
    fun `search matches the displayed text only`() {
        assertTrue(visible(FloraNotificationsCategory.All, "вчера").isEmpty())
        assertTrue(visible(FloraNotificationsCategory.All, "назад").isEmpty())
        assertEquals(
            listOf(R.string.flora_shell_notifications_fixture_like),
            visible(FloraNotificationsCategory.All, "лайкнула").map { it.textRes },
        )
    }

    @Test
    fun `search without matches yields the search empty hint`() {
        assertTrue(visible(FloraNotificationsCategory.All, "затмение").isEmpty())
        assertEquals(
            R.string.flora_shell_notifications_empty_search,
            notificationsEmptyMessageRes(FloraNotificationsCategory.All, hasSearch = true),
        )
    }

    @Test
    fun `notifications boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellNotificationsTags.SEARCH)
        assertEquals("empty", FloraShellNotificationsTags.EMPTY)
    }
}
