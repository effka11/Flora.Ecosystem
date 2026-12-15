package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `profile` (own profile) surface to
 * `apps/mobile/app/(tabs)/profile/index.tsx` and
 * `components/profile/profile_card_header.tsx`; the new Wave 184 strings live
 * in the per-wave catalog. The Expo screen has no locale split, so both
 * resource files carry the same verbatim Russian text.
 */
class FloraShellProfileStringsTest {

    private val expected = mapOf(
        "flora_shell_profile_bar_title" to "Профиль",
        "flora_shell_profile_stats" to "0 подписчиков · 0 подписок",
        "flora_shell_profile_edit" to "Редактировать профиль",
        "flora_shell_profile_empty" to "Пока нет постов.",
    )

    private val waveExpected = mapOf(
        "flora_shell_profile_details" to "Подробнее о профиле",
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
    fun `default locale carries the verbatim wave 184 strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave184_profile.xml"),
            waveExpected,
        )
    }

    @Test
    fun `russian locale carries the verbatim wave 184 strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave184_profile.xml"),
            waveExpected,
        )
    }

    private fun assertStrings(file: File, strings: Map<String, String>) {
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()
        for ((name, value) in strings) {
            val match = Regex(
                "<string name=\"$name\">(.*?)</string>",
                RegexOption.DOT_MATCHES_ALL,
            ).find(text)
            assertTrue("$name is missing in ${file.path}", match != null)
            assertEquals(value, match!!.groupValues[1].replace("\\'", "'"))
        }
    }
}
