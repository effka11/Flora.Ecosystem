package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the auxiliary surfaces to the Expo sources they
 * mirror (`apps/mobile/app/+not-found.tsx`, `apps/mobile/app/upgrade-required.tsx`
 * and the root stack title in `apps/mobile/app/_layout.tsx`). Both locales carry
 * the same verbatim text, so the default and Russian copies must match.
 */
class FloraShellAuxiliaryStringsTest {

    private val expected = mapOf(
        "flora_shell_not_found_bar_title" to "Oops!",
        "flora_shell_not_found_title" to "This screen doesn't exist.",
        "flora_shell_not_found_home" to "Go to home screen!",
        "flora_shell_upgrade_bar_title" to "Обновление",
        "flora_shell_upgrade_title" to "Требуется обновление",
        "flora_shell_upgrade_body" to
            "Ваша версия приложения больше не поддерживается. " +
            "Установите последнюю версию Flora из магазина приложений.",
        "flora_shell_upgrade_link" to "Открыть flora.social",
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
