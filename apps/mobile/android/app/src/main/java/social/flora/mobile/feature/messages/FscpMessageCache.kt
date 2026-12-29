package social.flora.mobile.feature.messages

/** Per-owner cap of cached opened wires (oldest entries are evicted first). */
internal const val FSCP_MESSAGE_CACHE_MAX_WIRES: Int = 512

/** Per-owner cap of cached terminal previews (oldest entries are evicted first). */
internal const val FSCP_MESSAGE_CACHE_MAX_PREVIEWS: Int = 256

/**
 * True for preview outcomes that are final for one wire and safe to reuse: decrypted content
 * (text/media/voice), a pass-through row, or a closed unavailable/own-other-device verdict.
 *
 * [FscpPreviewUiState.Decrypting] and [FscpPreviewUiState.Failed] stay retryable: they are never
 * cached and never skip a preview request.
 */
internal fun fscpPreviewStateTerminal(state: FscpPreviewUiState): Boolean = when (state) {
    is FscpPreviewUiState.Ready,
    FscpPreviewUiState.Media,
    FscpPreviewUiState.Voice,
    FscpPreviewUiState.Passthrough,
    FscpPreviewUiState.Unavailable,
    FscpPreviewUiState.OwnOtherDevice,
    -> true
    FscpPreviewUiState.Decrypting,
    FscpPreviewUiState.Failed,
    -> false
}

/**
 * Owner-keyed cache of list previews, wires opened by a real receive and legacy wires that are
 * permanently unreadable on a v2 device.
 *
 * Previews and received plaintexts live only in memory, bounded per owner, evicting the oldest
 * entries first. The unreadable set records a closed legacy `fscp1:` verdict shared by both the
 * preview and receive paths and is persisted through [unreadableStore] when one is injected, so an
 * unrecoverable row stays closed across process restarts and is never looked up or decrypted
 * again. The preview store only answers the non-persisting preview path and is never a source for
 * `receiveWire`; the received store is filled only by successful `receiveDm` outcomes. Thread-safe;
 * the owner key is trimmed and lowercased on every access.
 */
internal class FscpMessageCache(
    private val maxWiresPerOwner: Int = FSCP_MESSAGE_CACHE_MAX_WIRES,
    private val maxPreviewsPerOwner: Int = FSCP_MESSAGE_CACHE_MAX_PREVIEWS,
    private val unreadableStore: FscpLegacyUnreadableStore? = null,
) {
    private val lock = Any()
    private val previews = mutableMapOf<String, LinkedHashMap<String, FscpPreviewUiState>>()
    private val received = mutableMapOf<String, LinkedHashMap<String, FscpReceiveUiOutcome.Opened>>()
    private val unreadable = mutableMapOf<String, LinkedHashSet<String>>()

    fun getPreview(ownerUserUuid: String, wire: String): FscpPreviewUiState? {
        val owner = normalizeOwner(ownerUserUuid)
        val key = wireCacheKey(wire)
        if (owner.isEmpty() || key == null) return null
        synchronized(lock) {
            return previews[owner]?.get(key)
        }
    }

    fun putPreview(ownerUserUuid: String, wire: String, state: FscpPreviewUiState) {
        val owner = normalizeOwner(ownerUserUuid)
        val key = wireCacheKey(wire)
        if (owner.isEmpty() || key == null) return
        synchronized(lock) {
            if (!fscpPreviewStateTerminal(state)) {
                val entries = previews[owner] ?: return
                entries.remove(key)
                if (entries.isEmpty()) previews.remove(owner)
                return
            }
            val entries = previews.getOrPut(owner) { LinkedHashMap() }
            entries.remove(key)
            entries[key] = state
            evictOldest(entries, maxPreviewsPerOwner)
            if (entries.isEmpty()) previews.remove(owner)
        }
    }

    fun getReceived(ownerUserUuid: String, wire: String): FscpReceiveUiOutcome.Opened? {
        val owner = normalizeOwner(ownerUserUuid)
        val key = wireCacheKey(wire)
        if (owner.isEmpty() || key == null) return null
        synchronized(lock) {
            return received[owner]?.get(key)
        }
    }

    fun putReceived(ownerUserUuid: String, wire: String, opened: FscpReceiveUiOutcome.Opened) {
        val owner = normalizeOwner(ownerUserUuid)
        val key = wireCacheKey(wire)
        if (owner.isEmpty() || key == null) return
        synchronized(lock) {
            val entries = received.getOrPut(owner) { LinkedHashMap() }
            entries.remove(key)
            entries[key] = opened
            evictOldest(entries, maxWiresPerOwner)
            if (entries.isEmpty()) received.remove(owner)
        }
    }

    /**
     * Terminal preview for the cold list: a cached terminal preview, or the persisted closed
     * legacy-unreadable verdict as [FscpPreviewUiState.Unavailable]. Never touches the network.
     */
    fun getTerminalPreview(ownerUserUuid: String, wire: String): FscpPreviewUiState? =
        getPreview(ownerUserUuid, wire) ?: if (isUnreadable(ownerUserUuid, wire)) {
            FscpPreviewUiState.Unavailable
        } else {
            null
        }

    /** True when [wire] was already closed as permanently unreadable for this owner. */
    fun isUnreadable(ownerUserUuid: String, wire: String): Boolean {
        val owner = normalizeOwner(ownerUserUuid)
        val key = wireCacheKey(wire)
        if (owner.isEmpty() || key == null) return false
        val cached = synchronized(lock) { unreadable[owner]?.contains(key) == true }
        if (cached) return true
        val stored = unreadableStore?.contains(owner, key) == true
        if (stored) rememberUnreadable(owner, key)
        return stored
    }

    /** Closes a legacy wire that can never be opened on this v2 device. */
    fun markUnreadable(ownerUserUuid: String, wire: String) {
        val owner = normalizeOwner(ownerUserUuid)
        val key = wireCacheKey(wire)
        if (owner.isEmpty() || key == null) return
        rememberUnreadable(owner, key)
        unreadableStore?.add(owner, key)
    }

    /** Drops one owner's entries, or every owner's entries when the argument is omitted. */
    fun clear(ownerUserUuid: String? = null) {
        val owner = ownerUserUuid?.let(::normalizeOwner)
        if (ownerUserUuid != null && owner.isNullOrEmpty()) return
        synchronized(lock) {
            if (owner == null) {
                previews.clear()
                received.clear()
                unreadable.clear()
            } else {
                previews.remove(owner)
                received.remove(owner)
                unreadable.remove(owner)
            }
        }
        unreadableStore?.clear(owner)
    }

    private fun rememberUnreadable(owner: String, key: String) {
        synchronized(lock) {
            val entries = unreadable.getOrPut(owner) { LinkedHashSet() }
            entries.remove(key)
            entries.add(key)
            while (entries.size > maxWiresPerOwner) {
                val oldest = entries.firstOrNull() ?: break
                entries.remove(oldest)
            }
            if (entries.isEmpty()) unreadable.remove(owner)
        }
    }

    private fun normalizeOwner(ownerUserUuid: String): String =
        ownerUserUuid.trim().lowercase()

    private fun <V> evictOldest(entries: LinkedHashMap<String, V>, limit: Int) {
        while (entries.size > limit) {
            val oldest = entries.keys.firstOrNull() ?: return
            entries.remove(oldest)
        }
    }
}

private fun wireCacheKey(wire: String): String? {
    val trimmed = wire.trim()
    if (trimmed.isEmpty()) return null
    return try {
        historyWireHashV2(trimmed)
    } catch (_: FscpHistoryBackupException) {
        null
    }
}
