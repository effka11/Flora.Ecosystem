package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * Pins the `music_artist` detail surface start state: the debug extra, the
 * `hero`/`heading`/`empty` boxes and the disabled play-all control of
 * `apps/mobile/app/(tabs)/music/artist/[artistUuid].tsx`.
 */
class FloraShellMusicArtistScreenTest {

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
    fun `music artist listen control stays disabled without a track plane`() {
        assertFalse(MUSIC_ARTIST_LISTEN_ENABLED)
    }
}
