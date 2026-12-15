package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `music_genre` detail surface fixtures and helpers: the flow card,
 * subgenre chips, collection sections and track rows of
 * `apps/mobile/app/(tabs)/music/genre/[genreId].tsx`,
 * `components/music/music_sections.tsx` and `components/music/music_track_row.tsx`.
 */
class FloraShellMusicGenreScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_music_fixture_genre_rock to "Рок",
        R.string.flora_shell_music_genre_flow_title_rock to "Рок: поток",
        R.string.flora_shell_music_genre_flow_subtitle to "Рекомендации по жанру",
        R.string.flora_shell_music_genre_chip_punk to "Панк",
        R.string.flora_shell_music_genre_chip_metal to "Метал",
        R.string.flora_shell_music_genre_chip_indie to "Инди",
        R.string.flora_shell_music_genre_collection_popular to "Популярное в жанре",
        R.string.flora_shell_music_genre_collection_new to "Новое",
        R.string.flora_shell_music_genre_empty to "Треков пока нет.",
        R.string.flora_shell_music_fixture_track_night_title to "Ночной город",
        R.string.flora_shell_music_fixture_track_night_artist to "Аврора",
        R.string.flora_shell_music_fixture_track_rain_title to "Тихий дождь",
        R.string.flora_shell_music_fixture_track_rain_artist to "Илья Ветров",
        R.string.flora_shell_music_fixture_track_north_title to "Северный свет",
        R.string.flora_shell_music_fixture_track_north_artist to "Мира",
    )

    private fun textOf(res: Int): String = fixtureTexts.getValue(res)

    @Test
    fun `music genre extra maps to the music genre screen`() {
        assertEquals(
            FloraShellScreen.MusicGenre,
            floraShellScreenFromExtra("music_genre"),
        )
    }

    @Test
    fun `music genre extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Music_Genre"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music-genre"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("musicgenres"))
        assertEquals(FloraShellScreen.Music, floraShellScreenFromExtra("music"))
    }

    @Test
    fun `music genre boxes carry their layout ids as test tags`() {
        assertEquals("flow", FloraShellMusicGenreTags.FLOW)
        assertEquals("subgenres", FloraShellMusicGenreTags.SUBGENRES)
        assertEquals("empty", FloraShellMusicGenreTags.EMPTY)
    }

    @Test
    fun `music genre fixture keeps the rock genre and three subgenre chips`() {
        assertEquals(R.string.flora_shell_music_fixture_genre_rock, musicGenreFixtureTitleRes)
        assertEquals("Рок", textOf(musicGenreFixtureTitleRes))
        assertEquals(
            listOf("Панк", "Метал", "Инди"),
            musicGenreFixtureSubgenres.map { textOf(it) },
        )
        assertEquals(
            listOf(
                R.string.flora_shell_music_genre_chip_punk,
                R.string.flora_shell_music_genre_chip_metal,
                R.string.flora_shell_music_genre_chip_indie,
            ),
            musicGenreFixtureSubgenres,
        )
    }

    @Test
    fun `music genre fixture keeps the flow card texts`() {
        assertEquals("Рок: поток", textOf(R.string.flora_shell_music_genre_flow_title_rock))
        assertEquals(
            "Рекомендации по жанру",
            textOf(R.string.flora_shell_music_genre_flow_subtitle),
        )
    }

    @Test
    fun `music genre fixture keeps two collections with three source tracks`() {
        assertEquals(2, musicGenreFixtureCollections.size)
        assertEquals(
            listOf("popular", "new"),
            musicGenreFixtureCollections.map { it.id },
        )
        assertEquals(
            listOf("Популярное в жанре", "Новое"),
            musicGenreFixtureCollections.map { textOf(it.titleRes) },
        )
        assertEquals(
            listOf(2, 1),
            musicGenreFixtureCollections.map { it.tracks.size },
        )

        val tracks = musicGenreFixtureTracks
        assertEquals(3, tracks.size)
        assertEquals(musicGenreFixtureCollections.flatMap { it.tracks }, tracks)
        assertEquals(
            listOf("Ночной город", "Тихий дождь", "Северный свет"),
            tracks.map { textOf(it.titleRes) },
        )
        assertEquals(
            listOf("Аврора", "Илья Ветров", "Мира"),
            tracks.map { textOf(it.artistRes) },
        )
        assertEquals(
            listOf("3:45", "4:01", "2:58"),
            tracks.map { musicDurationText(it.durationMs) },
        )
    }

    @Test
    fun `music genre subtitle formats the fixture track count`() {
        assertEquals("3 треков", musicGenreTracksSubtitle(musicGenreFixtureTracks.size))
        assertEquals("0 треков", musicGenreTracksSubtitle(0))
    }

    @Test
    fun `music genre empty text matches the source empty hint`() {
        assertEquals(R.string.flora_shell_music_genre_empty, musicGenreEmptyMessageRes())
        assertEquals("Треков пока нет.", textOf(musicGenreEmptyMessageRes()))
    }
}
