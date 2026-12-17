package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `settings` hub to
 * `apps/mobile/app/(tabs)/settings/index.tsx`, `components/settings/` and
 * `components/tab_screen_search_header.tsx`: the shared section catalog lives in
 * `strings.xml`, and the wave-189 header actions, account page copy and empty
 * hint live in `strings_wave189_settings.xml`. The Expo screens have no locale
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

    private val wave189 = mapOf(
        "flora_shell_settings_discard" to "Сбросить изменения",
        "flora_shell_settings_save" to "Сохранить настройки",
        "flora_shell_settings_avatar_title" to "Аватар",
        "flora_shell_settings_avatar_change" to "Изменить аватар",
        "flora_shell_settings_avatar_delete" to "Удалить аватар",
        "flora_shell_settings_profile_title" to "Личная информация",
        "flora_shell_settings_profile_name_label" to "Имя",
        "flora_shell_settings_profile_username_label" to "Никнейм",
        "flora_shell_settings_session_title" to "Сессия",
        "flora_shell_settings_session_hint" to
            "Завершить текущую сессию на этом устройстве",
        "flora_shell_settings_session_logout" to "Выйти",
        "flora_shell_settings_session_logout_description" to "Выйти из аккаунта",
        "flora_shell_settings_empty_search" to
            "Ничего не найдено. Измените запрос в поиске.",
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
    fun `default locale wave catalog carries the new settings strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave189_settings.xml"),
            wave189,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new settings strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave189_settings.xml"),
            wave189,
        )
    }

    @Test
    fun `both locale wave catalogs are verbatim identical`() {
        val defaultFile = File("src/debug/res/values/strings_wave189_settings.xml")
        val russianFile = File("src/debug/res/values-ru/strings_wave189_settings.xml")
        assertTrue("missing ${defaultFile.absolutePath}", defaultFile.isFile)
        assertTrue("missing ${russianFile.absolutePath}", russianFile.isFile)
        assertEquals(defaultFile.readText().trim(), russianFile.readText().trim())
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave189_settings.xml")
            val sharedKeys = stringKeys(shared.readText())
            val waveKeys = stringKeys(wave.readText())
            assertTrue(
                "wave catalog $locale redefines shared keys: ${sharedKeys intersect waveKeys}",
                (sharedKeys intersect waveKeys).isEmpty(),
            )
        }
    }

    @Test
    fun `wave catalog keys are unique among the surface catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            val wave = File(directory, "strings_wave189_settings.xml")
            assertTrue("missing ${wave.absolutePath}", wave.isFile)
            val waveNames = allStringNames(wave.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            assertEquals(
                "$locale wave catalog carries every expected key",
                wave189.keys,
                waveNames.toSet(),
            )
            val otherKeys = directory.listFiles()
                ?.filter { it.isFile && it.extension == "xml" && it.name != wave.name }
                ?.flatMap { stringKeys(it.readText()) }
                ?.toSet()
                .orEmpty()
            val waveKeys = waveNames.toSet()
            assertTrue(
                "wave catalog $locale redefines other keys: ${otherKeys intersect waveKeys}",
                (otherKeys intersect waveKeys).isEmpty(),
            )
        }
    }

    private fun stringKeys(text: String): Set<String> =
        Regex("<string name=\"([^\"]+)\">").findAll(text)
            .map { it.groupValues[1] }
            .toSet()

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
