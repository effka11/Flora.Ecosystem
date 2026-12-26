package social.flora.mobile.feature.music

import androidx.compose.ui.graphics.Color
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys
import social.flora.i18n.FloraStrings
import social.flora.mobile.shell.FloraShellFixture

class MusicLogicTest {

    private val ruStrings = object : FloraStrings {
        override fun get(key: String, args: Map<String, String>): String = when (key) {
            "mobile.music.track_count" -> "${args["count"]} треков"
            "mobile.music.track_count_short" -> "${args["count"]} тр."
            "mobile.music_genre.flow_title" -> "${args["title"]}: поток"
            "mobile.music_subgenre.flow_title" -> "${args["title"]}: поток"
            "mobile.music_playlist.delete_confirm" -> "Удалить «${args["name"]}»?"
            "mobile.music.track_delete_confirm" -> "Удалить «${args["title"]}»?"
            else -> key
        }
    }

    private fun json(text: String): JsonElement = Json.parseToJsonElement(text)

    private fun playerTrack(
        id: String = "t1",
        title: String = "Трек",
        durationMs: Long = 1000L,
    ): MusicPlayerTrack = MusicPlayerTrack(
        id = id,
        title = title,
        artist = "Аврора",
        durationMs = durationMs,
        coverColor = Color(0xFF303030),
    )

    @Test
    fun `duration rounds to seconds and formats as m colon ss`() {
        assertEquals("0:00", formatMusicDuration(0L))
        assertEquals("0:00", formatMusicDuration(-500L))
        assertEquals("0:01", formatMusicDuration(500L))
        assertEquals("3:45", formatMusicDuration(225000L))
        assertEquals("4:01", formatMusicDuration(241000L))
        assertEquals("3:18", formatMusicDuration(198000L))
        assertEquals("60:00", formatMusicDuration(3600000L))
    }

    @Test
    fun `helpers format track counts flow titles and delete confirms`() {
        assertEquals("0 треков", musicTrackCount(0, ruStrings))
        assertEquals("5 треков", musicTrackCount(5, ruStrings))
        assertEquals("3 тр.", musicTrackCountShort(3, ruStrings))
        assertEquals("Поп: поток", musicGenreFlowTitle("Поп", ruStrings))
        assertEquals("Инди-поп: поток", musicSubgenreFlowTitle("Инди-поп", ruStrings))
        assertEquals("Удалить «Избранное»?", musicPlaylistDeleteConfirm("Избранное", ruStrings))
        assertEquals("Удалить «Ночной город»?", musicTrackDeleteConfirm("Ночной город", ruStrings))
        assertEquals("flow", musicFlowScopedSource(null, null))
        assertEquals("flow", musicFlowScopedSource("", ""))
        assertEquals("flow:pop", musicFlowScopedSource("pop", null))
        assertEquals("flow:pop", musicFlowScopedSource("pop", ""))
        assertEquals("flow:pop:pop-indie", musicFlowScopedSource("pop", "pop-indie"))
    }

    @Test
    fun `queue play selects the start index and fills duration`() {
        val tracks = listOf(
            playerTrack("a", "A", 1000L),
            playerTrack("b", "B", 2000L),
            playerTrack("c", "C", 3000L),
        )
        val state = musicQueueAfterPlay(tracks, 1, "library")
        assertEquals(3, state.queue.size)
        assertEquals(1, state.currentIndex)
        assertTrue(state.playing)
        assertEquals("library", state.sourceId)
        assertEquals(0L, state.positionMs)
        assertEquals(2000L, state.durationMs)
        assertEquals("b", state.current?.id)

        val outOfRange = musicQueueAfterPlay(tracks, 9, "library")
        assertEquals(3, outOfRange.queue.size)
        assertEquals(-1, outOfRange.currentIndex)
        assertFalse(outOfRange.playing)
        assertNull(outOfRange.current)

        val empty = musicQueueAfterPlay(emptyList())
        assertTrue(empty.queue.isEmpty())
        assertEquals(-1, empty.currentIndex)
        assertFalse(empty.playing)
    }

