package social.flora.mobile.feature.music

import kotlin.math.roundToLong
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import social.flora.i18n.FloraStrings
import social.flora.i18n.format

/** RN `formatMusicDuration`: rounded seconds as `m:ss`. */
internal fun formatMusicDuration(durationMs: Long): String {
    val totalSeconds = (maxOf(0L, durationMs).toDouble() / 1000.0).roundToLong()
    val minutes = totalSeconds / 60
    val seconds = totalSeconds % 60
    return "$minutes:${seconds.toString().padStart(2, '0')}"
}

internal fun musicTrackCount(count: Int, strings: FloraStrings): String =
    strings.format("mobile.music.track_count", "count" to count.toString())

internal fun musicTrackCountShort(count: Int, strings: FloraStrings): String =
    strings.format("mobile.music.track_count_short", "count" to count.toString())

internal fun musicGenreFlowTitle(title: String, strings: FloraStrings): String =
    strings.format("mobile.music_genre.flow_title", "title" to title)

internal fun musicSubgenreFlowTitle(title: String, strings: FloraStrings): String =
    strings.format("mobile.music_subgenre.flow_title", "title" to title)

internal fun musicPlaylistDeleteConfirm(title: String, strings: FloraStrings): String =
    strings.format("mobile.music_playlist.delete_confirm", "name" to title)

internal fun musicTrackDeleteConfirm(title: String, strings: FloraStrings): String =
    strings.format("mobile.music.track_delete_confirm", "title" to title)

/** RN `scopedSourceId` of `MusicFlowCard`. */
internal fun musicFlowScopedSource(genreId: String?, subgenreId: String?): String = when {
    !subgenreId.isNullOrEmpty() && !genreId.isNullOrEmpty() -> "flow:$genreId:$subgenreId"
    !genreId.isNullOrEmpty() -> "flow:$genreId"
    else -> "flow"
}

internal fun MusicTrack.toPlayerTrack(): MusicPlayerTrack = MusicPlayerTrack(
    id = id,
    title = title,
    artist = artist,
    durationMs = durationMs,
    coverColor = coverColor,
    hasCoverImage = hasCoverImage,
)

internal fun musicTracksToPlayerTracks(tracks: List<MusicTrack>): List<MusicPlayerTrack> =
    tracks.map { it.toPlayerTrack() }

/** RN `playQueue`: selects [startIndex] (or clears current when out of range) and plays. */
internal fun musicQueueAfterPlay(
    tracks: List<MusicPlayerTrack>,
    startIndex: Int = 0,
    sourceId: String? = null,
    loadMore: (suspend () -> List<MusicPlayerTrack>)? = null,
): MusicQueueState {
    val index = if (tracks.getOrNull(startIndex) != null) startIndex else -1
    return MusicQueueState(
        queue = tracks,
        currentIndex = index,
        playing = index >= 0,
        sourceId = sourceId,
        positionMs = 0L,
        durationMs = tracks.getOrNull(index)?.durationMs ?: 0L,
        seekRequestMs = null,
        loadMore = loadMore,
    )
}

internal fun musicQueueAfterPlay(): MusicQueueState = musicQueueAfterPlay(emptyList())

internal fun musicQueueAfterToggle(state: MusicQueueState): MusicQueueState =
    if (state.current == null) state else state.copy(playing = !state.playing)

internal fun musicQueueAfterNext(
    state: MusicQueueState,
    appended: List<MusicPlayerTrack>? = null,
): MusicQueueState {
    val nextIndex = state.currentIndex + 1
    val existing = state.queue.getOrNull(nextIndex)
    if (existing != null) return advanceQueue(state, state.queue, nextIndex)
    if (appended == null) {
        if (state.loadMore == null) {
            // RN clears the current track but keeps the queue and source when no loader exists.
            return state.copy(
                currentIndex = -1,
                playing = false,
                positionMs = 0L,
                durationMs = 0L,
                seekRequestMs = null,
            )
        }
        return state
    }
    if (appended.isEmpty()) return state.copy(playing = false)
    val merged = state.queue + appended
    if (merged.getOrNull(nextIndex) == null) {
        return state.copy(queue = merged, playing = false)
    }
    return advanceQueue(state.copy(queue = merged), merged, nextIndex)
}

private fun advanceQueue(
    state: MusicQueueState,
    queue: List<MusicPlayerTrack>,
    index: Int,
): MusicQueueState {
    val track = queue.getOrNull(index) ?: return state.copy(
        queue = queue,
        currentIndex = -1,
        playing = false,
        positionMs = 0L,
        durationMs = 0L,
        seekRequestMs = null,
    )
    return state.copy(
        queue = queue,
        currentIndex = index,
        playing = true,
        positionMs = 0L,
        durationMs = track.durationMs,
        seekRequestMs = null,
    )
}

