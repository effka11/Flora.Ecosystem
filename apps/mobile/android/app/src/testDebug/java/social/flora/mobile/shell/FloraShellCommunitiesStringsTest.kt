package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `communities` surface to
 * `apps/mobile/app/(tabs)/communities/index.tsx`: the shared keys live in
 * `strings.xml`, the wave-184 search tags, fixture names, plural forms and
 * leave label live in `strings_wave184_communities.xml`. The Expo screen has no
 * locale split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellCommunitiesStringsTest {

    private val existing = mapOf(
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

    private val wave184 = mapOf(
        "flora_shell_communities_search_tag_general" to "Общий поиск",
        "flora_shell_communities_search_tag_exact" to "Точный поиск",
        "flora_shell_communities_fixture_tishina" to "Тишина",
        "flora_shell_communities_fixture_voskhod" to "Восход",
        "flora_shell_communities_fixture_sad" to "Сад",
        "flora_shell_communities_members_one" to "участник",
        "flora_shell_communities_members_few" to "участника",
        "flora_shell_communities_members_many" to "участников",
        "flora_shell_communities_leave" to "Отписаться",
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
    fun `default locale wave catalog carries the new communities strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave184_communities.xml"),
            wave184,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new communities strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave184_communities.xml"),
            wave184,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave184_communities.xml")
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
