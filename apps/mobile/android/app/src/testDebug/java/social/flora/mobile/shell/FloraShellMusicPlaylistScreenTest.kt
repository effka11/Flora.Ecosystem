package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `music_playlist` detail surface: the debug extra, the
 * `hero`/`heading`/`empty` boxes, the static `Избранное` fixture, the subtitle
 * literal and the source empty branch of
 * `apps/mobile/app/(tabs)/music/playlist/[playlistId].tsx`.
 */
class FloraShellMusicPlaylistScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_music_fixture_playlist_favorites to "Избранное",
        R.string.flora_shell_music_fixture_track_night_title to "Ночной город",
        R.string.flora_shell_music_fixture_track_night_artist to "Аврора",
    )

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
    fun `music playlist surface renders the source strings`() {
        assertEquals(
            R.string.flora_shell_music_fixture_playlist_favorites,
            FloraShellMusicPlaylistStrings.TITLE,
        )
        assertEquals(
            R.string.flora_shell_music_playlist_hero_subtitle,
            FloraShellMusicPlaylistStrings.SUBTITLE,
        )
        assertEquals(
            R.string.flora_shell_music_playlist_listen,
            FloraShellMusicPlaylistStrings.LISTEN,
        )
        assertEquals(
            R.string.flora_shell_music_playlist_tracks,
            FloraShellMusicPlaylistStrings.TRACKS,
        )
        assertEquals(
            R.string.flora_shell_music_playlist_empty,
            FloraShellMusicPlaylistStrings.EMPTY,
        )
        assertEquals(
            R.string.flora_shell_music_fixture_track_night_title,
            FloraShellMusicPlaylistStrings.TRACK_TITLE,
        )
        assertEquals(
            R.string.flora_shell_music_fixture_track_night_artist,
            FloraShellMusicPlaylistStrings.TRACK_ARTIST,
        )
    }

    @Test
    fun `music playlist fixture keeps the source title, count and single track`() {
        val playlist = musicPlaylistFixture

        assertEquals(R.string.flora_shell_music_fixture_playlist_favorites, playlist.titleRes)
        assertEquals("Избранное", fixtureTexts.getValue(playlist.titleRes))
        assertEquals(1, playlist.trackCount)
        assertEquals(1, playlist.tracks.size)
        assertEquals(playlist.trackCount, playlist.tracks.size)

        val track = playlist.tracks.single()
        assertEquals(R.string.flora_shell_music_fixture_track_night_title, track.titleRes)
        assertEquals(R.string.flora_shell_music_fixture_track_night_artist, track.artistRes)
        assertEquals("Ночной город", fixtureTexts.getValue(track.titleRes))
        assertEquals("Аврора", fixtureTexts.getValue(track.artistRes))
        assertEquals("3:45", musicDurationText(track.durationMs))
    }

    @Test
    fun `music playlist subtitle formats the source literal without pluralization`() {
        assertEquals("1 треков", musicPlaylistSubtitle(1))
        assertEquals("0 треков", musicPlaylistSubtitle(0))
        assertEquals("3 треков", musicPlaylistSubtitle(3))
    }

    @Test
    fun `empty fixture renders the source empty text and tracks win over it`() {
        assertEquals(
            R.string.flora_shell_music_playlist_empty,
            musicPlaylistEmptyMessageRes(emptyList()),
        )
        assertNull(musicPlaylistEmptyMessageRes(musicPlaylistFixture.tracks))
        assertNull(musicPlaylistEmptyMessageRes(listOf(musicPlaylistFixture.tracks.first())))
    }
}
