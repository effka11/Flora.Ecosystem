package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `upgrade_required` surface to
 * `apps/mobile/app/upgrade-required.tsx`, `apps/mobile/lib/store_links.ts` and
 * its stack header title in `apps/mobile/app/_layout.tsx`: the shared keys live
 * in `strings.xml` in both locales. The Expo screen has no locale split, so the
 * default and Russian catalogs carry the same verbatim Russian text, and the
 * header title stays `Обновление`.
 */
class FloraShellUpgradeRequiredStringsTest {

    private val expected = mapOf(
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

    @Test
    fun `both locales carry the same upgrade required strings`() {
        val defaultText = File("src/debug/res/values/strings.xml").readText()
        val russianText = File("src/debug/res/values-ru/strings.xml").readText()
        for (name in expected.keys) {
            assertEquals(
                stringValue(defaultText, name),
                stringValue(russianText, name),
            )
        }
    }

    @Test
    fun `upgrade required keys are unique across both locale catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            assertTrue("missing ${directory.absolutePath}", directory.isDirectory)
            val files = directory.listFiles()
                ?.filter { it.isFile && it.name.startsWith("strings") && it.name.endsWith(".xml") }
                .orEmpty()
            assertTrue("no string catalogs in ${directory.absolutePath}", files.isNotEmpty())
            for (name in expected.keys) {
                val occurrences = files.sumOf { file ->
                    Regex("<string name=\"$name\">").findAll(file.readText()).count()
                }
                assertEquals("$name defined $occurrences times in $locale", 1, occurrences)
            }
        }
    }

    private fun assertStrings(file: File) {
        assertTrue(
            "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            file.isFile,
        )
        val text = file.readText()
        for ((name, value) in expected) {
            assertEquals("$name in ${file.path}", value, stringValue(text, name))
        }
    }

    private fun stringValue(text: String, name: String): String {
        val match = Regex(
            "<string name=\"$name\">(.*?)</string>",
            RegexOption.DOT_MATCHES_ALL,
        ).find(text)
        assertTrue("$name is missing", match != null)
        return match!!.groupValues[1].replace("\\'", "'")
    }
}
