package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `community` surface to
 * `apps/mobile/app/(tabs)/communities/[slug].tsx` and
 * `components/communities/community_card_header.tsx`: the shared keys live in
 * `strings.xml`, the wave-184 private badge lives in
 * `strings_wave184_communities.xml`. The Expo screen has no locale split, so
 * both resource files carry the same verbatim Russian text.
 */
class FloraShellCommunityStringsTest {

    private val existing = mapOf(
        "flora_shell_community_name" to "Сообщество",
        "flora_shell_community_members" to "0 участников",
        "flora_shell_community_subscribe" to "Подписаться",
        "flora_shell_community_posts" to "Посты",
        "flora_shell_community_empty" to "Пока нет постов.",
    )

    private val wave184 = mapOf(
        "flora_shell_community_private_badge" to "Закрытое",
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
    fun `default locale wave catalog carries the new community strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave184_communities.xml"),
            wave184,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new community strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave184_communities.xml"),
            wave184,
        )
    }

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
