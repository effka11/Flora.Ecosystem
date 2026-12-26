package social.flora.mobile.feature.music

import java.net.URLEncoder
import kotlinx.serialization.json.JsonObject
import social.flora.ffi.FloraApiClient

/**
 * Music API over the `api.request` proxy. GET paths mirror
 * `packages/flora_client_core/src/api/music.ts`; every method returns null/false
 * on a failed response so screens can render the RN empty/error states.
 */
class MusicApi(private val api: FloraApiClient) {
    suspend fun library(): List<MusicTrack>? = getRows("/api/music/tracks/library") {
        parseMusicLibraryRows(it)
    }

    suspend fun searchTracks(query: String, take: Int = 40, skip: Int = 0): List<MusicTrack>? {
        val trimmed = query.trim()
        if (trimmed.isEmpty()) return emptyList()
        val params = "q=${encode(trimmed)}&skip=$skip&take=$take"
        val result = api.get("/api/music/tracks/search?$params")
        if (!result.isSuccess) return null
        return parseMusicTracksList(result.body)
    }

    suspend fun genreCatalog(): List<MusicGenre>? {
        val result = api.get("/api/music/genres")
        if (!result.isSuccess) return null
        return parseGenreCatalog(result.body)
    }

    suspend fun genrePage(genreId: String, subgenreId: String? = null): MusicGenrePage? {
        val id = genreId.trim()
        if (id.isEmpty()) return null
        val suffix = if (subgenreId.isNullOrEmpty()) {
            ""
        } else {
            "?subgenreId=${encode(subgenreId)}"
        }
        val result = api.get("/api/music/genres/${encode(id)}$suffix")
        if (!result.isSuccess) return null
        return parseMusicGenrePage(result.body)
    }

    suspend fun flowWave(
        take: Int = 12,
        genreId: String? = null,
        subgenreId: String? = null,
        excludeTrackUuids: List<String> = emptyList(),
    ): MusicFlowWave? {
        val query = StringBuilder("take=${maxOf(1, take)}")
        if (!genreId.isNullOrEmpty()) query.append("&genreId=${encode(genreId)}")
        if (!subgenreId.isNullOrEmpty()) query.append("&subgenreId=${encode(subgenreId)}")
        excludeTrackUuids.forEach { query.append("&exclude=${encode(it)}") }
        val result = api.get("/api/music/flow?$query")
        if (!result.isSuccess) return null
        return parseMusicFlowWave(result.body)
    }

    suspend fun playlists(): List<MusicPlaylist>? {
        val result = api.get("/api/music/playlists")
        if (!result.isSuccess) return null
        return parsePlaylistsList(result.body)
    }

    suspend fun playlist(playlistId: String): MusicPlaylist? {
        val id = playlistId.trim()
        if (id.isEmpty()) return null
        val result = api.get("/api/music/playlists/${encode(id)}")
        if (!result.isSuccess) return null
        return parsePlaylistDetail(result.body)
    }

    suspend fun createPlaylist(title: String): String? {
        val trimmed = title.trim()
        if (trimmed.isEmpty()) return null
        val result = api.post(
            "/api/music/playlists",
            JsonObject(mapOf("title" to kotlinx.serialization.json.JsonPrimitive(trimmed))),
        )
        if (!result.isSuccess) return null
        val body = result.body as? JsonObject ?: return null
        for (name in listOf("playlistId", "PlaylistId", "id", "Id")) {
            val value = body[name] as? kotlinx.serialization.json.JsonPrimitive
            if (value != null && value.isString && value.content.isNotEmpty()) return value.content
        }
        return null
    }

    suspend fun deletePlaylist(playlistId: String): Boolean {
        val id = playlistId.trim()
        if (id.isEmpty()) return false
        return api.delete("/api/music/playlists/${encode(id)}").isSuccess
    }

    suspend fun deleteTrack(trackId: String): Boolean {
        val id = trackId.trim()
        if (id.isEmpty()) return false
        return api.delete("/api/music/tracks/${encode(id)}").isSuccess
    }

    suspend fun artists(take: Int? = null): List<MusicArtist>? {
        val suffix = if (take == null) "" else "?take=${maxOf(1, take)}"
        val result = api.get("/api/music/artists$suffix")
        if (!result.isSuccess) return null
        return parseArtistsList(result.body)
    }

    suspend fun searchArtists(query: String, limit: Int? = null): List<MusicArtist>? {
        val params = StringBuilder("q=${encode(query)}")
        if (limit != null) params.append("&limit=${maxOf(1, limit)}")
        val result = api.get("/api/music/artists/search?$params")
        if (!result.isSuccess) return null
        return parseArtistSearch(result.body)
    }

    suspend fun artist(artistUuid: String): MusicArtist? {
        val id = artistUuid.trim()
        if (id.isEmpty()) return null
        val result = api.get("/api/music/artists/${encode(id)}")
        if (!result.isSuccess) return null
        return parseMusicArtist(result.body)
    }

    suspend fun artistTracks(
        artistUuid: String,
        page: Int = 1,
        pageSize: Int = 40,
    ): PagedMusicTracks? {
        val id = artistUuid.trim()
        if (id.isEmpty()) return null
        val resolvedPage = maxOf(1, page)
        val resolvedPageSize = maxOf(1, pageSize)
        val result = api.get(
            "/api/music/artists/${encode(id)}/tracks?page=$resolvedPage&pageSize=$resolvedPageSize",
        )
        if (!result.isSuccess) return null
        return parsePagedMusicTracks(result.body, resolvedPage, resolvedPageSize)
    }

    private suspend fun <T> getRows(
        path: String,
        parse: (kotlinx.serialization.json.JsonElement?) -> T,
    ): T? {
        val result = api.get(path)
        if (!result.isSuccess) return null
        return parse(result.body)
    }

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8")
}
