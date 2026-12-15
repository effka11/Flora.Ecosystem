package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `notifications` surface to
 * `apps/mobile/app/(tabs)/notifications/index.tsx`,
 * `components/notifications/notification_category_picker.tsx` and
 * `components/notifications/notification_row.tsx`: the shared keys live in
 * `strings.xml`, the wave-185 search tags, clear action and fixture texts live
 * in `strings_wave185_notifications.xml`. The Expo screen has no locale split,
 * so both resource files carry the same verbatim Russian text.
 */
class FloraShellNotificationsStringsTest {

    private val existing = mapOf(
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

    private val wave185 = mapOf(
        "flora_shell_notifications_search_tag_general" to "Общий поиск",
        "flora_shell_notifications_search_tag_exact" to "Точный поиск",
        "flora_shell_notifications_clear" to "Очистить",
        "flora_shell_notifications_fixture_like" to "Аврора лайкнула ваш пост",
        "flora_shell_notifications_fixture_follow" to "Илья Ветров подписался на вас",
        "flora_shell_notifications_fixture_reply" to "Мира ответила на ваш комментарий",
        "flora_shell_notifications_fixture_developer" to
            "Flora: доступно обновление приложения",
        "flora_shell_notifications_time_like" to "5 мин назад",
        "flora_shell_notifications_time_follow" to "2 ч назад",
        "flora_shell_notifications_time_reply" to "вчера",
        "flora_shell_notifications_time_developer" to "3 д назад",
    )

    @Test
    fun `default locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values/strings.xml"), existing)
    }

    @Test
    fun `russian locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values-ru/strings.xml"), existing)
    }

    @Test
    fun `default locale wave catalog carries the new notifications strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave185_notifications.xml"),
            wave185,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new notifications strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave185_notifications.xml"),
            wave185,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave185_notifications.xml")
            val sharedKeys = stringKeys(shared.readText())
            val waveKeys = stringKeys(wave.readText())
            assertTrue(
                "wave catalog $locale redefines shared keys: ${sharedKeys intersect waveKeys}",
                (sharedKeys intersect waveKeys).isEmpty(),
            )
        }
    }

    private fun stringKeys(text: String): Set<String> =
        Regex("<string name=\"([^\"]+)\">").findAll(text)
            .map { it.groupValues[1] }
            .toSet()

    private fun assertStrings(file: File, expected: Map<String, String>) {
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
