package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `login` surface to
 * `apps/mobile/app/(auth)/login.tsx` and `apps/mobile/components/auth`: the
 * wave-189 login texts live in `strings_wave189_login.xml`. The Expo screen
 * has no locale split, so both resource catalogs carry the same verbatim
 * Russian text.
 */
class FloraShellSignInStringsTest {

    private val wave189 = mapOf(
        "flora_shell_login_email" to "Email",
        "flora_shell_login_password" to "Пароль",
        "flora_shell_login_submit" to "Войти",
        "flora_shell_login_forgot_password" to "Забыли пароль?",
        "flora_shell_login_forgot_password_description" to "Восстановить пароль",
        "flora_shell_login_no_account" to "У меня нет аккаунта",
        "flora_shell_login_create" to "Создать",
        "flora_shell_login_show_password" to "Показать пароль",
        "flora_shell_login_hide_password" to "Скрыть пароль",
        "flora_shell_login_error_rejected" to "Эти учётные данные отклонены.",
        "flora_shell_login_error_unavailable" to
            "Вход недоступен в debug-оболочке. Сессия не создана.",
        "flora_shell_login_error_email_required" to "Введите адрес эл. почты.",
        "flora_shell_login_error_email_invalid" to "Введите корректный адрес эл. почты.",
        "flora_shell_login_error_password_required" to "Введите пароль.",
    )

    @Test
    fun `default locale wave catalog carries the verbatim login strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave189_login.xml"),
            wave189,
        )
    }

    @Test
    fun `russian locale wave catalog carries the verbatim login strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave189_login.xml"),
            wave189,
        )
    }

    @Test
    fun `wave catalog keys are unique and do not collide with other catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            assertTrue("missing ${directory.absolutePath}", directory.isDirectory)
            val waveFile = File(directory, "strings_wave189_login.xml")
            assertTrue("missing ${waveFile.absolutePath}", waveFile.isFile)
            val waveNames = allStringNames(waveFile.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            assertEquals(
                "$locale wave catalog has unexpected keys",
                wave189.keys,
                waveNames.toSet(),
            )
            val otherNames = directory.listFiles()
                ?.filter { it.isFile && it.name.startsWith("strings") && it.name != waveFile.name }
                ?.flatMap { allStringNames(it.readText()) }
                ?.toSet()
                .orEmpty()
            val collisions = otherNames intersect waveNames.toSet()
            assertTrue(
                "wave 189 $locale keys collide with other catalogs: $collisions",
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
