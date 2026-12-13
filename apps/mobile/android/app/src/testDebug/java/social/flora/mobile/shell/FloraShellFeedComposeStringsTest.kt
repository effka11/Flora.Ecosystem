package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `feed_compose` surface to
 * `apps/mobile/app/(tabs)/feed/compose.tsx`,
 * `components/compose/compose_post_card.tsx` and
 * `components/compose/compose_toolbar.tsx`. The Expo screen has no locale
 * split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellFeedComposeStringsTest {

    private val expected = mapOf(
        "flora_shell_feed_compose_bar_title" to "Новый пост",
        "flora_shell_feed_compose_mode_profile" to "Профиль",
        "flora_shell_feed_compose_author" to "Вы",
        "flora_shell_feed_compose_body_placeholder" to "За окном пошел дождь...",
        "flora_shell_feed_compose_attach" to "Прикрепить",
        "flora_shell_feed_compose_emoji" to "Эмодзи",
        "flora_shell_feed_compose_save_draft" to "Сохранить черновик",
        "flora_shell_feed_compose_clear" to "Очистить",
        "flora_shell_feed_compose_publish" to "Опубликовать",
        "flora_shell_feed_compose_error_unavailable" to "Не удалось опубликовать",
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
