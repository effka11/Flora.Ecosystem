package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `feed` surface to
 * `apps/mobile/app/(tabs)/feed/index.tsx` and
 * `apps/mobile/components/feed/feed_post_list.tsx`. The Expo screen has no
 * locale split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellFeedStringsTest {

    private val expected = mapOf(
        "flora_shell_feed_bar_title" to "Лента",
        "flora_shell_feed_search_placeholder" to "Поиск в ленте",
        "flora_shell_feed_tab_recommendations" to "Рекомендации",
        "flora_shell_feed_tab_subscriptions" to "Подписки",
        "flora_shell_feed_empty_recommendations" to "Лента пуста",
        "flora_shell_feed_empty_subscriptions" to "Пока нет постов в подписках.",
        "flora_shell_feed_empty_search" to "Ничего не найдено",
        "flora_shell_feed_search_tag_general" to "Общий поиск",
        "flora_shell_feed_search_tag_exact" to "Точный поиск",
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
