package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `people` surface to
 * `apps/mobile/app/(tabs)/people.tsx`: the shared keys live in `strings.xml`,
 * the wave-185 search tags, fixture rows and follow labels live in
 * `strings_wave185_people.xml`. The Expo screen has no locale split, so both
 * resource files carry the same verbatim Russian text.
 */
class FloraShellPeopleStringsTest {

    private val existing = mapOf(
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

    private val wave185 = mapOf(
        "flora_shell_people_search_tag_general" to "Общий поиск",
        "flora_shell_people_search_tag_exact" to "Точный поиск",
        "flora_shell_people_fixture_aurora" to "Аврора",
        "flora_shell_people_fixture_vetrov" to "Илья Ветров",
        "flora_shell_people_fixture_mira" to "Мира",
        "flora_shell_people_fixture_lev" to "Лев",
        "flora_shell_people_username_aurora" to "aurora",
        "flora_shell_people_username_vetrov" to "vetrov",
        "flora_shell_people_username_mira" to "mira",
        "flora_shell_people_username_lev" to "lev",
        "flora_shell_people_followers_many" to "подписчиков",
        "flora_shell_people_follow" to "Подписаться",
        "flora_shell_people_unfollow" to "Отписаться",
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
    fun `default locale wave catalog carries the new people strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave185_people.xml"),
            wave185,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new people strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave185_people.xml"),
            wave185,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave185_people.xml")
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
