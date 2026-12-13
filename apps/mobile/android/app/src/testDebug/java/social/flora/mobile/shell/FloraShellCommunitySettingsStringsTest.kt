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
