package social.flora.mobile.feature.music

import java.util.Locale
import social.flora.mobile.shell.FloraShellFixture

/**
 * Deterministic preview data for the five music surfaces:
 * - `music` / `music_my_music` reproduce the RN hub baselines (recommendations
 *   and my-music empty states);
 * - `music_my_music_library` adds playlists and tracks for track deletion and
 *   queue smoke runs;
 * - `music_genre` / `music_subgenre` mirror the RN genre data kept in the
 *   original capture log (Поп with 0 tracks, subgenres, two empty collections;
 *   Инди-поп subgenre);
 * - `music_artist` / `music_playlist` use the fixture-upstream artist/track
 *   data because RN baselines were not captured for them;
 * - `*_error` fixtures render the RN load-error states.
 *
 * Fixture mode never performs network calls; real paths load the same DTOs
 * through [MusicApi].
 */
object MusicFixture {
    const val GenrePopId: String = "pop"
    const val SubgenreIndiePopId: String = "pop-indie"
    const val ArtistUuid: String = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
    const val ArtistLinkedUserUuid: String = "11111111-1111-4111-8111-111111111111"
    const val MonoArtistUuid: String = "dddddddd-dddd-4ddd-8ddd-dddddddddddd"
    const val PlaylistFavoritesId: String = "playlist-favorites"
    const val PlaylistRoadId: String = "playlist-road"

    const val ArtistName: String = "Аврора"
    const val PlaylistTitle: String = "Избранное"
    const val TrackNightCityId: String = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
    const val TrackFirstLightId: String = "eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee"
    const val TrackQuietRainId: String = "cccccccc-cccc-4ccc-8ccc-cccccccccccc"

    val nightCity: MusicTrack = MusicTrack(
        id = TrackNightCityId,
        title = "Ночной город",
        artist = ArtistName,
        artistCredits = listOf(MusicArtistCredit(ArtistUuid, ArtistName)),
        durationMs = 225000L,
        coverColorId = "wine",
        scope = "platform",
    )

    val firstLight: MusicTrack = MusicTrack(
        id = TrackFirstLightId,
        title = "Первый свет",
        artist = ArtistName,
        artistCredits = listOf(MusicArtistCredit(ArtistUuid, ArtistName)),
        durationMs = 241000L,
        coverColorId = "forest",
        scope = "platform",
    )

    val quietRain: MusicTrack = MusicTrack(
        id = TrackQuietRainId,
        title = "Тихий дождь",
        artist = "Моно",
        artistCredits = listOf(MusicArtistCredit(MonoArtistUuid, "Моно")),
        durationMs = 198000L,
        coverColorId = "slate",
        scope = "platform",
    )

    val allTracks: List<MusicTrack> = listOf(nightCity, firstLight, quietRain)

    private val favoritesPlaylist: MusicPlaylist = MusicPlaylist(
        id = PlaylistFavoritesId,
        title = PlaylistTitle,
        trackCount = 1,
        kind = "user",
        variant = "grid",
        canDelete = true,
        coverColorId = "wine",
    )

    private val roadPlaylist: MusicPlaylist = MusicPlaylist(
        id = PlaylistRoadId,
        title = "В дорогу",
        trackCount = 2,
        kind = "user",
        variant = "grid",
        canDelete = true,
        coverColorId = "dusk",
    )

    fun isFixtureMode(fixture: FloraShellFixture): Boolean = fixture in setOf(
        FloraShellFixture.Music,
        FloraShellFixture.MusicMyMusic,
        FloraShellFixture.MusicMyMusicLibrary,
        FloraShellFixture.MusicGenre,
        FloraShellFixture.MusicGenreError,
        FloraShellFixture.MusicSubgenre,
        FloraShellFixture.MusicSubgenreError,
        FloraShellFixture.MusicArtist,
        FloraShellFixture.MusicArtistError,
        FloraShellFixture.MusicPlaylist,
        FloraShellFixture.MusicPlaylistError,
    )

