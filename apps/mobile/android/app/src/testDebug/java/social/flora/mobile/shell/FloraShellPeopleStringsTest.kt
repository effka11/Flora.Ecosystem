package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `people` surface to
 * `apps/mobile/app/(tabs)/people.tsx`. The Expo screen has no locale split, so
 * both resource files carry the same verbatim Russian text.
 */
class FloraShellPeopleStringsTest {

    private val expected = mapOf(
        "flora_shell_people_bar_title" to "Люди",
        "flora_shell_people_search_placeholder" to "Поиск по имени или нику",
        "flora_shell_people_tab_recommended" to "Рекомендации",
        "flora_shell_people_tab_friends" to "Друзья",
        "flora_shell_people_tab_followers" to "Подписчики",
        "flora_shell_people_tab_following" to "Подписки",
        "flora_shell_people_empty_recommended" to
            "Пока нет рекомендаций. Загляните позже или найдите людей через поиск.",
        "flora_shell_people_empty_friends" to "Пока нет друзей.",
        "flora_shell_people_empty_followers" to "Пока нет подписчиков.",
        "flora_shell_people_empty_following" to "Пока нет подписок.",
        "flora_shell_people_empty_search" to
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
