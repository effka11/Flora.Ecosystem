package social.flora.mobile.shell.chrome

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the Wave 182 chrome strings to the Expo reference. Both resource
 * catalogs carry the same verbatim Russian text (`values` and `values-ru`) —
 * the debug shell convention for surfaces without a locale split.
 */
class FloraChromeStringsTest {

    private val expected = mapOf(
        "flora_shell_header_menu" to "Меню",
        "flora_shell_header_search" to "Поиск",
        "flora_shell_header_search_clear" to "Очистить и закрыть поиск",
        "flora_shell_messages_search_placeholder" to "Поиск чатов и сообщений",
        "flora_shell_feed_create" to "Создать пост",
        "flora_shell_music_create" to "Добавить трек",
        "flora_shell_messages_create" to "Создать папку или группу",
        "flora_shell_drawer_people" to "Люди",
        "flora_shell_drawer_communities" to "Сообщества",
        "flora_shell_drawer_settings" to "Настройки",
        "flora_shell_drawer_contribute" to "Помощь проекту",
        "flora_shell_drawer_account" to "Настройки аккаунта",
        "flora_shell_drawer_close" to "Закрыть меню",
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