    @Test
    fun `queue toggle seek progress and stop follow the store`() {
        val playing = musicQueueAfterPlay(listOf(playerTrack()), 0, "s")
        val paused = musicQueueAfterToggle(playing)
        assertFalse(paused.playing)
        assertTrue(musicQueueAfterToggle(paused).playing)
        assertEquals(paused, musicQueueAfterToggle(playing.copy(playing = true)))

        val empty = musicQueueAfterPlay()
        assertEquals(empty, musicQueueAfterToggle(empty))

        val sought = musicQueueAfterSeek(paused, 12345L)
        assertEquals(12345L, sought.positionMs)
        assertEquals(12345L, sought.seekRequestMs)
        val clamped = musicQueueAfterSeek(paused, -10L)
        assertEquals(0L, clamped.positionMs)
        assertEquals(0L, clamped.seekRequestMs)

        val progressed = musicQueueAfterProgress(paused, 500L, 4000L)
        assertEquals(500L, progressed.positionMs)
        assertEquals(4000L, progressed.durationMs)
        assertEquals(0L, musicQueueAfterProgress(paused, -1L, -1L).positionMs)
        assertEquals(0L, musicQueueAfterProgress(paused, -1L, -1L).durationMs)

        val stopped = musicQueueAfterStop(playing)
        assertTrue(stopped.queue.isEmpty())
        assertEquals(-1, stopped.currentIndex)
        assertFalse(stopped.playing)
    }

    @Test
    fun `queue next advances merges appends and clears at the end`() {
        val tracks = listOf(
            playerTrack("a", "A", 1000L),
            playerTrack("b", "B", 2000L),
        )
        val first = musicQueueAfterPlay(tracks, 0, "s")
        val second = musicQueueAfterNext(first)
        assertEquals(1, second.currentIndex)
        assertTrue(second.playing)
        assertEquals(2000L, second.durationMs)
        assertEquals("b", second.current?.id)

        val cleared = musicQueueAfterNext(second)
        assertEquals(-1, cleared.currentIndex)
        assertFalse(cleared.playing)
        assertEquals(2, cleared.queue.size)
        assertEquals("s", cleared.sourceId)

        val withLoader = second.copy(loadMore = { emptyList() })
        assertEquals(withLoader, musicQueueAfterNext(withLoader))

        val appended = musicQueueAfterNext(second, appended = listOf(playerTrack("c", "C", 3000L)))
        assertEquals(2, appended.currentIndex)
        assertEquals(3, appended.queue.size)
        assertEquals("c", appended.current?.id)
        assertTrue(appended.playing)

        val appendedEmpty = musicQueueAfterNext(second, appended = emptyList())
        assertEquals(1, appendedEmpty.currentIndex)
        assertFalse(appendedEmpty.playing)
        assertEquals(2, appendedEmpty.queue.size)
    }

    @Test
    fun `queue prev restarts after three seconds and moves back at the start`() {
        val tracks = listOf(
            playerTrack("a", "A", 1000L),
            playerTrack("b", "B", 2000L),
        )
        val atStart = musicQueueAfterPlay(tracks, 0, "s")
        val restarted = musicQueueAfterPrev(atStart)
        assertEquals(0, restarted.currentIndex)
        assertEquals(0L, restarted.positionMs)
        assertEquals(0L, restarted.seekRequestMs)

        val lateInTrack = musicQueueAfterPlay(tracks, 1, "s").copy(positionMs = 5000L)
        val rewind = musicQueueAfterPrev(lateInTrack)
        assertEquals(1, rewind.currentIndex)
        assertEquals(0L, rewind.positionMs)
        assertEquals(0L, rewind.seekRequestMs)

        val earlyInTrack = musicQueueAfterPlay(tracks, 1, "s").copy(positionMs = 2000L)
        val moved = musicQueueAfterPrev(earlyInTrack)
        assertEquals(0, moved.currentIndex)
        assertTrue(moved.playing)
        assertEquals(1000L, moved.durationMs)
        assertEquals("a", moved.current?.id)
    }