    fun initialTab(fixture: FloraShellFixture): MusicBrowseTab = when (fixture) {
        FloraShellFixture.MusicMyMusic,
        FloraShellFixture.MusicMyMusicLibrary,
        -> MusicBrowseTab.MY_MUSIC

        else -> MusicBrowseTab.RECOMMENDATIONS
    }

    fun hubTracks(fixture: FloraShellFixture): List<MusicTrack> =
        if (fixture == FloraShellFixture.MusicMyMusicLibrary) {
            listOf(nightCity, quietRain, firstLight)
        } else {
            emptyList()
        }

    fun hubPlaylists(fixture: FloraShellFixture): List<MusicPlaylist> =
        if (fixture == FloraShellFixture.MusicMyMusicLibrary) {
            listOf(favoritesPlaylist, roadPlaylist)
        } else {
            emptyList()
        }

    fun searchTracks(query: String): List<MusicTrack> {
        val needle = query.trim().lowercase(Locale.ROOT)
        if (needle.isEmpty()) return emptyList()
        return allTracks.filter { track ->
            track.title.lowercase(Locale.ROOT).contains(needle) ||
                track.artist.lowercase(Locale.ROOT).contains(needle)
        }
    }

    /** Genre page built from the static taxonomy; two empty collections as in the RN capture. */
    fun genrePage(genreId: String?, subgenreId: String?): MusicGenrePage? {
        val genreOption = MusicCatalog.genre(genreId?.takeIf { it.isNotEmpty() } ?: GenrePopId)
            ?: return null
        val subgenreOptions = MusicCatalog.subgenres[genreOption.id].orEmpty()
        val subgenres = subgenreOptions.map { MusicSubgenre(it.id, it.title) }
        val active = subgenreId?.takeIf { it.isNotEmpty() }?.let { id ->
            subgenres.firstOrNull { it.id.equals(id, ignoreCase = true) }
        }
        if (!subgenreId.isNullOrEmpty() && active == null) return null
        return MusicGenrePage(
            genre = MusicGenre(
                id = genreOption.id,
                title = genreOption.title,
                trackCount = 0,
                subgenres = subgenres,
            ),
            activeSubgenre = active,
            collections = listOf(
                MusicGenreCollection(id = "popular", title = "Популярное", tracks = emptyList()),
                MusicGenreCollection(id = "new", title = "Новое", tracks = emptyList()),
            ),
        )
    }

    fun artist(artistUuid: String?): MusicArtist? {
        val id = artistUuid?.takeIf { it.isNotEmpty() } ?: ArtistUuid
        return when (id) {
            ArtistUuid -> MusicArtist(
                artistUuid = ArtistUuid,
                displayName = ArtistName,
                linkedUserUuid = ArtistLinkedUserUuid,
                createdByUserUuid = ArtistLinkedUserUuid,
                tracksCount = 2,
                hasCoverImage = false,
            )

            MonoArtistUuid -> MusicArtist(
                artistUuid = MonoArtistUuid,
                displayName = "Моно",
                createdByUserUuid = ArtistLinkedUserUuid,
                tracksCount = 1,
                hasCoverImage = false,
            )

            else -> null
        }
    }

    fun artistTracks(artistUuid: String?): List<MusicTrack> {
        val id = artistUuid?.takeIf { it.isNotEmpty() } ?: ArtistUuid
        return when (id) {
            ArtistUuid -> listOf(nightCity, firstLight)
            MonoArtistUuid -> listOf(quietRain)
            else -> emptyList()
        }
    }

    fun playlist(playlistId: String?): MusicPlaylist? {
        val id = playlistId?.takeIf { it.isNotEmpty() } ?: PlaylistFavoritesId
        return when (id) {
            PlaylistFavoritesId -> favoritesPlaylist.copy(tracks = listOf(nightCity))
            PlaylistRoadId -> roadPlaylist.copy(tracks = listOf(quietRain, firstLight))
            else -> null
        }
    }

    /** Fixture flow waves stay empty so the RN «Поток пока пуст.» state is reachable. */
    fun flowTracks(genreId: String?, subgenreId: String?): List<MusicTrack> = emptyList()
}
