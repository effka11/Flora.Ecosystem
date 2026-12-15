package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `music_subgenre` detail surface fixtures and helpers: the flow card,
 * collection sections, track rows and empty state of
 * `apps/mobile/app/(tabs)/music/genre/[genreId]/[subgenreId].tsx`,
 * `components/music/music_sections.tsx` and `components/music/music_track_row.tsx`.
 */
class FloraShellMusicSubgenreScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_music_detail_subgenre_title to "Панк",
        R.string.flora_shell_music_detail_subgenre_subtitle to "Рок",
        R.string.flora_shell_music_subgenre_flow_title_punk to "Панк: поток",
        R.string.flora_shell_music_subgenre_flow_subtitle to "Рекомендации по поджанру",
        R.string.flora_shell_music_subgenre_empty to "Треков пока нет.",
        R.string.flora_shell_music_subgenre_collection_popular to "Популярное в поджанре",
        R.string.flora_shell_music_subgenre_collection_new to "Новое",
        R.string.flora_shell_music_fixture_track_night_title to "Ночной город",
        R.string.flora_shell_music_fixture_track_night_artist to "Аврора",
        R.string.flora_shell_music_fixture_track_rain_title to "Тихий дождь",
        R.string.flora_shell_music_fixture_track_rain_artist to "Илья Ветров",
        R.string.flora_shell_music_fixture_track_north_title to "Северный свет",
        R.string.flora_shell_music_fixture_track_north_artist to "Мира",
        R.string.flora_shell_music_subgenre_fixture_track_morning_title to "Утренний свет",
        R.string.flora_shell_music_subgenre_fixture_track_morning_artist to "Лев",
    )

    private fun textOf(res: Int): String = fixtureTexts.getValue(res)

    @Test
    fun `music subgenre extra maps to the music subgenre screen`() {
        assertEquals(
            FloraShellScreen.MusicSubgenre,
            floraShellScreenFromExtra("music_subgenre"),
        )
    }

    @Test
    fun `music subgenre extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Music_Subgenre"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music-subgenre"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music_subgenres"))
        assertEquals(FloraShellScreen.MusicGenre, floraShellScreenFromExtra("music_genre"))
    }

    @Test
    fun `music subgenre boxes carry their layout ids as test tags`() {
        assertEquals("flow", FloraShellMusicSubgenreTags.FLOW)
        assertEquals("empty", FloraShellMusicSubgenreTags.EMPTY)
    }

    @Test
    fun `music subgenre fixture keeps the punk subgenre of the rock genre`() {
        assertEquals(
            R.string.flora_shell_music_detail_subgenre_title,
            musicSubgenreFixtureTitleRes,
        )
        assertEquals("Панк", textOf(musicSubgenreFixtureTitleRes))
        assertEquals(
            R.string.flora_shell_music_detail_subgenre_subtitle,
            musicSubgenreFixtureGenreRes,
        )
        assertEquals("Рок", textOf(musicSubgenreFixtureGenreRes))
    }

    @Test
    fun `music subgenre fixture keeps the flow card texts`() {
        assertEquals(
            R.string.flora_shell_music_subgenre_flow_title_punk,
            musicSubgenreFlowTitleRes,
        )
        assertEquals("Панк: поток", textOf(musicSubgenreFlowTitleRes))
        assertEquals(
            R.string.flora_shell_music_subgenre_flow_subtitle,
            musicSubgenreFlowSubtitleRes,
        )
        assertEquals("Рекомендации по поджанру", textOf(musicSubgenreFlowSubtitleRes))
    }

    @Test
    fun `music subgenre fixture keeps two collections with four source-like tracks`() {
        assertEquals(2, musicSubgenreFixtureCollections.size)
        assertEquals(
            listOf("popular", "new"),
            musicSubgenreFixtureCollections.map { it.id },
        )
        assertEquals(
            listOf("Популярное в поджанре", "Новое"),
            musicSubgenreFixtureCollections.map { textOf(it.titleRes) },
        )
        assertEquals(
            listOf(2, 2),
            musicSubgenreFixtureCollections.map { it.tracks.size },
        )

        val tracks = musicSubgenreFixtureTracks
        assertEquals(4, tracks.size)
        assertEquals(musicSubgenreFixtureCollections.flatMap { it.tracks }, tracks)
        assertEquals(
            listOf("Ночной город", "Тихий дождь", "Северный свет", "Утренний свет"),
            tracks.map { textOf(it.titleRes) },
        )
        assertEquals(
            listOf("Аврора", "Илья Ветров", "Мира", "Лев"),
            tracks.map { textOf(it.artistRes) },
        )
        assertEquals(
            listOf("3:45", "4:01", "2:58", "3:12"),
            tracks.map { musicDurationText(it.durationMs) },
        )
    }

    @Test
    fun `music subgenre empty branch shows the source empty hint when collections are empty`() {
        assertEquals(R.string.flora_shell_music_subgenre_empty, musicSubgenreEmptyMessageRes())
        assertEquals("Треков пока нет.", textOf(musicSubgenreEmptyMessageRes()))
        assertTrue(musicSubgenreShowsEmpty(emptyList()))
        assertFalse(musicSubgenreShowsEmpty(musicSubgenreFixtureCollections))
    }
}
