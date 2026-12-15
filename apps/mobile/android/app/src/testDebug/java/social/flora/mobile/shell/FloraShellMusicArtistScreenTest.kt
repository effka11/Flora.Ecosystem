package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `music_artist` detail surface fixture and view state of
 * `apps/mobile/app/(tabs)/music/artist/[artistUuid].tsx`: the debug extra, the
 * `hero`/`heading`/`empty` boxes, the three track rows in source order, the
 * literal `${count} треков` subtitle and the empty-list branch.
 */
class FloraShellMusicArtistScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_music_artist_fixture_artist to "Аврора",
        R.string.flora_shell_music_artist_fixture_track_night to "Ночной город",
        R.string.flora_shell_music_artist_fixture_track_rain to "Тихий дождь",
        R.string.flora_shell_music_artist_fixture_track_north to "Северный свет",
    )

    @Test
    fun `music artist extra maps to the music artist screen`() {
        assertEquals(
            FloraShellScreen.MusicArtist,
            floraShellScreenFromExtra("music_artist"),
        )
    }

    @Test
    fun `music artist extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Music_Artist"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music-artist"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music_artists"))
        assertEquals(
            FloraShellScreen.MusicSubgenre,
            floraShellScreenFromExtra("music_subgenre"),
        )
    }

    @Test
    fun `music artist boxes carry their layout ids as test tags`() {
        assertEquals("hero", FloraShellMusicArtistTags.HERO)
        assertEquals("heading", FloraShellMusicArtistTags.HEADING)
        assertEquals("empty", FloraShellMusicArtistTags.EMPTY)
    }

    @Test
    fun `music artist fixture keeps the three source-like tracks in order`() {
        assertEquals(3, musicArtistFixtureTracks.size)
        assertEquals(
            listOf(
                R.string.flora_shell_music_artist_fixture_track_night,
                R.string.flora_shell_music_artist_fixture_track_rain,
                R.string.flora_shell_music_artist_fixture_track_north,
            ),
            musicArtistFixtureTracks.map { it.titleRes },
        )
        assertEquals(
            List(3) { R.string.flora_shell_music_artist_fixture_artist },
            musicArtistFixtureTracks.map { it.artistRes },
        )
        assertEquals(
            listOf("Ночной город", "Тихий дождь", "Северный свет"),
            musicArtistFixtureTracks.map { fixtureTexts.getValue(it.titleRes) },
        )
        assertEquals(
            List(3) { "Аврора" },
            musicArtistFixtureTracks.map { fixtureTexts.getValue(it.artistRes) },
        )
        assertEquals(
            listOf("3:45", "4:01", "2:58"),
            musicArtistFixtureTracks.map { musicDurationText(it.durationMs) },
        )
    }

    @Test
    fun `music artist subtitle keeps the source literal without pluralization`() {
        assertEquals("3 треков", musicArtistSubtitleText(musicArtistFixtureTracks.size))
        assertEquals("3 треков", musicArtistSubtitleText(3))
        assertEquals("1 треков", musicArtistSubtitleText(1))
        assertEquals("0 треков", musicArtistSubtitleText(0))
    }

    @Test
    fun `empty track list renders the source empty message and fixture tracks win`() {
        assertEquals(
            R.string.flora_shell_music_artist_empty,
            musicArtistEmptyMessageRes(emptyList()),
        )
        assertNull(musicArtistEmptyMessageRes(musicArtistFixtureTracks))
        assertNull(musicArtistEmptyMessageRes(listOf(musicArtistFixtureTracks.first())))
        assertTrue(musicArtistFixtureTracks.isNotEmpty())
    }
}