internal fun musicQueueAfterPrev(state: MusicQueueState): MusicQueueState {
    if (state.positionMs > 3000L || state.currentIndex <= 0) {
        return state.copy(positionMs = 0L, seekRequestMs = 0L)
    }
    val prevIndex = state.currentIndex - 1
    val track = state.queue.getOrNull(prevIndex)
    return state.copy(
        currentIndex = if (track != null) prevIndex else -1,
        playing = track != null,
        positionMs = 0L,
        durationMs = track?.durationMs ?: 0L,
        seekRequestMs = null,
    )
}

internal fun musicQueueAfterStop(state: MusicQueueState): MusicQueueState = MusicQueueState()

internal fun musicQueueAfterSeek(state: MusicQueueState, positionMs: Long): MusicQueueState {
    val next = maxOf(0L, positionMs)
    return state.copy(positionMs = next, seekRequestMs = next)
}

internal fun musicQueueAfterProgress(
    state: MusicQueueState,
    positionMs: Long,
    durationMs: Long,
): MusicQueueState = state.copy(
    positionMs = maxOf(0L, positionMs),
    durationMs = maxOf(0L, durationMs),
)

// ---- Wire parsers (RN packages/flora_client_core/src/contracts/music.ts + api/music.ts) ----

private fun objectOrEmpty(raw: JsonElement?): JsonObject = raw as? JsonObject ?: JsonObject(emptyMap())

private fun JsonObject.readStr(vararg names: String): String? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) return primitive.content
    }
    return null
}

private fun JsonObject.readNum(vararg names: String): Long? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        if (primitive.isString) continue
        val number = primitive.content.toDoubleOrNull() ?: continue
        if (number.isFinite()) return number.roundToLong()
    }
    return null
}

private fun JsonObject.readNumInt(vararg names: String): Int? =
    readNum(*names)?.toInt()

private fun JsonObject.readBool(vararg names: String): Boolean? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonNull) continue
        val primitive = value as? JsonPrimitive ?: continue
        primitive.booleanOrNull?.let { return it }
    }
    return null
}

private fun JsonObject.readArray(vararg names: String): JsonArray? {
    for (name in names) {
        val value = this[name] ?: continue
        if (value is JsonArray) return value
    }
    return null
}

private val TrackArtistJoiners: Set<String> =
    setOf("And", "Ft", "Vs", "Prod", "Mix", "Remix", "Edit", "Pres")

private fun parseTrackArtistJoiner(raw: String?): String =
    if (raw != null && raw in TrackArtistJoiners) raw else "None"

private fun parseTrackArtistCredit(raw: JsonElement?): MusicArtistCredit? {
    val obj = raw as? JsonObject ?: return null
    val artistUuid = obj.readStr("artistUuid", "ArtistUuid")?.takeIf { it.isNotEmpty() } ?: return null
    return MusicArtistCredit(
        artistUuid = artistUuid,
        displayName = obj.readStr("displayName", "DisplayName").orEmpty(),
        joinerBefore = parseTrackArtistJoiner(obj.readStr("joinerBefore", "JoinerBefore")),
    )
}

private fun parseTrackArtistCredits(raw: JsonElement?): List<MusicArtistCredit> {
    val array = raw as? JsonArray ?: return emptyList()
    return array.mapNotNull { parseTrackArtistCredit(it) }
}

/** RN `parseMusicTrack` + `mapMusicTrackDto` defaults. */
internal fun parseMusicTrack(raw: JsonElement?): MusicTrack? {
    val obj = raw as? JsonObject ?: return null
    val trackUuid = obj.readStr("trackUuid", "TrackUuid")?.takeIf { it.isNotEmpty() } ?: return null
    val coverColorId = obj.readStr("coverColorId", "CoverColorId")?.takeIf { it.isNotEmpty() }
        ?: MusicCatalog.DEFAULT_COVER_ID
    val title = obj.readStr("title", "Title")?.takeIf { it.isNotEmpty() } ?: "Трек"
    val artist = obj.readStr("artistDisplay", "ArtistDisplay")?.takeIf { it.isNotEmpty() }
        ?: "Неизвестный исполнитель"
    return MusicTrack(
        id = trackUuid,
        title = title,
        artist = artist,
        artistCredits = parseTrackArtistCredits(obj["artistCredits"] ?: obj["ArtistCredits"]),
        durationMs = obj.readNum("durationMs", "DurationMs") ?: 0L,
        coverColorId = coverColorId,
        trackKindId = MusicCatalog.parseTrackKindId(obj.readStr("trackKindId", "TrackKindId")),
        hasCoverImage = obj.readBool("hasCoverImage", "HasCoverImage") ?: false,
        scope = if (obj.readStr("scope", "Scope") == "platform") "platform" else "personal",
        genreId = obj.readStr("genreId", "GenreId")?.takeIf { it.isNotEmpty() },
        licenseId = obj.readStr("licenseId", "LicenseId")?.takeIf { it.isNotEmpty() },
        tags = obj.readStr("tags", "Tags")?.takeIf { it.isNotEmpty() },
        createdAt = obj.readStr("createdAt", "CreatedAt").orEmpty(),
        publishedAt = obj.readStr("publishedAt", "PublishedAt")?.takeIf { it.isNotEmpty() },
        isOwnedByCurrentUser = obj.readBool("isOwnedByCurrentUser", "IsOwnedByCurrentUser") ?: false,
    )
}

