package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `feed_compose` surface to
 * `apps/mobile/app/(tabs)/feed/compose.tsx`,
 * `components/compose/compose_post_card.tsx` and
 * `components/compose/compose_toolbar.tsx`: the shared keys live in
 * `strings.xml`, and the wave-189 custom header and author fixture strings live
 * in `strings_wave189_feed_compose.xml`. The Expo screen has no locale split,
 * so both resource files carry the same verbatim Russian text.
 */
class FloraShellFeedComposeStringsTest {

    private val expected = mapOf(
        "flora_shell_feed_compose_bar_title" to "Новый пост",
        "flora_shell_feed_compose_mode_profile" to "Профиль",
        "flora_shell_feed_compose_author" to "Вы",
        "flora_shell_feed_compose_body_placeholder" to "За окном пошел дождь...",
        "flora_shell_feed_compose_attach" to "Прикрепить",
        "flora_shell_feed_compose_emoji" to "Эмодзи",
        "flora_shell_feed_compose_save_draft" to "Сохранить черновик",
        "flora_shell_feed_compose_clear" to "Очистить",
        "flora_shell_feed_compose_publish" to "Опубликовать",
        "flora_shell_feed_compose_error_unavailable" to "Не удалось опубликовать",
    )

    private val wave189 = mapOf(
        "flora_shell_feed_compose_back" to "Назад",
        "flora_shell_feed_compose_menu" to "Меню",
        "flora_shell_feed_compose_fixture_handle" to "@username",
    )

    @Test
    fun `default locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values/strings.xml"), expected)
    }

    @Test
    fun `russian locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values-ru/strings.xml"), expected)
    }

    @Test
    fun `default locale wave catalog carries the new feed compose strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave189_feed_compose.xml"),
            wave189,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new feed compose strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave189_feed_compose.xml"),
            wave189,
        )
    }

    @Test
    fun `wave catalog carries exactly the pinned keys in both locales`() {
        for (locale in listOf("values", "values-ru")) {
            val file = File("src/debug/res/$locale/strings_wave189_feed_compose.xml")
            assertTrue(
                "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
                file.isFile,
            )
            assertEquals(
                "wave catalog $locale keys differ from the pinned set",
                wave189.keys,
                stringKeys(file.readText()),
            )
        }
    }

    @Test
    fun `both locale wave catalogs are verbatim identical`() {
        val defaultFile = File("src/debug/res/values/strings_wave189_feed_compose.xml")
        val russianFile = File("src/debug/res/values-ru/strings_wave189_feed_compose.xml")
        assertTrue("missing ${defaultFile.absolutePath}", defaultFile.isFile)
        assertTrue("missing ${russianFile.absolutePath}", russianFile.isFile)
        assertEquals(
            defaultFile.readText().trim(),
            russianFile.readText().trim(),
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave189_feed_compose.xml")
            val sharedKeys = stringKeys(shared.readText())
            val waveKeys = stringKeys(wave.readText())
            assertTrue(
                "wave catalog $locale redefines shared keys: ${sharedKeys intersect waveKeys}",
                (sharedKeys intersect waveKeys).isEmpty(),
            )
            val waveList = Regex("<string name=\"([^\"]+)\">")
                .findAll(wave.readText())
                .map { it.groupValues[1] }
                .toList()
            assertEquals(
                "wave catalog $locale repeats a key",
                waveList.size,
                waveKeys.size,
            )
        }
    }

    @Test
    fun `wave catalog keys are unique among the surface catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            val wave = File(directory, "strings_wave189_feed_compose.xml")
            val waveKeys = stringKeys(wave.readText())
            val otherKeys = directory.listFiles()
                ?.filter { it.isFile && it.extension == "xml" && it.name != wave.name }
                ?.flatMap { stringKeys(it.readText()) }
                ?.toSet()
                .orEmpty()
            assertTrue(
                "wave catalog $locale redefines other keys: ${otherKeys intersect waveKeys}",
                (otherKeys intersect waveKeys).isEmpty(),
            )
        }
    }

    private fun stringKeys(text: String): Set<String> =
        Regex("<string name=\"([^\"]+)\">").findAll(text)
            .map { it.groupValues[1] }
            .toSet()

    private fun resourceValue(raw: String): String {
        val unquoted = if (raw.length >= 2 && raw.startsWith("\"") && raw.endsWith("\"")) {
            raw.substring(1, raw.length - 1)
        } else {
            raw
        }
        return unquoted
            .replace("\\'", "'")
            .replace("\\@", "@")
            .replace("\\\"", "\"")
    }

    private fun assertStrings(file: File, valueMap: Map<String, String>) {
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()
        for ((name, value) in valueMap) {
            val match = Regex(
                "<string name=\"$name\">(.*?)</string>",
                RegexOption.DOT_MATCHES_ALL,
            ).find(text)
            assertTrue("$name is missing in ${file.path}", match != null)
            assertEquals(value, resourceValue(match!!.groupValues[1]))
        }
    }
}
