package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `music` surface to
 * `apps/mobile/app/(tabs)/music/index.tsx`,
 * `apps/mobile/components/music/music_sections.tsx` and
 * `components/music/music_track_row.tsx`: the shared keys live in `strings.xml`,
 * the wave-186 swap-row tags, flow card, section titles and fixture rows live in
 * `strings_wave186_music.xml`. The Expo screen has no locale split, so both
 * resource files carry the same verbatim Russian text.
 */
class FloraShellMusicStringsTest {

    private val existing = mapOf(
        "flora_shell_music_bar_title" to "Музыка",
        "flora_shell_music_search_placeholder" to "Поиск по музыке",
        "flora_shell_music_tab_recommendations" to "Рекомендации",
        "flora_shell_music_tab_my" to "Моя музыка",
        "flora_shell_music_empty_tracks" to "Треков пока нет.",
        "flora_shell_music_empty_search" to "Ничего не найдено.",
        "flora_shell_music_create" to "Добавить трек",
    )

    private val wave186 = mapOf(
        "flora_shell_music_search_tag_general" to "Общий поиск",
        "flora_shell_music_search_tag_exact" to "Точный поиск",
        "flora_shell_music_flow_title" to "Мой поток",
        "flora_shell_music_flow_subtitle" to "Бесконечная волна рекомендаций",
        "flora_shell_music_section_genres" to "Жанры",
        "flora_shell_music_section_playlists" to "Плейлисты",
        "flora_shell_music_section_tracks" to "Треки",
        "flora_shell_music_playlist_create" to "Создать",
        "flora_shell_music_fixture_genre_rock" to "Рок",
        "flora_shell_music_fixture_genre_jazz" to "Джаз",
        "flora_shell_music_fixture_playlist_favorites" to "Избранное",
        "flora_shell_music_fixture_playlist_favorites_count" to "1 тр.",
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
    fun `default locale wave catalog carries the new music strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave186_music.xml"),
            wave186,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new music strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave186_music.xml"),
            wave186,
        )
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave186_music.xml")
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
            val wave = File(directory, "strings_wave186_music.xml")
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
