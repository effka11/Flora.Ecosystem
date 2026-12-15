package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `community_settings` surface to
 * `apps/mobile/app/community-settings/[slug].tsx` (access-denied branch) and the
 * root stack title in `apps/mobile/app/_layout.tsx`. The Expo screen has no
 * locale split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellCommunitySettingsStringsTest {

    private val expected = mapOf(
        "flora_shell_community_settings_bar_title" to "Настройки сообщества",
        "flora_shell_community_settings_access_denied" to
            "Нет доступа к настройкам этого сообщества.",
        "flora_shell_community_settings_back" to "Назад",
    )

    @Test
    fun `default locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values/strings.xml"))
    }

    @Test
    fun `russian locale carries the verbatim source strings`() {
        assertStrings(File("src/debug/res/values-ru/strings.xml"))
    }

    @Test
    fun `community settings keys are unique in both catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val file = File("src/debug/res/$locale/strings.xml")
            assertTrue(
                "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
                file.isFile,
            )
            val keys = Regex("<string name=\"([^\"]+)\">")
                .findAll(file.readText())
                .map { it.groupValues[1] }
                .toList()
            for (name in expected.keys) {
                assertEquals(
                    "$name must be declared once in ${file.path}",
                    1,
                    keys.count { it == name },
                )
            }
        }
    }

    @Test
    fun `both locales carry identical community settings text`() {
        val default = stringValues(File("src/debug/res/values/strings.xml"))
        val russian = stringValues(File("src/debug/res/values-ru/strings.xml"))
        assertEquals(expected, default)
        assertEquals(default, russian)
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

    private fun stringValues(file: File): Map<String, String> {
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()
        return expected.keys.associateWith { name ->
            val match = Regex(
                "<string name=\"$name\">(.*?)</string>",
                RegexOption.DOT_MATCHES_ALL,
            ).find(text)
            assertTrue("$name is missing in ${file.path}", match != null)
            match!!.groupValues[1].replace("\\'", "'")
        }
    }
}
