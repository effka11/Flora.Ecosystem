package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `communities` surface to
 * `apps/mobile/app/(tabs)/communities/index.tsx`. The Expo screen has no locale
 * split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellCommunitiesStringsTest {

    private val expected = mapOf(
        "flora_shell_communities_bar_title" to "Сообщества",
        "flora_shell_communities_search_placeholder" to "Поиск по названию или ссылке",
        "flora_shell_communities_tab_recommended" to "Рекомендации",
        "flora_shell_communities_tab_subscriptions" to "Подписки",
        "flora_shell_communities_empty_recommended" to
            "Пока нет рекомендаций. Загляните позже или создайте своё через кнопку «+».",
        "flora_shell_communities_empty_subscriptions" to
            "Пока нет подписок на сообщества. Найдите интересные во вкладке «Рекомендации».",
        "flora_shell_communities_empty_search" to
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
