package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the visible strings of the `music_subgenre` detail surface to
 * `apps/mobile/app/(tabs)/music/genre/[genreId]/[subgenreId].tsx`: the shared
 * keys live in `strings.xml`, the wave-188 flow title, collection titles and
 * fourth fixture row live in `strings_wave188_music_subgenre.xml`, and the
 * reused store rows and detail header live in `strings_wave186_music.xml` and
 * `strings_wave187_music_detail.xml`. The Expo screen has no locale split, so
 * both resource files carry the same verbatim Russian text.
 */
class FloraShellMusicSubgenreStringsTest {

    private val existing = mapOf(
        "flora_shell_music_subgenre_bar_title" to "Поджанр",
        "flora_shell_music_subgenre_flow_title" to "Поджанр: поток",
        "flora_shell_music_subgenre_flow_subtitle" to "Рекомендации по поджанру",
        "flora_shell_music_subgenre_empty" to "Треков пока нет.",
    )

    private val wave188 = mapOf(
        "flora_shell_music_subgenre_flow_title_punk" to "Панк: поток",
        "flora_shell_music_subgenre_collection_popular" to "Популярное в поджанре",
        "flora_shell_music_subgenre_collection_new" to "Новое",
        "flora_shell_music_subgenre_fixture_track_morning_title" to "Утренний свет",
        "flora_shell_music_subgenre_fixture_track_morning_artist" to "Лев",
    )

    private val reusedWave186 = mapOf(
        "flora_shell_music_fixture_track_night_title" to "Ночной город",
        "flora_shell_music_fixture_track_night_artist" to "Аврора",
        "flora_shell_music_fixture_track_rain_title" to "Тихий дождь",
        "flora_shell_music_fixture_track_rain_artist" to "Илья Ветров",
        "flora_shell_music_fixture_track_north_title" to "Северный свет",
        "flora_shell_music_fixture_track_north_artist" to "Мира",
    )

    private val reusedWave187Header = mapOf(
        "flora_shell_music_detail_subgenre_title" to "Панк",
        "flora_shell_music_detail_subgenre_subtitle" to "Рок",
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
    fun `default locale wave catalog carries the new music subgenre strings`() {
        assertStrings(
            File("src/debug/res/values/strings_wave188_music_subgenre.xml"),
            wave188,
        )
    }

    @Test
    fun `russian locale wave catalog carries the new music subgenre strings`() {
        assertStrings(
            File("src/debug/res/values-ru/strings_wave188_music_subgenre.xml"),
            wave188,
        )
    }

    @Test
    fun `wave catalog carries exactly the pinned keys in both locales`() {
        for (locale in listOf("values", "values-ru")) {
            val file = File("src/debug/res/$locale/strings_wave188_music_subgenre.xml")
            assertTrue(
                "missing ${file.absolutePath} (user.dir=${System.getProperty("user.dir")})",
                file.isFile,
            )
            assertEquals(
                "wave catalog $locale keys differ from the pinned set",
                wave188.keys,
                stringKeys(file.readText()),
            )
        }
    }

    @Test
    fun `reused music fixture strings stay verbatim in both locales`() {
        for (locale in listOf("values", "values-ru")) {
            assertStrings(
                File("src/debug/res/$locale/strings_wave186_music.xml"),
                reusedWave186,
            )
        }
    }

    @Test
    fun `reused music detail header strings stay verbatim in both locales`() {
        for (locale in listOf("values", "values-ru")) {
            assertStrings(
                File("src/debug/res/$locale/strings_wave187_music_detail.xml"),
                reusedWave187Header,
            )
        }
    }

    @Test
    fun `wave catalog does not redefine shared keys`() {
        for (locale in listOf("values", "values-ru")) {
            val shared = File("src/debug/res/$locale/strings.xml")
            val wave = File("src/debug/res/$locale/strings_wave188_music_subgenre.xml")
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
            val wave = File(directory, "strings_wave188_music_subgenre.xml")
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
