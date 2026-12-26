package social.flora.mobile.feature.music

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Process-scoped music playback store mirroring RN `stores/music_store.ts`.
 * Every screen and the mini-player read the same [state]; nothing touches the
 * network or media output — fixture and device runs exercise queue controls.
 */
object MusicPlayback {
    var state: MusicQueueState by mutableStateOf(MusicQueueState())
        private set

    fun playQueue(
        tracks: List<MusicPlayerTrack>,
        startIndex: Int = 0,
        sourceId: String? = null,
        loadMore: (suspend () -> List<MusicPlayerTrack>)? = null,
    ) {
        state = musicQueueAfterPlay(tracks, startIndex, sourceId, loadMore)
    }

    fun play() {
        val current = state
        if (current.current != null && !current.playing) state = current.copy(playing = true)
    }

    fun pause() {
        if (state.playing) state = state.copy(playing = false)
    }

    fun togglePlay() {
        state = musicQueueAfterToggle(state)
    }

    suspend fun next() {
        val current = state
        val nextIndex = current.currentIndex + 1
        if (current.queue.getOrNull(nextIndex) != null) {
            state = musicQueueAfterNext(current)
            return
        }
        val loader = current.loadMore
        if (loader == null) {
            state = musicQueueAfterNext(current)
            return
        }
        val more = runCatching { loader() }.getOrDefault(emptyList())
        state = musicQueueAfterNext(state, appended = more)
    }

    fun prev() {
        state = musicQueueAfterPrev(state)
    }

    fun stop() {
        state = musicQueueAfterStop(state)
    }

    fun seek(positionMs: Long) {
        state = musicQueueAfterSeek(state, positionMs)
    }

    fun setProgress(positionMs: Long, durationMs: Long) {
        state = musicQueueAfterProgress(state, positionMs, durationMs)
    }

    fun reset() {
        state = MusicQueueState()
    }
}
