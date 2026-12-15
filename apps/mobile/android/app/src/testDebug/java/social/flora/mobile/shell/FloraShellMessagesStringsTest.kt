package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `messages` surface to
 * `apps/mobile/app/(tabs)/messages/index.tsx`: the shared keys live in
 * `strings.xml`, the wave-185 search tags, empty texts, folder labels and
 * fixture rows live in `strings_wave185_messages.xml`. The Expo screen has no
 * locale split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellMessagesStringsTest {

    private val existing = mapOf(
        "flora_shell_messages_bar_title" to "Сообщения",
        "flora_shell_messages_search" to "Поиск чатов и сообщений",
        "flora_shell_messages_search_placeholder" to "Поиск чатов и сообщений",
        "flora_shell_messages_create" to "Создать папку или группу",
        "flora_shell_messages_sort" to "Последние",
        "flora_shell_messages_empty" to "Пока нет переписок. Найдите человека во вкладке «Люди».",
    )

    private val wave185 = mapOf(
        "flora_shell_messages_search_tag_general" to "Общий поиск",
        "flora_shell_messages_search_tag_exact" to "Точный поиск",
        "flora_shell_messages_empty_archive" to "Пока нет переписок в архиве.",
        "flora_shell_messages_empty_folder" to
            "В этой папке пока нет чатов. Добавьте их при создании папки.",
        "flora_shell_messages_empty_search" to "Ничего не найдено. Измените запрос в поиске.",
        "flora_shell_messages_folder_all" to "Все",
        "flora_shell_messages_folder_archive" to "Архив",
        "flora_shell_messages_fixture_aurora_name" to "Аврора",
        "flora_shell_messages_fixture_aurora_preview" to "Вы: До встречи!",
        "flora_shell_messages_fixture_vetrov_name" to "Илья Ветров",
        "flora_shell_messages_fixture_vetrov_preview" to
            "Собрал плейлист для вечерней прогулки.",
        "flora_shell_messages_fixture_mira_name" to "Мира",
        "flora_shell_messages_fixture_mira_preview" to
            "Новый пост в сообществе «Тишина».",
        "flora_shell_messages_fixture_lev_name" to "Лев",
        "flora_shell_messages_fixture_lev_preview" to
            "Вы: Проверяю новую ленту на нативном shell.",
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
    fun `default locale wave catalog carries the new messages strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave185_messages.xml"),
            wave185,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new messages strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave185_messages.xml"),
            wave185,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave185_messages.xml")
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
