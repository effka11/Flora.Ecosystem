package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `messages_thread` surface: the shared empty
 * and composer keys in `strings.xml`, and the wave-186 header, fixture and
 * composer-action keys in `strings_wave186_messages_thread.xml`. The Expo
 * screen has no locale split, so both resource catalogs carry the same verbatim
 * Russian text.
 */
class FloraShellMessagesThreadStringsTest {

    private val existing = mapOf(
        "flora_shell_messages_thread_bar_title" to "Пользователь",
        "flora_shell_messages_thread_empty" to "Напишите первое сообщение",
        "flora_shell_messages_thread_composer" to "Сообщение",
    )

    private val wave186 = mapOf(
        "flora_shell_messages_thread_peer" to "Аврора",
        "flora_shell_messages_thread_online" to "В сети",
        "flora_shell_messages_thread_back" to "Назад к списку чатов",
        "flora_shell_messages_thread_more" to "Меню чата",
        "flora_shell_messages_thread_fixture_incoming" to "Привет! Как дела?",
        "flora_shell_messages_thread_fixture_reply" to "Всё хорошо, спасибо!",
        "flora_shell_messages_thread_fixture_playlist" to
            "Собрал плейлист для вечерней прогулки.",
        "flora_shell_messages_thread_fixture_bye" to "До встречи!",
        "flora_shell_messages_thread_fixture_time" to "12:04",
        "flora_shell_messages_thread_compose_emoji" to "Стикеры и эмодзи",
        "flora_shell_messages_thread_compose_add" to "Прикрепить фото",
        "flora_shell_messages_thread_compose_send" to "Отправить",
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
    fun `default locale wave catalog carries the new thread strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave186_messages_thread.xml"),
            wave186,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new thread strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave186_messages_thread.xml"),
            wave186,
        )
    }

    @Test
    fun `wave catalog keys are unique and do not collide with other catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val dir = File("src/debug/res/$locale")
            assertTrue("missing ${dir.absolutePath}", dir.isDirectory)
            val waveFile = File(dir, "strings_wave186_messages_thread.xml")
            assertTrue("missing ${waveFile.absolutePath}", waveFile.isFile)
            val waveNames = allStringNames(waveFile.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            val otherNames = dir.listFiles()
                ?.filter { it.isFile && it.name.startsWith("strings") && it.name != waveFile.name }
                ?.flatMap { allStringNames(it.readText()) }
                ?.toSet()
                .orEmpty()
            val collisions = otherNames intersect waveNames.toSet()
            assertTrue(
                "wave 186 $locale keys collide with other catalogs: $collisions",
                collisions.isEmpty(),
            )
        }
    }

    private fun allStringNames(text: String): List<String> =
        Regex("<string name=\"([^\"]+)\">").findAll(text)
            .map { it.groupValues[1] }
            .toList()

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
