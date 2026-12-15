package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `music_playlist` detail surface: the shared
 * keys in `strings.xml`, the reused wave-186 playlist/track fixture keys and
 * the wave-187 hero subtitle format. The Expo screen has no locale split, so
 * both resource catalogs carry the same verbatim Russian text.
 */
class FloraShellMusicPlaylistStringsTest {

    private val existing = mapOf(
        "flora_shell_music_playlist_bar_title" to "Плейлист",
        "flora_shell_music_playlist_listen" to "Слушать",
        "flora_shell_music_playlist_tracks" to "Треки",
        "flora_shell_music_playlist_empty" to "Треков пока нет.",
    )

    private val reusedWave186 = mapOf(
        "flora_shell_music_fixture_playlist_favorites" to "Избранное",
        "flora_shell_music_fixture_track_night_title" to "Ночной город",
        "flora_shell_music_fixture_track_night_artist" to "Аврора",
    )

    private val wave187 = mapOf(
        "flora_shell_music_playlist_hero_subtitle" to "%1\$d треков",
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
    fun `default locale keeps the reused wave 186 fixture strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave186_music.xml"),
            reusedWave186,
        )
    }

    @Test
    fun `russian locale keeps the reused wave 186 fixture strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave186_music.xml"),
            reusedWave186,
        )
    }

    @Test
    fun `default locale wave catalog carries the new playlist strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave187_music_playlist.xml"),
            wave187,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new playlist strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave187_music_playlist.xml"),
            wave187,
        )
    }

    @Test
    fun `wave catalog keys are unique and do not collide with other catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val dir = File("src/debug/res/$locale")
            assertTrue("missing ${dir.absolutePath}", dir.isDirectory)
            val waveFile = File(dir, "strings_wave187_music_playlist.xml")
            assertTrue("missing ${waveFile.absolutePath}", waveFile.isFile)
            val waveNames = allStringNames(waveFile.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            val otherNames = dir.listFiles()
                ?.filter { it.isFile && it.name.startsWith("strings") && it.name != waveFile.name }
                ?.flatMap { allStringNames(it.readText()) }
                ?.toSet()
                .orEmpty()
            val collisions = otherNames intersect waveNames.toSet()
            assertTrue(
                "wave 187 $locale keys collide with other catalogs: $collisions",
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
