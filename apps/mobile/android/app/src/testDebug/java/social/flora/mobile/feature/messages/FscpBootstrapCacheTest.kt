package social.flora.mobile.feature.messages

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class FscpBootstrapCacheTest {
    private val owner = "11111111-1111-4111-8111-111111111111"
    private val otherOwner = "22222222-2222-4222-8222-222222222222"

    private fun verdict(
        status: FscpBootstrapStatus = FscpBootstrapStatus.READY,
        provisioning: FscpProvisioningState = FscpProvisioningState.Active,
        backup: FscpBackupUiState? = null,
    ) = FscpBootstrapVerdict(status = status, provisioning = provisioning, backup = backup)

    @Test
    fun `get is owner scoped and normalizes the owner key`() {
        var clock = 1_000L
        val cache = FscpBootstrapCache(clock = { clock })
        val first = verdict(backup = FscpBackupUiState.Restored(epochsApplied = 2L))
        val second = verdict(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.Pending,
            backup = FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.backup_unreadable"),
        )

        cache.put(owner, first)
        cache.put(otherOwner, second)

        assertEquals(first.copy(atMs = 1_000L), cache.get(owner))
        assertEquals(first.copy(atMs = 1_000L), cache.get("  " + owner.uppercase() + "  "))
        assertEquals(second.copy(atMs = 1_000L), cache.get(otherOwner))
        assertNull(cache.get("33333333-3333-4333-8333-333333333333"))
        assertNull(cache.get("   "))
    }

    @Test
    fun `verdict expires at the ttl boundary and a miss evicts it`() {
        var clock = 5_000L
        val cache = FscpBootstrapCache(clock = { clock })
        cache.put(owner, verdict())

        clock = 5_000L + FSCP_BOOTSTRAP_CACHE_TTL_MS - 1L
        assertNotNull(cache.get(owner))

        clock = 5_000L + FSCP_BOOTSTRAP_CACHE_TTL_MS
        assertNull(cache.get(owner))

        // The expired entry was dropped, so even rewinding the clock cannot revive it.
        clock = 5_000L
        assertNull(cache.get(owner))

        cache.put(owner, verdict())
        assertNotNull(cache.get(owner))
    }

    @Test
    fun `clear drops verdicts for every owner`() {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        cache.put(owner, verdict())
        cache.put(otherOwner, verdict())
        assertNotNull(cache.get(owner))
        assertNotNull(cache.get(otherOwner))

        cache.clear()

        assertNull(cache.get(owner))
        assertNull(cache.get(otherOwner))
    }

    @Test
    fun `put stores only settled successful verdicts`() {
        val cache = FscpBootstrapCache(clock = { 1_000L })
        val cacheable = listOf(
            verdict(FscpBootstrapStatus.READY, FscpProvisioningState.Active),
            verdict(FscpBootstrapStatus.NEEDS_RESTORE, FscpProvisioningState.AlreadyActive),
            verdict(FscpBootstrapStatus.NEEDS_RESTORE, FscpProvisioningState.Pending),
            verdict(FscpBootstrapStatus.NEEDS_RESTORE, FscpProvisioningState.NeedsBootstrap),
            verdict(FscpBootstrapStatus.READY, FscpProvisioningState.Unavailable),
        )
        for (candidate in cacheable) {
            cache.put(owner, candidate)
            assertEquals(candidate.copy(atMs = 1_000L), cache.get(owner))
        }

        val rejected = listOf(
            verdict(FscpBootstrapStatus.TRANSIENT_ERROR, FscpProvisioningState.Active),
            verdict(FscpBootstrapStatus.READY, FscpProvisioningState.Failed("epoch", "transport")),
            verdict(FscpBootstrapStatus.NEEDS_RESTORE, FscpProvisioningState.PasswordRequired),
            verdict(FscpBootstrapStatus.NEEDS_RESTORE, FscpProvisioningState.Unavailable),
            verdict(FscpBootstrapStatus.WRONG_PASSWORD, FscpProvisioningState.Unavailable),
            verdict(FscpBootstrapStatus.READY, FscpProvisioningState.Unknown),
        )
        for (candidate in rejected) {
            cache.put(owner, verdict())
            assertNotNull(cache.get(owner))
            cache.put(owner, candidate)
            assertNull(cache.get(owner))
        }
    }
}
