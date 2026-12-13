package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Pins the `music_subgenre` detail surface start state: the debug extra and
 * the `flow`/`empty` boxes of
 * `apps/mobile/app/(tabs)/music/genre/[genreId]/[subgenreId].tsx`.
 */
class FloraShellMusicSubgenreScreenTest {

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
}
