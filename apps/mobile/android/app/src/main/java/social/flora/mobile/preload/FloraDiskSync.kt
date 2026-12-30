package social.flora.mobile.preload

import java.util.Locale
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import social.flora.mobile.feature.messages.MessagesConversationsPage
import social.flora.mobile.feature.messages.MessagesGroup

/**
 * Bridges the L1 cache and D1 disk snapshots: coalesced write-through on a
 * single IO queue, invalidation deletes, and hydration back into L1 with the
 * snapshot's original timestamp (so `peek` serves the first frame while `fetch`
 * still refreshes stale entries).
 */
internal class FloraDiskSync(
    private val snapshots: FloraDiskSnapshots,
    private val scope: CoroutineScope,
) : FloraDataCacheListener {
    private val owner = AtomicReference<String?>(null)
    private val lock = Any()
    private val pending = LinkedHashMap<String, DiskOp>()
    private val wake = Channel<Unit>(Channel.CONFLATED)

    init {
        scope.launch(Dispatchers.IO) {
            for (ignored in wake) drain()
        }
    }

    fun setOwner(value: String?) {
        val next = value?.trim()?.lowercase(Locale.ROOT)?.takeIf { it.isNotEmpty() }
        val previous = owner.getAndSet(next)
        if (next != null && previous != next) wake.trySend(Unit)
    }

    fun owner(): String? = owner.get()

    override fun onPut(key: String, value: Any) {
        if (snapshotFamilyFor(key) == null) return
        val currentOwner = owner.get()
        synchronized(lock) {
            pending.remove("k:$key")
            pending["k:$key"] = DiskOp.Put(key, value, currentOwner)
        }
        wake.trySend(Unit)
    }

    override fun onInvalidate(key: String) {
        if (snapshotFamilyFor(key) == null) return
        synchronized(lock) {
            pending.remove("k:$key")
            pending["k:$key"] = DiskOp.DeleteKey(key)
        }
        wake.trySend(Unit)
    }

    override fun onInvalidatePrefix(prefix: String) {
        synchronized(lock) {
            val iterator = pending.entries.iterator()
            while (iterator.hasNext()) {
                val (_, op) = iterator.next()
                val key = when (op) {
                    is DiskOp.Put -> op.key
                    is DiskOp.DeleteKey -> op.key
                    else -> null
                }
                if (key != null && key.startsWith(prefix)) iterator.remove()
            }
            pending["p:$prefix"] = DiskOp.DeletePrefix(prefix)
        }
        wake.trySend(Unit)
    }

    /**
     * L1 was cleared (logout, owner reset or host disposal). Pending writes are
     * dropped; disk snapshots are wiped only through [wipe] / the runtime wipe.
     */
    override fun onClear() {
        synchronized(lock) { pending.clear() }
    }

    /** Drops queued writes and wipes every D1 snapshot (logout or owner switch). */
    fun wipe() {
        owner.set(null)
        synchronized(lock) {
            pending.clear()
            pending["clear"] = DiskOp.Clear
        }
        wake.trySend(Unit)
    }

    fun hydrateKeys(cache: FloraDataCache, keys: List<String>, owner: String) {
        for (key in keys) {
            val snapshot = snapshots.read(key, owner) ?: continue
            cache.putAt(key, snapshot.value, snapshot.updatedAt)
        }
    }

    fun hydrateAfterChatList(cache: FloraDataCache, owner: String) {
        val conversations = cache.peek<MessagesConversationsPage>(
            FloraPreloadKeys.MESSAGES_CONVERSATIONS,
        )?.items.orEmpty()
        val groups = cache.peek<List<MessagesGroup>>(FloraPreloadKeys.MESSAGES_GROUPS).orEmpty()
        hydrateKeys(cache, FloraSnapshotKeys.threadKeys(conversations, groups), owner)
    }

    fun hydrateDeferred(cache: FloraDataCache, keys: List<String>, owner: String) {
        if (keys.isEmpty()) return
        scope.launch(Dispatchers.IO) {
            runCatching { hydrateKeys(cache, keys, owner) }
        }
    }

    fun hydrateDeferredAfterChatList(cache: FloraDataCache, owner: String) {
        scope.launch(Dispatchers.IO) {
            runCatching { hydrateAfterChatList(cache, owner) }
        }
    }

    /** Hydrates all keys known without a handle (static lists + top threads). */
    fun hydrateDeferredRest(cache: FloraDataCache, owner: String) {
        scope.launch(Dispatchers.IO) {
            runCatching {
                hydrateKeys(cache, FloraSnapshotKeys.staticLists, owner)
                hydrateKeys(cache, discoveredHandleKeys(), owner)
                hydrateAfterChatList(cache, owner)
            }
        }
    }

    /**
     * Handle-scoped keys whose handle is recovered from the indexed snapshots, so
     * cold starts can restore profile/follow/subscription lists before `/me`
     * resolves the signed-in handle (offline starts never reach `/me`).
     */
    private fun discoveredHandleKeys(): List<String> {
        val handles = snapshots.keys().asSequence().mapNotNull { key ->
            when {
                key.startsWith("profile:posts:") -> key.removePrefix("profile:posts:")
                key.startsWith("profile:") -> key.removePrefix("profile:")
                key.startsWith("people:followers:") -> key.removePrefix("people:followers:")
                key.startsWith("people:following:") -> key.removePrefix("people:following:")
                key.startsWith("communities:subscriptions:") ->
                    key.removePrefix("communities:subscriptions:")
                else -> null
            }
        }.filter { it.isNotBlank() }.toSet()
        if (handles.isEmpty()) return emptyList()
        return handles.flatMap(FloraSnapshotKeys::handleKeys).distinct()
    }

    private fun drain() {
        while (true) {
            val batch = synchronized(lock) {
                if (pending.isEmpty()) return
                val ops = pending.values.toList()
                pending.clear()
                ops
            }
            val unresolved = ArrayList<DiskOp.Put>()
            for (op in batch) {
                try {
                    when (op) {
                        is DiskOp.Put -> {
                            val current = owner.get()
                            if (current == null) {
                                if (op.owner == null) unresolved += op
                            } else if (op.owner == null || op.owner == current) {
                                snapshots.put(op.key, op.value, current)
                            }
                        }
                        is DiskOp.DeleteKey -> snapshots.remove(op.key)
                        is DiskOp.DeletePrefix -> snapshots.removePrefix(op.prefix)
                        DiskOp.Clear -> snapshots.clear()
                    }
                } catch (cancelled: CancellationException) {
                    throw cancelled
                } catch (_: Exception) {
                    // Disk failures never surface in UI; the next session retries from the network.
                }
            }
            if (unresolved.isNotEmpty()) {
                synchronized(lock) {
                    for (op in unresolved) {
                        val mapKey = "k:${op.key}"
                        val blockedByPrefix = pending.keys.any { it.startsWith("p:") && op.key.startsWith(it.removePrefix("p:")) }
                        if (mapKey !in pending && !blockedByPrefix && "clear" !in pending) {
                            pending[mapKey] = op
                        }
                    }
                }
                return
            }
        }
    }

    private sealed interface DiskOp {
        data class Put(val key: String, val value: Any, val owner: String?) : DiskOp
        data class DeleteKey(val key: String) : DiskOp
        data class DeletePrefix(val prefix: String) : DiskOp
        data object Clear : DiskOp
    }
}