/** RN `parseMusicTracksList`: bare JSON array only. */
internal fun parseMusicTracksList(raw: JsonElement?): List<MusicTrack> {
    val array = raw as? JsonArray ?: return emptyList()
    return array.mapNotNull { parseMusicTrack(it) }
}

/** RN `apiGetMusicLibrary`: array or `{items|Items|tracks|Tracks}` wrapper. */
internal fun parseMusicLibraryRows(raw: JsonElement?): List<MusicTrack> {
    val array = when (raw) {
        is JsonArray -> raw
        is JsonObject -> raw.readArray("items", "Items", "tracks", "Tracks") ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parseMusicTrack(it) }
}

/** RN `parseMusicSubgenre`. */
internal fun parseMusicSubgenre(raw: JsonElement?): MusicSubgenre? {
    val obj = raw as? JsonObject ?: return null
    val id = obj.readStr("id", "Id", "subgenreId", "SubgenreId")?.takeIf { it.isNotEmpty() } ?: return null
    return MusicSubgenre(
        id = id,
        title = obj.readStr("title", "Title", "name", "Name").orEmpty(),
        description = obj.readStr("description", "Description")?.takeIf { it.isNotEmpty() },
        trackCount = obj.readNumInt("trackCount", "TrackCount") ?: 0,
    )
}

/** RN `parseMusicGenre`. */
internal fun parseMusicGenre(raw: JsonElement?): MusicGenre? {
    val obj = raw as? JsonObject ?: return null
    val id = obj.readStr("id", "Id", "genreId", "GenreId")?.takeIf { it.isNotEmpty() } ?: return null
    val subgenres = obj.readArray("subgenres", "Subgenres")
        ?.mapNotNull { parseMusicSubgenre(it) }
        .orEmpty()
    return MusicGenre(
        id = id,
        title = obj.readStr("title", "Title", "name", "Name").orEmpty(),
        description = obj.readStr("description", "Description")?.takeIf { it.isNotEmpty() },
        trackCount = obj.readNumInt("trackCount", "TrackCount") ?: 0,
        subgenres = subgenres,
    )
}

/** RN `parseMusicGenreCollection`. */
internal fun parseMusicGenreCollection(raw: JsonElement?): MusicGenreCollection? {
    val obj = raw as? JsonObject ?: return null
    val id = obj.readStr("id", "Id", "collectionId", "CollectionId")?.takeIf { it.isNotEmpty() }
        ?: return null
    return MusicGenreCollection(
        id = id,
        title = obj.readStr("title", "Title").orEmpty(),
        tracks = obj.readArray("tracks", "Tracks")?.mapNotNull { parseMusicTrack(it) }.orEmpty(),
    )
}

/** RN `parseMusicGenrePage`. */
internal fun parseMusicGenrePage(raw: JsonElement?): MusicGenrePage? {
    val obj = raw as? JsonObject ?: return null
    val genre = parseMusicGenre(obj["genre"] ?: obj["Genre"] ?: raw) ?: return null
    val active = parseMusicSubgenre(obj["activeSubgenre"] ?: obj["ActiveSubgenre"])
    val collections = obj.readArray("collections", "Collections")
        ?.mapNotNull { parseMusicGenreCollection(it) }
        .orEmpty()
    return MusicGenrePage(genre = genre, activeSubgenre = active, collections = collections)
}

/** RN `apiGetMusicGenreCatalog`: array or `{genres|Genres}`. */
internal fun parseGenreCatalog(raw: JsonElement?): List<MusicGenre> {
    val array = when (raw) {
        is JsonArray -> raw
        is JsonObject -> raw.readArray("genres", "Genres") ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parseMusicGenre(it) }
}

/** RN `apiGetMusicFlowWave`. */
internal fun parseMusicFlowWave(raw: JsonElement?): MusicFlowWave {
    val obj = objectOrEmpty(raw)
    val tracks = obj.readArray("tracks", "Tracks")?.mapNotNull { parseMusicTrack(it) }.orEmpty()
    return MusicFlowWave(
        tracks = tracks,
        generatedAt = obj.readStr("generatedAt", "GeneratedAt").orEmpty(),
        expiresAt = obj.readStr("expiresAt", "ExpiresAt").orEmpty(),
    )
}

