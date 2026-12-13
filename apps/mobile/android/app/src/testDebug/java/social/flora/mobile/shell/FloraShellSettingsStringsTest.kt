package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `settings` hub to
 * `apps/mobile/app/(tabs)/settings/index.tsx`. The Expo screen has no locale
 * split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellSettingsStringsTest {

    private val expected = mapOf(
        "flora_shell_settings_bar_title" to "Настройки",
        "flora_shell_settings_account_label" to "Аккаунт",
        "flora_shell_settings_account_description" to
            "Имя, никнейм, почта и параметры профиля.",
        "flora_shell_settings_privacy_label" to "Приватность",
        "flora_shell_settings_privacy_description" to
            "Кто видит профиль, статус и переписки.",
        "flora_shell_settings_security_label" to "Безопасность",
        "flora_shell_settings_security_description" to
            "Пароль, сессии и двухфакторная аутентификация.",
        "flora_shell_settings_notifications_label" to "Уведомления",
        "flora_shell_settings_notifications_description" to
            "Push и оповещения в приложении.",
        "flora_shell_settings_updates_label" to "Обновления",
        "flora_shell_settings_updates_description" to
            "Версия приложения, установка APK и фоновое обновление.",
        "flora_shell_settings_feed_label" to "Лента",
        "flora_shell_settings_feed_description" to
            "Рекомендации, свежесть и скрытые авторы.",
        "flora_shell_settings_customization_label" to "Кастомизация",
        "flora_shell_settings_customization_description" to
            "Тема оформления интерфейса.",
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
