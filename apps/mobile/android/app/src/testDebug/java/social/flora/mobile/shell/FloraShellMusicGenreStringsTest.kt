package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `music_genre` detail surface to
 * `apps/mobile/app/(tabs)/music/genre/[genreId].tsx`: the shared keys live in
 * `strings.xml`, the wave-187 genre flow title, subgenre chips, collection
 * titles and reused music fixture rows live in `strings_wave187_music_genre.xml`
 * and `strings_wave186_music.xml`. The Expo screen has no locale split, so both
 * resource files carry the same verbatim Russian text.
 */
class FloraShellMusicGenreStringsTest {

    private val existing = mapOf(
        "flora_shell_music_genre_bar_title" to "Жанр",
        "flora_shell_music_genre_flow_title" to "Жанр: поток",
        "flora_shell_music_genre_flow_subtitle" to "Рекомендации по жанру",
        "flora_shell_music_genre_subgenres" to "Поджанры",
        "flora_shell_music_genre_empty" to "Треков пока нет.",
    )

    private val wave187 = mapOf(
        "flora_shell_music_genre_flow_title_rock" to "Рок: поток",
        "flora_shell_music_genre_chip_punk" to "Панк",
        "flora_shell_music_genre_chip_metal" to "Метал",
        "flora_shell_music_genre_chip_indie" to "Инди",
        "flora_shell_music_genre_collection_popular" to "Популярное в жанре",
        "flora_shell_music_genre_collection_new" to "Новое",
    )

    private val reusedWave186 = mapOf(
        "flora_shell_music_fixture_genre_rock" to "Рок",
        "flora_shell_music_fixture_track_night_title" to "Ночной город",
        "flora_shell_music_fixture_track_night_artist" to "Аврора",
        "flora_shell_music_fixture_track_rain_title" to "Тихий дождь",
        "flora_shell_music_fixture_track_rain_artist" to "Илья Ветров",
        "flora_shell_music_fixture_track_north_title" to "Северный свет",
        "flora_shell_music_fixture_track_north_artist" to "Мира",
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
    fun `default locale wave catalog carries the new music genre strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave187_music_genre.xml"),
            wave187,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new music genre strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave187_music_genre.xml"),
            wave187,
        )
    }

    @Test
    fun `reused music fixture strings stay verbatim in both locales`() {
        assertStrings(
            File("src/debug/res/values/strings_wave186_music.xml"),
            reusedWave186,
        )
        assertStrings(
            File("src/debug/res/values-ru/strings_wave186_music.xml"),
            reusedWave186,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave187_music_genre.xml")
            val sharedKeys = stringKeys(shared.readText())
            val waveKeys = stringKeys(wave.readText())
            assertTrue(
                "wave catalog $locale redefines shared keys: ${sharedKeys intersect waveKeys}",
                (sharedKeys intersect waveKeys).isEmpty(),
            )
            val waveList = Regex("<string name=\"([^\"]+)\">")
                .findAll(wave.readText())
                .map { it.groupValues[1] }
                .toList()
            assertEquals(
                "wave catalog $locale repeats a key",
                waveList.size,
                waveKeys.size,
            )
        }
    }

    @Test
    fun `wave catalog keys are unique among the surface catalogs`() {
        for (locale in listOf("values", "values-ru")) {
            val directory = File("src/debug/res/$locale")
            val wave = File(directory, "strings_wave187_music_genre.xml")
            val waveKeys = stringKeys(wave.readText())
            val otherKeys = directory.listFiles()
                ?.filter { it.isFile && it.extension == "xml" && it.name != wave.name }
                ?.flatMap { stringKeys(it.readText()) }
                ?.toSet()
                .orEmpty()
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
