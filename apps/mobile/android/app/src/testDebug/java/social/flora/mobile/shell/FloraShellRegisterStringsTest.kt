package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `register` surface to the AuthFlow register
 * mode reached through `apps/mobile/app/(auth)/register.tsx`. The shared keys
 * live in `strings.xml`; the wave-190 field-error strings live in
 * `strings_wave190_register.xml`. The Expo screens have no locale split, so
 * both resource catalogs carry the same verbatim Russian text.
 */
class FloraShellRegisterStringsTest {

    private val existing = mapOf(
        "flora_shell_register_bar_title" to "Регистрация",
        "flora_shell_register_email_label" to "Email",
        "flora_shell_register_password_label" to "Пароль",
        "flora_shell_register_confirm_password_label" to "Подтверждение пароля",
        "flora_shell_register_submit" to "Создать аккаунт",
        "flora_shell_register_have_account" to "Уже есть аккаунт",
        "flora_shell_register_sign_in" to "Войти",
        "flora_shell_register_show_password" to "Показать пароль",
        "flora_shell_register_hide_password" to "Скрыть пароль",
        "flora_shell_register_error_password_mismatch" to "Пароли не совпадают",
        "flora_shell_register_error_unavailable" to
            "Регистрация недоступна в debug-оболочке. Аккаунт не создан.",
    )

    private val wave190 = mapOf(
        "flora_shell_register_error_email_required" to "Введите адрес эл. почты.",
        "flora_shell_register_error_email_invalid" to "Введите корректный адрес эл. почты.",
        "flora_shell_register_error_password_required" to "Введите пароль.",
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
    fun `default locale wave catalog carries the verbatim register strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave190_register.xml"),
            wave190,
        )
    }

    @Test
    fun `russian locale wave catalog carries the verbatim register strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave190_register.xml"),
            wave190,
        )
    }

    @Test
    fun `wave catalog keys are unique and do not collide with other catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            assertTrue("missing ${directory.absolutePath}", directory.isDirectory)
            val waveFile = File(directory, "strings_wave190_register.xml")
            assertTrue("missing ${waveFile.absolutePath}", waveFile.isFile)
            val waveNames = allStringNames(waveFile.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            assertEquals(
                "$locale wave catalog has unexpected keys",
                wave190.keys,
                waveNames.toSet(),
            )
            val otherNames = directory.listFiles()
                ?.filter {
                    it.isFile &&
                        it.extension == "xml" &&
                        it.name.startsWith("strings") &&
                        it.name != waveFile.name
                }
                ?.flatMap { allStringNames(it.readText()) }
                ?.toSet()
                .orEmpty()
            val collisions = otherNames intersect waveNames.toSet()
            assertTrue(
                "wave 190 $locale keys collide with other catalogs: $collisions",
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
