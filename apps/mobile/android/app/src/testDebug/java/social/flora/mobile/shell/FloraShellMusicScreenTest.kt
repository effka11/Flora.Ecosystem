package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `music` surface fixtures, the pure tab/search/duration logic of
 * `apps/mobile/app/(tabs)/music/index.tsx`, `components/music/music_sections.tsx` and
 * `components/music/music_track_row.tsx` (the two `MusicBrowseTab` tabs, the
 * empty-hint precedence, local track filtering and the box test tags).
 */
class FloraShellMusicScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_music_fixture_track_night_title to "Ночной город",
        R.string.flora_shell_music_fixture_track_night_artist to "Аврора",
        R.string.flora_shell_music_fixture_track_rain_title to "Тихий дождь",
        R.string.flora_shell_music_fixture_track_rain_artist to "Илья Ветров",
        R.string.flora_shell_music_fixture_track_north_title to "Северный свет",
        R.string.flora_shell_music_fixture_track_north_artist to "Мира",
        R.string.flora_shell_music_fixture_genre_rock to "Рок",
        R.string.flora_shell_music_fixture_genre_jazz to "Джаз",
        R.string.flora_shell_music_fixture_playlist_favorites to "Избранное",
        R.string.flora_shell_music_fixture_playlist_favorites_count to "1 тр.",
        R.string.flora_shell_music_flow_title to "Мой поток",
        R.string.flora_shell_music_flow_subtitle to "Бесконечная волна рекомендаций",
    )

    private fun textOf(res: Int): String = fixtureTexts.getValue(res)

    private fun visible(query: String): List<FloraMusicTrack> =
        musicVisibleTracks(musicFixtureTracks, query) { res -> textOf(res) }

    @Test
    fun `music extra maps to the music screen`() {
        assertEquals(
            FloraShellScreen.Music,
            floraShellScreenFromExtra("music"),
        )
    }

    @Test
    fun `music extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Music"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("musics"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("my_music"))
        assertEquals(
            FloraShellScreen.People,
            floraShellScreenFromExtra("people"),
        )
    }

    @Test
    fun `music tabs keep the source MusicBrowseTab order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_music_tab_recommendations,
                R.string.flora_shell_music_tab_my,
            ),
            FloraMusicTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `switching the tab selects the pane in MusicBrowseTab order`() {
        assertEquals(FloraMusicTab.Recommendations, musicTabForIndex(0))
        assertEquals(FloraMusicTab.MyMusic, musicTabForIndex(1))
    }

    @Test
    fun `music surface renders the source flow and section strings`() {
        assertEquals(
            R.string.flora_shell_music_search_placeholder,
            FloraShellMusicStrings.SEARCH_PLACEHOLDER,
        )
        assertEquals(
            R.string.flora_shell_music_create,
            FloraShellMusicStrings.CREATE,
        )
        assertEquals(
            R.string.flora_shell_music_search_tag_general,
            FloraShellMusicStrings.SEARCH_TAG_GENERAL,
        )
        assertEquals(
            R.string.flora_shell_music_search_tag_exact,
            FloraShellMusicStrings.SEARCH_TAG_EXACT,
        )
        assertEquals(
            R.string.flora_shell_music_flow_title,
            FloraShellMusicStrings.FLOW_TITLE,
        )
        assertEquals(
            R.string.flora_shell_music_flow_subtitle,
            FloraShellMusicStrings.FLOW_SUBTITLE,
        )
        assertEquals(
            R.string.flora_shell_music_section_genres,
            FloraShellMusicStrings.SECTION_GENRES,
        )
        assertEquals(
            R.string.flora_shell_music_section_playlists,
            FloraShellMusicStrings.SECTION_PLAYLISTS,
        )
        assertEquals(
            R.string.flora_shell_music_section_tracks,
            FloraShellMusicStrings.SECTION_TRACKS,
        )
        assertEquals(
            R.string.flora_shell_music_tab_my,
            FloraShellMusicStrings.SECTION_MY_MUSIC,
        )
        assertEquals(
            R.string.flora_shell_music_playlist_create,
            FloraShellMusicStrings.PLAYLIST_CREATE,
        )
    }

    @Test
    fun `music fixture keeps the three source-like track rows`() {
        assertEquals(3, musicFixtureTracks.size)
        assertEquals(
            listOf(
                R.string.flora_shell_music_fixture_track_night_title,
                R.string.flora_shell_music_fixture_track_rain_title,
                R.string.flora_shell_music_fixture_track_north_title,
            ),
            musicFixtureTracks.map { it.titleRes },
        )
        assertEquals(
            listOf(
                R.string.flora_shell_music_fixture_track_night_artist,
                R.string.flora_shell_music_fixture_track_rain_artist,
                R.string.flora_shell_music_fixture_track_north_artist,
            ),
            musicFixtureTracks.map { it.artistRes },
        )
        assertEquals(
            listOf("Ночной город", "Тихий дождь", "Северный свет"),
            musicFixtureTracks.map { textOf(it.titleRes) },
        )
        assertEquals(
            listOf("Аврора", "Илья Ветров", "Мира"),
            musicFixtureTracks.map { textOf(it.artistRes) },
        )
        assertEquals(
            listOf("3:45", "4:01", "2:58"),
            musicFixtureTracks.map { musicDurationText(it.durationMs) },
        )
    }

    @Test
    fun `music fixture keeps the genre cards and playlist cards`() {
        assertEquals(2, musicFixtureGenres.size)
        assertEquals(
            listOf(
                R.string.flora_shell_music_fixture_genre_rock,
                R.string.flora_shell_music_fixture_genre_jazz,
            ),
            musicFixtureGenres,
        )
        assertEquals(
            listOf("Рок", "Джаз"),
            musicFixtureGenres.map { textOf(it) },
        )

        // Create card plus one user playlist: source shows two playlist cards.
        assertEquals(1, musicFixturePlaylists.size)
        val playlist = musicFixturePlaylists.first()
        assertEquals("favorites", playlist.id)
        assertEquals("Избранное", textOf(playlist.titleRes))
        assertEquals("1 тр.", textOf(playlist.trackCountRes))
    }

    @Test
    fun `music duration formats minutes and seconds`() {
        assertEquals("3:45", musicDurationText(225_000))
        assertEquals("4:01", musicDurationText(241_000))
        assertEquals("2:58", musicDurationText(178_000))
        assertEquals("0:00", musicDurationText(0))
        assertEquals("1:00", musicDurationText(59_500))
    }

    @Test
    fun `each tab shows the source tracks empty message`() {
        assertEquals(
            R.string.flora_shell_music_empty_tracks,
            musicEmptyMessageRes(FloraMusicTab.Recommendations, hasSearch = false),
        )
        assertEquals(
            R.string.flora_shell_music_empty_tracks,
            musicEmptyMessageRes(FloraMusicTab.MyMusic, hasSearch = false),
        )
    }

    @Test
    fun `non empty search wins over every tab`() {
        for (tab in FloraMusicTab.entries) {
            assertEquals(
                "$tab must fall back to the search empty text",
                R.string.flora_shell_music_empty_search,
                musicEmptyMessageRes(tab, hasSearch = true),
            )
        }
    }

    @Test
    fun `blank search keeps the tab message`() {
        assertFalse(musicHasSearch(""))
        assertFalse(musicHasSearch("   "))
        assertTrue(musicHasSearch("flora"))

        assertEquals(
            R.string.flora_shell_music_empty_tracks,
            musicEmptyMessageRes(
                FloraMusicTab.MyMusic,
                hasSearch = musicHasSearch("   "),
            ),
        )
    }

    @Test
    fun `blank search lists the fixture tracks`() {
        assertEquals(musicFixtureTracks, visible(""))
        assertEquals(musicFixtureTracks, visible("   "))
        assertTrue(
            musicVisibleTracks(emptyList(), "", { res -> textOf(res) }).isEmpty(),
        )
    }

    @Test
    fun `search filters the fixture tracks by title and artist case-insensitively`() {
        assertEquals(
            listOf(R.string.flora_shell_music_fixture_track_night_title),
            visible("нОчНоЙ").map { it.titleRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_music_fixture_track_night_title),
            visible("АВРОРА").map { it.titleRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_music_fixture_track_rain_title),
            visible("дождь").map { it.titleRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_music_fixture_track_rain_title),
            visible("илья ветров").map { it.titleRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_music_fixture_track_north_title),
            visible("северный").map { it.titleRes },
        )
        assertEquals(
            listOf(R.string.flora_shell_music_fixture_track_north_title),
            visible("мира").map { it.titleRes },
        )
    }

    @Test
    fun `search without matches yields the search empty text`() {
        assertTrue(visible("затмение").isEmpty())
        assertEquals(
            R.string.flora_shell_music_empty_search,
            musicEmptyMessageRes(FloraMusicTab.Recommendations, hasSearch = true),
        )
    }

    @Test
    fun `music boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellMusicTags.SEARCH)
        assertEquals("empty", FloraShellMusicTags.EMPTY)
    }
}
