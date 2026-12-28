package social.flora.mobile.feature.music

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import kotlinx.serialization.Serializable

/** Browse tabs of the music hub (`(tabs)/music/index.tsx`). */
enum class MusicBrowseTab(val key: String) {
    RECOMMENDATIONS("recommendations"),
    MY_MUSIC("myMusic"),
}

/** Wire `TrackArtistCredit`. */
@Immutable
@Serializable
data class MusicArtistCredit(
    val artistUuid: String,
    val displayName: String,
    val joinerBefore: String = "None",
)

/** Wire `MusicTrackDto` / `MusicFlowTrackDto` mapped like RN `mapMusicTrackDto`. */
@Immutable
@Serializable
data class MusicTrack(
    val id: String,
    val title: String,
    val artist: String,
    val artistCredits: List<MusicArtistCredit> = emptyList(),
    val durationMs: Long = 0L,
    val coverColorId: String = MusicCatalog.DEFAULT_COVER_ID,
    val trackKindId: String = MusicCatalog.DEFAULT_TRACK_KIND_ID,
    val hasCoverImage: Boolean = false,
    val scope: String? = null,
    val genreId: String? = null,
    val licenseId: String? = null,
    val tags: String? = null,
    val createdAt: String = "",
    val publishedAt: String? = null,
    val isOwnedByCurrentUser: Boolean = false,
) {
    val coverColor: Color get() = MusicCatalog.coverColor(coverColorId)
}

/** Wire `MusicSubgenreDto`. */
@Immutable
data class MusicSubgenre(
    val id: String,
    val title: String,
    val description: String? = null,
    val trackCount: Int = 0,
)

/** Wire `MusicGenreDto`. */
@Immutable
data class MusicGenre(
    val id: String,
    val title: String,
    val description: String? = null,
    val trackCount: Int = 0,
    val subgenres: List<MusicSubgenre> = emptyList(),
)

/** Wire `MusicGenreCollectionDto`. */
@Immutable
data class MusicGenreCollection(
    val id: String,
    val title: String,
    val tracks: List<MusicTrack> = emptyList(),
)

/** Wire `MusicGenrePageDto`. */
@Immutable
data class MusicGenrePage(
    val genre: MusicGenre,
    val activeSubgenre: MusicSubgenre? = null,
    val collections: List<MusicGenreCollection> = emptyList(),
)

/** Wire `MusicArtistDetailDto`. */
@Immutable
data class MusicArtist(
    val artistUuid: String,
    val displayName: String,
    val linkedUserUuid: String? = null,
    val createdByUserUuid: String = "",
    val tracksCount: Int = 0,
    val hasCoverImage: Boolean = false,
)

/** Wire `PagedMusicTracksDto`. */
@Immutable
data class PagedMusicTracks(
    val tracks: List<MusicTrack>,
    val totalCount: Int,
    val page: Int,
    val pageSize: Int,
)

/** Wire `MusicPlaylistDetailDto` (with tracks) and summary (tracks == null). */
@Immutable
@Serializable
data class MusicPlaylist(
    val id: String,
    val title: String,
    val trackCount: Int = 0,
    val kind: String = "system",
    val variant: String = "",
    val canDelete: Boolean = false,
    val coverColorId: String = MusicCatalog.DEFAULT_COVER_ID,
    val tracks: List<MusicTrack>? = null,
) {
    val coverColor: Color get() = MusicCatalog.coverColor(coverColorId)
}

/** Player queue entry (`PlayerTrack` of `stores/music_store.ts`). */
@Immutable
data class MusicPlayerTrack(
    val id: String,
    val title: String,
    val artist: String,
    val durationMs: Long,
    val coverColor: Color,
    val hasCoverImage: Boolean = false,
)

/** Player queue state mirroring `stores/music_store.ts`. */
data class MusicQueueState(
    val queue: List<MusicPlayerTrack> = emptyList(),
    val currentIndex: Int = -1,
    val playing: Boolean = false,
    val sourceId: String? = null,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val seekRequestMs: Long? = null,
    val loadMore: (suspend () -> List<MusicPlayerTrack>)? = null,
) {
    val current: MusicPlayerTrack? get() = queue.getOrNull(currentIndex)
}

/** Flow card wave result (`MusicFlowWaveDto`). */
@Immutable
data class MusicFlowWave(
    val tracks: List<MusicTrack>,
    val generatedAt: String = "",
    val expiresAt: String = "",
)
