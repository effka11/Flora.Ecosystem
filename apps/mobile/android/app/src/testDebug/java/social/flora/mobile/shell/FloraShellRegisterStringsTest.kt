package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `register` surface to the AuthFlow register
 * mode reached through `apps/mobile/app/(auth)/register.tsx`. The Expo screen
 * has no locale split, so both resource files carry the same verbatim Russian
 * text.
 */
class FloraShellRegisterStringsTest {

    private val expected = mapOf(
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
