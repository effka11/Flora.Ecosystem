package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `complete_profile` surface to
 * `apps/mobile/app/(auth)/complete-profile.tsx`. The Expo screen has no locale
 * split, so both resource files carry the same verbatim Russian text and no
 * wave catalog is created for this surface.
 */
class FloraShellCompleteProfileStringsTest {

    private val expected = mapOf(
        "flora_shell_complete_profile_bar_title" to "Профиль",
        "flora_shell_complete_profile_name_placeholder" to "Имя",
        "flora_shell_complete_profile_username_placeholder" to "Никнейм",
        "flora_shell_complete_profile_submit" to "Продолжить",
        "flora_shell_complete_profile_back" to "Назад к аутентификации",
        "flora_shell_complete_profile_error_name_required" to "Введите имя",
        "flora_shell_complete_profile_error_username_required" to "Введите никнейм",
        "flora_shell_complete_profile_error_username_invalid" to
            "Никнейм: строчная латиница, цифры и _, от 3 до 50 символов",
        "flora_shell_complete_profile_error_save" to "Не удалось сохранить профиль",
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
    fun `complete profile keys appear once per locale and match the expected set`() {
        for (path in listOf(
            "src/debug/res/values/strings.xml",
            "src/debug/res/values-ru/strings.xml",
        )) {
            val file = File(path)
            assertTrue(
                "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
                file.isFile,
            )
            val names = allStringNames(file.readText())
            for (name in expected.keys) {
                assertEquals("$name repeats in ${file.path}", 1, names.count { it == name })
            }
            assertEquals(
                "${file.path} complete_profile key set changed",
                expected.keys,
                names.filter { it.startsWith("flora_shell_complete_profile_") }.toSet(),
            )
        }
    }

    @Test
    fun `no wave catalog declares a complete profile key`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            assertTrue("missing ${directory.absolutePath}", directory.isDirectory)
            val waveNames = directory.listFiles()
                ?.filter {
                    it.isFile && it.name.startsWith("strings_wave") && it.name.endsWith(".xml")
                }
                ?.flatMap { allStringNames(it.readText()) }
                ?.toSet()
                .orEmpty()
            val collisions = expected.keys intersect waveNames
            assertTrue(
                "wave catalogs in $locale collide with complete_profile keys: $collisions",
                collisions.isEmpty(),
            )
        }
    }

    private fun allStringNames(text: String): List<String> =
        Regex("<string name=\"([^\"]+)\">").findAll(text)
            .map { it.groupValues[1] }
            .toList()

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