/** RN `parseMusicArtist`. */
internal fun parseMusicArtist(raw: JsonElement?): MusicArtist? {
    val obj = raw as? JsonObject ?: return null
    val artistUuid = obj.readStr("artistUuid", "ArtistUuid")?.takeIf { it.isNotEmpty() } ?: return null
    return MusicArtist(
        artistUuid = artistUuid,
        displayName = obj.readStr("displayName", "DisplayName").orEmpty(),
        linkedUserUuid = obj.readStr("linkedUserUuid", "LinkedUserUuid")?.takeIf { it.isNotEmpty() },
        createdByUserUuid = obj.readStr("createdByUserUuid", "CreatedByUserUuid").orEmpty(),
        tracksCount = obj.readNumInt("tracksCount", "TracksCount") ?: 0,
        hasCoverImage = obj.readBool("hasCoverImage", "HasCoverImage") ?: false,
    )
}

/** RN `apiGetMusicArtists`: array or `{artists|Artists}`. */
internal fun parseArtistsList(raw: JsonElement?): List<MusicArtist> {
    val array = when (raw) {
        is JsonArray -> raw
        is JsonObject -> raw.readArray("artists", "Artists") ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parseMusicArtist(it) }
}

/** RN `apiSearchMusicArtists`: array or `{artists|Artists|results|Results}`. */
internal fun parseArtistSearch(raw: JsonElement?): List<MusicArtist> {
    val array = when (raw) {
        is JsonArray -> raw
        is JsonObject -> raw.readArray("artists", "Artists", "results", "Results") ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parseMusicArtist(it) }
}

/** RN `parsePagedMusicTracks`. */
internal fun parsePagedMusicTracks(
    raw: JsonElement?,
    fallbackPage: Int,
    fallbackPageSize: Int,
): PagedMusicTracks {
    val obj = raw as? JsonObject
    val rows = when {
        raw is JsonArray -> raw
        obj != null -> obj.readArray("tracks", "Tracks").orEmpty()
        else -> JsonArray(emptyList())
    }
    val tracks = rows.mapNotNull { parseMusicTrack(it) }
    return PagedMusicTracks(
        tracks = tracks,
        totalCount = obj?.readNumInt("totalCount", "TotalCount")?.takeIf { it != 0 } ?: tracks.size,
        page = obj?.readNumInt("page", "Page")?.takeIf { it != 0 } ?: fallbackPage,
        pageSize = obj?.readNumInt("pageSize", "PageSize")?.takeIf { it != 0 } ?: fallbackPageSize,
    )
}

private fun parsePlaylistSummaryObject(obj: JsonObject): MusicPlaylist? {
    val id = obj.readStr("id", "Id")?.takeIf { it.isNotEmpty() } ?: return null
    val kindRaw = obj.readStr("kind", "Kind")
    val coverColorId = obj.readStr("coverColorId", "CoverColorId")?.takeIf { it.isNotEmpty() }
        ?: MusicCatalog.DEFAULT_COVER_ID
    return MusicPlaylist(
        id = id,
        title = obj.readStr("title", "Title")?.takeIf { it.isNotEmpty() } ?: "Плейлист",
        trackCount = obj.readNumInt("trackCount", "TrackCount") ?: 0,
        kind = if (kindRaw == "user") "user" else "system",
        variant = obj.readStr("variant", "Variant").orEmpty(),
        canDelete = obj.readBool("canDelete", "CanDelete") ?: false,
        coverColorId = coverColorId,
        tracks = null,
    )
}

/** RN `parsePlaylistSummary`. */
internal fun parsePlaylistSummary(raw: JsonElement?): MusicPlaylist? {
    val obj = raw as? JsonObject ?: return null
    return parsePlaylistSummaryObject(obj)
}

/** RN `parsePlaylistDetail`. */
internal fun parsePlaylistDetail(raw: JsonElement?): MusicPlaylist? {
    val obj = raw as? JsonObject ?: return null
    val summary = parsePlaylistSummaryObject(obj) ?: return null
    val tracks = obj.readArray("tracks", "Tracks")?.mapNotNull { parseMusicTrack(it) }.orEmpty()
    return summary.copy(tracks = tracks)
}

/** RN `apiGetMusicPlaylists`: array or `{playlists|Playlists}`. */
internal fun parsePlaylistsList(raw: JsonElement?): List<MusicPlaylist> {
    val array = when (raw) {
        is JsonArray -> raw
        is JsonObject -> raw.readArray("playlists", "Playlists") ?: return emptyList()
        else -> return emptyList()
    }
    return array.mapNotNull { parsePlaylistSummary(it) }
}
