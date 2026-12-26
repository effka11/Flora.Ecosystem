package social.flora.mobile.feature.messages

/**
 * In-memory account password handoff for the v2 provisioning pass
 * (RN `v2_account_password_store.ts`). Password stays in process memory only (TTL), never in
 * storage, logs or UI.
 *
 * A [rememberPending] login password has no owner yet; [bindPending] moves it to the owner-scoped
 * slot exactly once, under the store lock, atomically against [clearAll] (logout) and a second
 * consumer.
 */
internal class FscpV2AccountPasswordStore(
    private val now: () -> Long = { System.currentTimeMillis() },
) {
    private data class Entry(val password: String, val expiresAt: Long)

    private val entries = mutableMapOf<String, Entry>()
    private var pending: Entry? = null

    @Synchronized
    fun set(ownerUserUuid: String, password: String) {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        if (password.trim().isEmpty()) {
            entries.remove(owner)
            return
        }
        entries[owner] = Entry(password = password, expiresAt = now() + TTL_MS)
    }

    @Synchronized
    fun peek(ownerUserUuid: String): String? {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return null
        val entry = entries[owner] ?: return null
        if (entry.expiresAt <= now()) {
            entries.remove(owner)
            return null
        }
        return entry.password
    }

    @Synchronized
    fun clear(ownerUserUuid: String) {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isNotEmpty()) entries.remove(owner)
    }

    @Synchronized
    fun clearAll() {
        entries.clear()
        pending = null
    }

    /** Records the login-proved password awaiting the session owner; a blank value drops it. */
    @Synchronized
    fun rememberPending(password: String) {
        if (password.trim().isEmpty()) {
            pending = null
            return
        }
        pending = Entry(password = password, expiresAt = now() + TTL_MS)
    }

    @Synchronized
    fun clearPending() {
        pending = null
    }

    /** True while a fresh pending login password still awaits its owner. */
    @Synchronized
    fun hasPending(): Boolean = freshPending() != null

    /**
     * Atomically moves a fresh pending password to [ownerUserUuid] once. [guard] runs under the
     * lock right before the take (e.g. the caller's session-identity check), so a logout or new
     * login cannot slip in; when it returns false the pending stays for the correct session.
     * Returns true only for the single winning consumer.
     */
    @Synchronized
    fun bindPending(ownerUserUuid: String, guard: () -> Boolean): Boolean {
        val entry = freshPending() ?: return false
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty() || !guard()) return false
        pending = null
        entries[owner] = entry
        return true
    }

    private fun freshPending(): Entry? {
        val entry = pending ?: return null
        if (entry.expiresAt <= now()) {
            pending = null
            return null
        }
        return entry
    }

    private fun normalizeOwner(ownerUserUuid: String): String =
        ownerUserUuid.trim().lowercase()

    companion object {
        const val TTL_MS: Long = 5 * 60 * 1000L

        /** Process-wide store shared by login, provisioning and the session runtime. */
        val shared: FscpV2AccountPasswordStore = FscpV2AccountPasswordStore()
    }
}
