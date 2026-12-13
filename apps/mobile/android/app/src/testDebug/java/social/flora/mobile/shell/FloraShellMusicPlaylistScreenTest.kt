package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/**
 * Pins the `music_playlist` detail surface start state: the debug extra, the
 * `hero`/`heading`/`empty` boxes and the disabled play-all control of
 * `apps/mobile/app/(tabs)/music/playlist/[playlistId].tsx`.
 */
class FloraShellMusicPlaylistScreenTest {

    @Test
    fun `music playlist extra maps to the music playlist screen`() {
        assertEquals(
            FloraShellScreen.MusicPlaylist,
            floraShellScreenFromExtra("music_playlist"),
        )
    }

    @Test
    fun `music playlist extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Music_Playlist"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music-playlist"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("music_playlists"))
        assertEquals(
            FloraShellScreen.MusicArtist,
            floraShellScreenFromExtra("music_artist"),
        )
    }

    @Test
    fun `music playlist boxes carry their layout ids as test tags`() {
        assertEquals("hero", FloraShellMusicPlaylistTags.HERO)
        assertEquals("heading", FloraShellMusicPlaylistTags.HEADING)
        assertEquals("empty", FloraShellMusicPlaylistTags.EMPTY)
    }

    @Test
    fun `music playlist listen control stays disabled without a track plane`() {
        assertFalse(MUSIC_PLAYLIST_LISTEN_ENABLED)
    }
}
