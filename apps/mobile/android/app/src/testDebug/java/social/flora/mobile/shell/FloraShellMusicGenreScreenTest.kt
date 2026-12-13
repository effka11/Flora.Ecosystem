package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Pins the `music_genre` detail surface start state: the debug extra and the
 * `flow`/`subgenres`/`empty` boxes of
 * `apps/mobile/app/(tabs)/music/genre/[genreId].tsx`.
 */
class FloraShellMusicGenreScreenTest {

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
}
