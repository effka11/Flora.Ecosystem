package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `music_playlist` detail surface to
 * `apps/mobile/app/(tabs)/music/playlist/[playlistId].tsx`. The Expo screen has
 * no locale split, so both resource files carry the same verbatim Russian text.
 */
class FloraShellMusicPlaylistStringsTest {

    private val expected = mapOf(
        "flora_shell_music_playlist_bar_title" to "Плейлист",
        "flora_shell_music_playlist_listen" to "Слушать",
        "flora_shell_music_playlist_tracks" to "Треки",
        "flora_shell_music_playlist_empty" to "Треков пока нет.",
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
