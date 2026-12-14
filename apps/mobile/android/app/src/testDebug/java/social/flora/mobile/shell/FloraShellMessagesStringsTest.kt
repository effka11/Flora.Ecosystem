package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `messages` surface to
 * `apps/mobile/app/(tabs)/messages/index.tsx`. The Expo screen has no locale
 * split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellMessagesStringsTest {

    private val expected = mapOf(
        "flora_shell_messages_search" to "Поиск чатов и сообщений",
        "flora_shell_messages_sort" to "Последние",
        "flora_shell_messages_empty" to "Пока нет переписок. Найдите человека во вкладке «Люди».",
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
