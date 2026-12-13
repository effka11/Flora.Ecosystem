package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `notifications` surface to
 * `apps/mobile/app/(tabs)/notifications/index.tsx` and
 * `components/notifications/notification_category_picker.tsx`. The Expo screen
 * has no locale split, so both resource files carry the same verbatim Russian
 * text.
 */
class FloraShellNotificationsStringsTest {

    private val expected = mapOf(
        "flora_shell_notifications_bar_title" to "Уведомления",
        "flora_shell_notifications_search_placeholder" to "Поиск по уведомлениям",
        "flora_shell_notifications_tab_all" to "Все",
        "flora_shell_notifications_tab_social" to "Социальные",
        "flora_shell_notifications_tab_developer" to "От разработчика",
        "flora_shell_notifications_empty_all" to
            "Пока нет уведомлений. Здесь появятся лайки, комментарии и другие события.",
        "flora_shell_notifications_empty_social" to
            "Пока нет социальных уведомлений. Подпишитесь на людей во вкладке «Люди».",
        "flora_shell_notifications_empty_developer" to
            "Пока нет уведомлений от разработчика. Здесь будут новости и обновления Flora.",
        "flora_shell_notifications_empty_search" to
            "Ничего не найдено. Измените запрос в поиске.",
    )

    @Test
    fun `default locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values/strings.xml"))
    }

    @Test
    fun `russian locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values-ru/strings.xml"))
    }

    private fun assertStrings(file: File) {
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()
        for ((name, value) in expected) {
            val match = Regex(
                "<string name=\"$name\">(.*?)</string>",
                RegexOption.DOT_MATCHES_ALL,
            ).find(text)
            assertTrue("$name is missing in ${file.path}", match != null)
            assertEquals(value, match!!.groupValues[1].replace("\\'", "'"))
        }
    }
}
