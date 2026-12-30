package social.flora.mobile.feature.messages

import android.content.Context
import androidx.core.content.edit

/**
 * Persistent per-owner set of legacy `fscp1:` wire hashes that cannot be opened on a v2 device.
 *
 * Only the exact wire hash (`historyWireHashV2`) is stored, never the wire itself, plaintext or a
 * key: the same hash is already the server-side history backup index. The verdict survives process
 * restarts so an unrecoverable legacy row is never looked up or decrypted again; logout / account
 * wipe clears it.
 */
internal interface FscpLegacyUnreadableStore {
    fun contains(ownerUserUuid: String, wireHash: String): Boolean

    fun add(ownerUserUuid: String, wireHash: String)

    fun clear(ownerUserUuid: String? = null)
}

/**
 * App-private SharedPreferences implementation of [FscpLegacyUnreadableStore].
 *
 * One boolean entry per `(owner, wireHash)`; the owner set is loaded once per process into memory,
 * so repeated checks are O(1) and every new mark is a single async preference write. Every storage
 * failure degrades to an empty set and never breaks message rendering.
 */
internal class FscpAndroidLegacyUnreadableStore(
    context: Context,
) : FscpLegacyUnreadableStore {
    private val appContext = context.applicationContext ?: context
    private val prefs by lazy {
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
    }
    private val lock = Any()
    private val loaded = mutableMapOf<String, MutableSet<String>>()

    private fun normalizeOwner(ownerUserUuid: String): String =
        normalizeHistoryBackupOwner(ownerUserUuid)

    private fun key(owner: String, wireHash: String): String = "$KEY_PREFIX$owner:$wireHash"

    private fun ownerPrefix(owner: String): String = "$KEY_PREFIX$owner:"

    private fun ownerSetLocked(owner: String): MutableSet<String> =
        loaded.getOrPut(owner) {
            val prefix = ownerPrefix(owner)
            try {
                prefs.all.keys
                    .asSequence()
                    .filter { it.startsWith(prefix) }
                    .map { it.substring(prefix.length) }
                    .filter { it.isNotEmpty() }
                    .toMutableSet()
            } catch (_: Exception) {
                mutableSetOf()
            }
        }

    override fun contains(ownerUserUuid: String, wireHash: String): Boolean {
        val owner = normalizeOwner(ownerUserUuid)
        val hash = wireHash.trim()
        if (owner.isEmpty() || hash.isEmpty()) return false
        return synchronized(lock) { ownerSetLocked(owner).contains(hash) }
    }

    override fun add(ownerUserUuid: String, wireHash: String) {
        val owner = normalizeOwner(ownerUserUuid)
        val hash = wireHash.trim()
        if (owner.isEmpty() || hash.isEmpty()) return
        val added = synchronized(lock) { ownerSetLocked(owner).add(hash) }
        if (!added) return
        try {
            prefs.edit { putBoolean(key(owner, hash), true) }
        } catch (_: Exception) {
            // Best-effort: the in-memory verdict still holds for this process.
        }
    }

    override fun clear(ownerUserUuid: String?) {
        if (ownerUserUuid == null) {
            synchronized(lock) { loaded.clear() }
            try {
                val keys = prefs.all.keys.filter { it.startsWith(KEY_PREFIX) }
                prefs.edit {
                    for (key in keys) remove(key)
                }
            } catch (_: Exception) {
                // Best-effort cleanup.
            }
            return
        }
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        synchronized(lock) { loaded.remove(owner) }
        try {
            val prefix = ownerPrefix(owner)
            val keys = prefs.all.keys.filter { it.startsWith(prefix) }
            prefs.edit {
                for (key in keys) remove(key)
            }
        } catch (_: Exception) {
            // Best-effort cleanup.
        }
    }

    companion object {
        private const val PREFS_NAME = "flora_fscp_legacy_unreadable"
        private const val KEY_PREFIX = "flora.fscp.v1.unreadable."
    }
}
