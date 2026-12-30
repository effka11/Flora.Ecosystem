package social.flora.mobile.feature.music

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import social.flora.mobile.preload.FloraDataCache
import social.flora.mobile.preload.FloraPreloadKeys

class MusicCacheTest {

    private val playlist = MusicPlaylist(
        id = MusicFixture.PlaylistFavoritesId,
        title = MusicFixture.PlaylistTitle,
        trackCount = 2,
        kind = "user",
        variant = "grid",
        canDelete = true,
        coverColorId = MusicFixture.nightCity.coverColorId,
    )

    @Test
    fun `music preload keys store library and playlist lists`() {
        val cache = FloraDataCache { 0L }
        val tracks = listOf(MusicFixture.nightCity, MusicFixture.quietRain)
        val playlists = listOf(playlist)
        cache.put(FloraPreloadKeys.MUSIC_LIBRARY, tracks)
        cache.put(FloraPreloadKeys.MUSIC_PLAYLISTS, playlists)

        assertEquals(tracks, cache.peek<List<MusicTrack>>(FloraPreloadKeys.MUSIC_LIBRARY))
        assertEquals(playlists, cache.peek<List<MusicPlaylist>>(FloraPreloadKeys.MUSIC_PLAYLISTS))
    }

    @Test
    fun `track delete patch removes track from library and drops playlists summary`() {
        val cache = FloraDataCache { 0L }
        cache.put(
            FloraPreloadKeys.MUSIC_LIBRARY,
            listOf(MusicFixture.nightCity, MusicFixture.quietRain),
        )
        cache.put(FloraPreloadKeys.MUSIC_PLAYLISTS, listOf(playlist))

        patchMusicCacheAfterTrackDelete(cache, MusicFixture.nightCity.id)

        assertEquals(
            listOf(MusicFixture.quietRain),
            cache.peek<List<MusicTrack>>(FloraPreloadKeys.MUSIC_LIBRARY),
        )
        assertNull(cache.peek<List<MusicPlaylist>>(FloraPreloadKeys.MUSIC_PLAYLISTS))
    }

    @Test
    fun `track delete patch ignores null cache and missing library entry`() {
        patchMusicCacheAfterTrackDelete(null, MusicFixture.nightCity.id)

        val cache = FloraDataCache { 0L }
        cache.put(FloraPreloadKeys.MUSIC_PLAYLISTS, listOf(playlist))
        patchMusicCacheAfterTrackDelete(cache, MusicFixture.nightCity.id)

        assertNull(cache.peek<List<MusicTrack>>(FloraPreloadKeys.MUSIC_LIBRARY))
        assertNull(cache.peek<List<MusicPlaylist>>(FloraPreloadKeys.MUSIC_PLAYLISTS))
    }

    @Test
    fun `library delete helper removes only the matching track`() {
        val tracks = listOf(MusicFixture.nightCity, MusicFixture.firstLight)
        assertEquals(
            listOf(MusicFixture.firstLight),
            musicLibraryAfterTrackDelete(tracks, MusicFixture.nightCity.id),
        )
        assertEquals(tracks, musicLibraryAfterTrackDelete(tracks, "missing"))
    }
}
