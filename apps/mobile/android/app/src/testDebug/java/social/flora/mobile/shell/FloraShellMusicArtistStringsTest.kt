package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `music_artist` detail surface to
 * `apps/mobile/app/(tabs)/music/artist/[artistUuid].tsx`: the shared keys live
 * in `strings.xml`, and the wave-187 artist fixture rows live in
 * `strings_wave187_music_artist.xml`. The Expo screen has no locale split, so
 * both resource catalogs carry the same verbatim Russian text.
 */
class FloraShellMusicArtistStringsTest {

    private val existing = mapOf(
        "flora_shell_music_artist_bar_title" to "Исполнитель",
        "flora_shell_music_artist_listen" to "Слушать",
        "flora_shell_music_artist_tracks" to "Треки исполнителя",
        "flora_shell_music_artist_empty" to "Треков пока нет.",
    )

    private val wave187 = mapOf(
        "flora_shell_music_artist_fixture_artist" to "Аврора",
        "flora_shell_music_artist_fixture_track_night" to "Ночной город",
        "flora_shell_music_artist_fixture_track_rain" to "Тихий дождь",
        "flora_shell_music_artist_fixture_track_north" to "Северный свет",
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
    fun `default locale wave catalog carries the new music artist strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave187_music_artist.xml"),
            wave187,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new music artist strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave187_music_artist.xml"),
            wave187,
        )
    }

    @Test
    fun `wave catalog keys are unique and do not collide with other catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            assertTrue("missing ${directory.absolutePath}", directory.isDirectory)
            val waveFile = File(directory, "strings_wave187_music_artist.xml")
            assertTrue("missing ${waveFile.absolutePath}", waveFile.isFile)
            val waveNames = allStringNames(waveFile.readText())
            assertEquals(
                "$locale wave catalog repeats keys",
                waveNames.size,
                waveNames.toSet().size,
            )
            val otherNames = directory.listFiles()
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