    @Test
    fun `track parser maps wire DTO with defaults`() {
        val track = parseMusicTrack(
            json(
                """
                {
                  "trackUuid": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                  "title": "Ночной город",
                  "artistDisplay": "Аврора",
                  "durationMs": 225000,
                  "coverColorId": "wine",
                  "trackKindId": "podcast",
                  "hasCoverImage": true,
                  "scope": "platform",
                  "genreId": "pop",
                  "tags": "night",
                  "createdAt": "2026-01-01T00:00:00Z",
                  "isOwnedByCurrentUser": true,
                  "artistCredits": [
                    { "artistUuid": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb", "displayName": "Аврора", "joinerBefore": "Ft" },
                    { "artistUuid": "cccccccc-cccc-4ccc-8ccc-cccccccccccc", "displayName": "Моно", "joinerBefore": "Nope" }
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertNotNull(track)
        track!!
        assertEquals("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", track.id)
        assertEquals("Ночной город", track.title)
        assertEquals("Аврора", track.artist)
        assertEquals(225000L, track.durationMs)
        assertEquals("wine", track.coverColorId)
        assertEquals("podcast", track.trackKindId)
        assertTrue(track.hasCoverImage)
        assertEquals("platform", track.scope)
        assertEquals("pop", track.genreId)
        assertEquals("night", track.tags)
        assertEquals("2026-01-01T00:00:00Z", track.createdAt)
        assertTrue(track.isOwnedByCurrentUser)
        assertEquals(2, track.artistCredits.size)
        assertEquals("Ft", track.artistCredits[0].joinerBefore)
        assertEquals("None", track.artistCredits[1].joinerBefore)

        assertNull(parseMusicTrack(JsonNull))
        assertNull(parseMusicTrack(json("""{"title":"Без id"}""")))
        val defaults = parseMusicTrack(json("""{"trackUuid":"id-1"}"""))!!
        assertEquals("Трек", defaults.title)
        assertEquals("Неизвестный исполнитель", defaults.artist)
        assertEquals(MusicCatalog.DEFAULT_COVER_ID, defaults.coverColorId)
        assertEquals(MusicCatalog.DEFAULT_TRACK_KIND_ID, defaults.trackKindId)
        assertEquals("personal", defaults.scope)
        assertEquals(0L, defaults.durationMs)
        assertFalse(defaults.hasCoverImage)
        assertFalse(defaults.isOwnedByCurrentUser)
    }

    @Test
    fun `track list and library parsers follow the RN wrappers`() {
        val row = """{"trackUuid":"t1","title":"Ночной город"}"""
        val other = """{"trackUuid":"t2","title":"Первый свет"}"""
        assertEquals(1, parseMusicTracksList(json("[$row]")).size)
        assertEquals(0, parseMusicTracksList(json("""{"items":[$row]}""")).size)
        assertEquals(0, parseMusicTracksList(JsonNull).size)
        assertEquals(2, parseMusicLibraryRows(json("[$row,$other]")).size)
        assertEquals(1, parseMusicLibraryRows(json("""{"items":[$row]}""")).size)
        assertEquals(1, parseMusicLibraryRows(json("""{"Items":[$row]}""")).size)
        assertEquals(1, parseMusicLibraryRows(json("""{"tracks":[$row]}""")).size)
        assertEquals(0, parseMusicLibraryRows(json("""{"rows":[$row]}""")).size)
        assertEquals(0, parseMusicLibraryRows(JsonNull).size)
    }

    @Test
    fun `genre catalog genre page and flow wave parsers`() {
        val catalog = parseGenreCatalog(
            json(
                """
                [
                  { "id": "pop", "title": "Поп", "trackCount": 3, "subgenres": [
                    { "id": "pop-indie", "title": "Инди-поп", "trackCount": 2 }
                  ] },
                  { "title": "Без id" }
                ]
                """.trimIndent(),
            ),
        )
        assertEquals(1, catalog.size)
        assertEquals("Поп", catalog[0].title)
        assertEquals(3, catalog[0].trackCount)
        assertEquals(1, catalog[0].subgenres.size)
        assertEquals("Инди-поп", catalog[0].subgenres[0].title)
        assertEquals(1, parseGenreCatalog(json("""{"genres":[{"id":"pop","title":"Поп"}]}""")).size)
        assertEquals(0, parseGenreCatalog(json("""{"items":[]}""")).size)
        assertEquals(0, parseGenreCatalog(JsonNull).size)

        val page = parseMusicGenrePage(
            json(
                """
                {
                  "genre": { "id": "pop", "title": "Поп", "trackCount": 0, "subgenres": [{ "id": "pop-indie", "title": "Инди-поп" }] },
                  "activeSubgenre": { "id": "pop-indie", "title": "Инди-поп", "trackCount": 0 },
                  "collections": [
                    { "id": "popular", "title": "Популярное", "tracks": [] },
                    { "id": "new", "title": "Новое", "tracks": [{ "trackUuid": "t1", "title": "Ночной город" }] }
                  ]
                }
                """.trimIndent(),
            ),
        )
        assertNotNull(page)
        page!!
        assertEquals("pop", page.genre.id)
        assertEquals("Инди-поп", page.activeSubgenre?.title)
        assertEquals(2, page.collections.size)
        assertEquals("Популярное", page.collections[0].title)
        assertTrue(page.collections[0].tracks.isEmpty())
        assertEquals(1, page.collections[1].tracks.size)

        val bareGenre = parseMusicGenrePage(json("""{"id":"pop","title":"Поп"}"""))
        assertNotNull(bareGenre)
        assertEquals("pop", bareGenre!!.genre.id)
        assertNull(bareGenre.activeSubgenre)
        assertTrue(bareGenre.collections.isEmpty())
        assertNull(parseMusicGenrePage(JsonNull))
        assertNull(parseMusicGenrePage(json("""{"genre":{}}""")))

        val wave = parseMusicFlowWave(
            json(
                """
                {
                  "tracks": [{ "trackUuid": "t1", "title": "Ночной город" }],
                  "generatedAt": "2026-01-01T00:00:00Z",
                  "expiresAt": "2026-01-02T00:00:00Z"
                }
                """.trimIndent(),
            ),
        )
        assertEquals(1, wave.tracks.size)
        assertEquals("2026-01-01T00:00:00Z", wave.generatedAt)
        assertEquals("2026-01-02T00:00:00Z", wave.expiresAt)
        val emptyWave = parseMusicFlowWave(JsonNull)
        assertTrue(emptyWave.tracks.isEmpty())
        assertEquals("", emptyWave.generatedAt)
        assertEquals("", emptyWave.expiresAt)
    }

    @Test
    fun `artist and paged track parsers`() {
        val artist = parseMusicArtist(
            json(
                """
                {
                  "artistUuid": "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
                  "displayName": "Аврора",
                  "linkedUserUuid": "11111111-1111-4111-8111-111111111111",
                  "createdByUserUuid": "11111111-1111-4111-8111-111111111111",
                  "tracksCount": 2,
                  "hasCoverImage": false
                }
                """.trimIndent(),
            ),
        )
        assertNotNull(artist)
        artist!!
        assertEquals("Аврора", artist.displayName)
        assertEquals(2, artist.tracksCount)
        assertEquals("11111111-1111-4111-8111-111111111111", artist.linkedUserUuid)
        assertNull(parseMusicArtist(json("""{"displayName":"Без uuid"}""")))
        assertNull(parseMusicArtist(JsonNull))

        val artists = parseArtistsList(
            json("""[{"artistUuid":"a1","displayName":"Аврора"}]"""),
        )
        assertEquals(1, artists.size)
        assertEquals("Аврора", artists[0].displayName)
        assertEquals(1, parseArtistsList(json("""{"artists":[{"artistUuid":"a1"}]}""")).size)
        assertEquals(1, parseArtistSearch(json("""{"results":[{"artistUuid":"a1"}]}""")).size)
        assertEquals(1, parseArtistSearch(json("""{"artists":[{"artistUuid":"a1"}]}""")).size)
        assertEquals(0, parseArtistSearch(json("""{"items":[]}""")).size)

        val paged = parsePagedMusicTracks(
            json(
                """
                {
                  "tracks": [{ "trackUuid": "t1", "title": "Ночной город" }],
                  "totalCount": 41,
                  "page": 2,
                  "pageSize": 20
                }
                """.trimIndent(),
            ),
            fallbackPage = 1,
            fallbackPageSize = 40,
        )
        assertEquals(1, paged.tracks.size)
        assertEquals(41, paged.totalCount)
        assertEquals(2, paged.page)
        assertEquals(20, paged.pageSize)

        val fallback = parsePagedMusicTracks(
            json("""{"tracks":[{"trackUuid":"t1"}]}"""),
            fallbackPage = 3,
            fallbackPageSize = 40,
        )
        assertEquals(1, fallback.totalCount)
        assertEquals(3, fallback.page)
        assertEquals(40, fallback.pageSize)

        val bareArray = parsePagedMusicTracks(
            json("""[{"trackUuid":"t1"}]"""),
            fallbackPage = 1,
            fallbackPageSize = 40,
        )
        assertEquals(1, bareArray.tracks.size)
        assertEquals(1, bareArray.totalCount)
        assertEquals(1, bareArray.page)
        assertEquals(40, bareArray.pageSize)
    }

    @Test
    fun `playlist parsers cover summaries details and lists`() {
        val summary = parsePlaylistSummary(
            json(
                """
                {
                  "id": "playlist-favorites",
                  "title": "Избранное",
                  "trackCount": 1,
                  "kind": "user",
                  "variant": "grid",
                  "canDelete": true,
                  "coverColorId": "wine"
                }
                """.trimIndent(),
            ),
        )
        assertNotNull(summary)
        summary!!
        assertEquals("playlist-favorites", summary.id)
        assertEquals("Избранное", summary.title)
        assertEquals(1, summary.trackCount)
        assertEquals("user", summary.kind)
        assertEquals("grid", summary.variant)
        assertTrue(summary.canDelete)
        assertEquals("wine", summary.coverColorId)
        assertNull(summary.tracks)

        val defaulted = parsePlaylistSummary(json("""{"id":"p1"}"""))!!
        assertEquals("Плейлист", defaulted.title)
        assertEquals("system", defaulted.kind)
        assertFalse(defaulted.canDelete)
        assertEquals(MusicCatalog.DEFAULT_COVER_ID, defaulted.coverColorId)
        assertNull(parsePlaylistSummary(JsonNull))
        assertNull(parsePlaylistSummary(json("""{"title":"Без id"}""")))

        val detail = parsePlaylistDetail(
            json(
                """
                {
                  "id": "playlist-favorites",
                  "title": "Избранное",
                  "trackCount": 1,
                  "kind": "user",
                  "canDelete": true,
                  "tracks": [{ "trackUuid": "t1", "title": "Ночной город" }]
                }
                """.trimIndent(),
            ),
        )
        assertNotNull(detail)
        detail!!
        assertEquals(1, detail.tracks?.size)
        assertEquals("Ночной город", detail.tracks?.get(0)?.title)

        val emptyDetail = parsePlaylistDetail(json("""{"id":"p1","tracks":[]}"""))!!
        assertNotNull(emptyDetail.tracks)
        assertTrue(emptyDetail.tracks!!.isEmpty())
        assertNull(parsePlaylistDetail(JsonNull))

        assertEquals(1, parsePlaylistsList(json("""[{"id":"p1","title":"Избранное"}]""")).size)
        assertEquals(1, parsePlaylistsList(json("""{"playlists":[{"id":"p1"}]}""")).size)
        assertEquals(0, parsePlaylistsList(json("""{"items":[]}""")).size)
        assertEquals(0, parsePlaylistsList(JsonNull).size)
    }

    @Test
    fun `catalog exposes genres subgenres colors and kinds`() {
        assertEquals(8, MusicCatalog.genres.size)
        assertEquals("Поп", MusicCatalog.genre("pop")?.title)
        assertEquals("Поп", MusicCatalog.genre(" POP ")?.title)
        assertNull(MusicCatalog.genre("unknown"))
        assertEquals("Инди-поп", MusicCatalog.subgenre("pop", "pop-indie")?.title)
        assertNull(MusicCatalog.subgenre("pop", "nope"))
        assertNull(MusicCatalog.subgenre("unknown", "pop-indie"))
        assertEquals("forest", MusicCatalog.normalizeCoverColorId(null))
        assertEquals("forest", MusicCatalog.normalizeCoverColorId("nope"))
        assertEquals("wine", MusicCatalog.normalizeCoverColorId("wine"))
        assertEquals(MusicCatalog.coverColor("forest"), MusicCatalog.coverColor("nope"))
        assertEquals("podcast", MusicCatalog.parseTrackKindId("podcast"))
        assertEquals("song", MusicCatalog.parseTrackKindId("nope"))
        assertEquals("song", MusicCatalog.parseTrackKindId(null))
    }

    @Test
    fun `fixture data mirrors the RN baselines and stays offline`() {
        assertEquals(MusicBrowseTab.RECOMMENDATIONS, MusicFixture.initialTab(FloraShellFixture.Music))
        assertEquals(
            MusicBrowseTab.MY_MUSIC,
            MusicFixture.initialTab(FloraShellFixture.MusicMyMusic),
        )
        assertEquals(
            MusicBrowseTab.MY_MUSIC,
            MusicFixture.initialTab(FloraShellFixture.MusicMyMusicLibrary),
        )
        assertTrue(MusicFixture.isFixtureMode(FloraShellFixture.Music))
        assertTrue(MusicFixture.isFixtureMode(FloraShellFixture.MusicGenreError))
        assertFalse(MusicFixture.isFixtureMode(FloraShellFixture.None))

        assertTrue(MusicFixture.hubTracks(FloraShellFixture.Music).isEmpty())
        assertTrue(MusicFixture.hubTracks(FloraShellFixture.MusicMyMusic).isEmpty())
        assertEquals(3, MusicFixture.hubTracks(FloraShellFixture.MusicMyMusicLibrary).size)
        assertTrue(MusicFixture.hubPlaylists(FloraShellFixture.Music).isEmpty())
        assertEquals(2, MusicFixture.hubPlaylists(FloraShellFixture.MusicMyMusicLibrary).size)

        val genrePage = MusicFixture.genrePage("pop", null)!!
        assertEquals("Поп", genrePage.genre.title)
        assertEquals(0, genrePage.genre.trackCount)
        assertEquals(8, genrePage.genre.subgenres.size)
        assertEquals("Инди-поп", genrePage.genre.subgenres.first().title)
        assertEquals(2, genrePage.collections.size)
        assertTrue(genrePage.collections.all { it.tracks.isEmpty() })
        assertNull(genrePage.activeSubgenre)
        assertNull(MusicFixture.genrePage("unknown", null))
        assertNull(MusicFixture.genrePage("pop", "unknown"))
        val subgenrePage = MusicFixture.genrePage("pop", "pop-indie")!!
        assertEquals("Инди-поп", subgenrePage.activeSubgenre?.title)
        assertEquals("Поп", subgenrePage.genre.title)
        assertEquals(
            "Синти-поп",
            MusicFixture.genrePage("pop", "pop-synth")?.activeSubgenre?.title,
        )

        val artist = MusicFixture.artist(MusicFixture.ArtistUuid)!!
        assertEquals("Аврора", artist.displayName)
        assertEquals(2, artist.tracksCount)
        assertEquals(2, MusicFixture.artistTracks(MusicFixture.ArtistUuid).size)
        assertEquals("Моно", MusicFixture.artist(MusicFixture.MonoArtistUuid)?.displayName)
        assertNull(MusicFixture.artist("unknown"))
        assertTrue(MusicFixture.artistTracks("unknown").isEmpty())

        val favorites = MusicFixture.playlist(MusicFixture.PlaylistFavoritesId)!!
        assertEquals("Избранное", favorites.title)
        assertEquals(1, favorites.tracks?.size)
        assertTrue(favorites.canDelete)
        val road = MusicFixture.playlist(MusicFixture.PlaylistRoadId)!!
        assertEquals("В дорогу", road.title)
        assertEquals(2, road.tracks?.size)
        assertNull(MusicFixture.playlist("unknown"))

        assertEquals(listOf("Ночной город"), MusicFixture.searchTracks("ноч").map { it.title })
        assertEquals(
            listOf("Ночной город", "Первый свет"),
            MusicFixture.searchTracks("аврора").map { it.title },
        )
        assertEquals(listOf("Тихий дождь"), MusicFixture.searchTracks("дожд").map { it.title })
        assertTrue(MusicFixture.searchTracks("  ").isEmpty())
        assertTrue(MusicFixture.searchTracks("zzz").isEmpty())
        assertTrue(MusicFixture.flowTracks(null, null).isEmpty())
        assertTrue(MusicFixture.flowTracks("pop", "pop-indie").isEmpty())
    }

    @Test
    fun `mobile music i18n keys are present in the generated catalog`() {
        assertEquals(1086, FloraI18nKeys.ALL_KEYS.size)
        val musicKeys = listOf(
            "mobile.music.title",
            "mobile.music.tab.recommendations",
            "mobile.music.tab.my_music",
            "mobile.music.flow.title",
            "mobile.music.flow.subtitle",
            "mobile.music.flow.empty",
            "mobile.music.flow.start_error",
            "mobile.music.genres",
            "mobile.music.playlists",
            "mobile.music.create",
            "mobile.music.creating",
            "mobile.music.playlist_name_placeholder",
            "mobile.music.playlist_create_error",
            "mobile.music.search_placeholder",
            "mobile.music.searching",
            "mobile.music.search_error",
            "mobile.music.search_empty",
            "mobile.music.tracks",
            "mobile.music.tracks_empty",
            "mobile.music.track_count",
            "mobile.music.track_count_short",
            "mobile.music.track_delete_title",
            "mobile.music.track_delete_confirm",
            "mobile.music.add_track",
            "mobile.music.artists",
            "mobile.music.mini_player.hide",
            "mobile.music_genre.title",
            "mobile.music_genre.load_error",
            "mobile.music_genre.flow_title",
            "mobile.music_genre.recommendations",
            "mobile.music_genre.subgenres",
            "mobile.music_subgenre.title",
            "mobile.music_subgenre.load_error",
            "mobile.music_subgenre.flow_title",
            "mobile.music_subgenre.recommendations",
            "mobile.music_artist.title",
            "mobile.music_artist.load_error",
            "mobile.music_artist.listen",
            "mobile.music_artist.recommendations",
            "mobile.music_playlist.title",
            "mobile.music_playlist.load_error",
            "mobile.music_playlist.delete_title",
            "mobile.music_playlist.delete_confirm",
        )
        for (key in musicKeys) {
            assertTrue("$key must exist", key in FloraI18nKeys.ALL_KEYS)
        }
    }
}
