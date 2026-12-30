package social.flora.mobile.feature.messages

/** Lifetime of one settled bootstrap verdict in the process-local cache. */
internal const val FSCP_BOOTSTRAP_CACHE_TTL_MS: Long = 60_000L

/** One settled bootstrap verdict; [atMs] is stamped by [FscpBootstrapCache.put]. */
internal data class FscpBootstrapVerdict(
    val status: FscpBootstrapStatus,
    val provisioning: FscpProvisioningState,
    val backup: FscpBackupUiState? = null,
    val atMs: Long = 0L,
)

/**
 * True when a refresh verdict is a settled success worth reusing across screens.
 *
 * Failed, transient and password-prompt outcomes stay uncached so the next controller retries a
 * full pass instead of replaying a stale refusal.
 */
internal fun fscpBootstrapVerdictCacheable(
    status: FscpBootstrapStatus,
    provisioning: FscpProvisioningState,
): Boolean = when (provisioning) {
    FscpProvisioningState.Active,
    FscpProvisioningState.AlreadyActive,
    FscpProvisioningState.Pending,
    FscpProvisioningState.NeedsBootstrap,
    -> status != FscpBootstrapStatus.TRANSIENT_ERROR
    FscpProvisioningState.Unavailable -> status == FscpBootstrapStatus.READY
    else -> false
}

/**
 * Process-local owner-keyed cache of settled FSCP bootstrap verdicts.
 *
 * A fresh entry lets a new controller (list/thread screen) skip `resolve` and provisioning until
 * the TTL expires; wipe and explicit actions clear or replace the entry. Thread-safe; the clock
 * is injectable for tests.
 */
internal class FscpBootstrapCache(
    private val clock: () -> Long = { System.nanoTime() / 1_000_000L },
    private val ttlMs: Long = FSCP_BOOTSTRAP_CACHE_TTL_MS,
) {
    private val lock = Any()
    private val verdicts = mutableMapOf<String, FscpBootstrapVerdict>()

    fun get(ownerUserUuid: String): FscpBootstrapVerdict? {
        val owner = normalizeCacheOwner(ownerUserUuid)
        if (owner.isEmpty()) return null
        val now = clock()
        synchronized(lock) {
            val verdict = verdicts[owner] ?: return null
            val age = now - verdict.atMs
            if (age < 0L || age >= ttlMs) {
                verdicts.remove(owner)
                return null
            }
            return verdict
        }
    }

    fun put(ownerUserUuid: String, verdict: FscpBootstrapVerdict) {
        val owner = normalizeCacheOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        synchronized(lock) {
            if (!fscpBootstrapVerdictCacheable(verdict.status, verdict.provisioning)) {
                verdicts.remove(owner)
                return
            }
            verdicts[owner] = verdict.copy(atMs = clock())
        }
    }

    fun clear() {
        synchronized(lock) { verdicts.clear() }
    }

    private fun normalizeCacheOwner(ownerUserUuid: String): String =
        ownerUserUuid.trim().lowercase()
}
