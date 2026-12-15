package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `contribute` surface to
 * `apps/mobile/app/(tabs)/contribute.tsx`: the shared keys live in
 * `strings.xml`, the wave-186 action accessibility label lives in
 * `strings_wave186_contribute.xml`. The Expo screen has no locale split, so both
 * resource files carry the same verbatim Russian text.
 */
class FloraShellContributeStringsTest {

    private val existing = mapOf(
        "flora_shell_contribute_bar_title" to "Помощь проекту",
        "flora_shell_contribute_tab_development" to "Разработка",
        "flora_shell_contribute_tab_donations" to "Пожертвования",
        "flora_shell_contribute_development_lead" to
            "Код Flora открытый. Можно просто посмотреть, как всё устроено.",
        "flora_shell_contribute_development_note" to
            "Можно написать про ошибку или помочь с разработкой, если захочется.",
        "flora_shell_contribute_development_action" to "Открыть на GitHub",
        "flora_shell_contribute_donations_lead" to
            "Рекламы у нас нет и не будет. Ваши данные мы не продаём.",
        "flora_shell_contribute_donations_note" to
            "Можно поддержать, если захочется, а можно просто пользоваться дальше. " +
            "Flora открыта для всех.",
        "flora_shell_contribute_donations_action" to "Пожертвовать на Boosty",
    )

    private val wave186 = mapOf(
        "flora_shell_contribute_development_action_description" to
            "Открыть репозиторий Flora.Ecosystem на GitHub",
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
    fun `default locale wave catalog carries the new contribute strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave186_contribute.xml"),
            wave186,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new contribute strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave186_contribute.xml"),
            wave186,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave186_contribute.xml")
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
