package social.flora.platform

import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

/**
 * Registers the device FCM token with the server (port of the RN
 * `registerPushTokenWithServer` / `unregisterPushTokenFromServer` flow).
 *
 * - Requires notification permission, a stored FCM token and an owner user uuid;
 * - Ensures the per-installation secure-preview capability for the owner;
 * - Skips the POST when token + owner + capability fingerprint is already synced;
 * - Serialises concurrent callers (single-flight) and never logs the token.
 */
class PushTokenRegistrar(
    private val api: PushTokenApi,
    private val tokenStore: PushTokenStore,
    private val syncState: PushTokenSyncStateStore,
    private val capabilityProvider: (String) -> SecurePushCapability? = { null },
    private val notificationsAllowed: () -> Boolean = { true },
    private val syncSchema: String = PushTokenSyncStateStore.SYNC_SCHEMA,
) {
    private val mutex = Mutex()

    suspend fun register(ownerUserUuid: String?): Boolean = mutex.withLock {
        if (!notificationsAllowed()) return false
        val token = tokenStore.get() ?: return false
        val owner = ownerUserUuid?.trim()?.takeIf { it.isNotEmpty() }
        val capability = owner?.let { trimmedOwner ->
            runCatching { capabilityProvider(trimmedOwner) }.getOrNull()
        }
        val fingerprint = PushTokenSyncStateStore.fingerprint(
            schema = syncSchema,
            token = token,
            ownerUserUuid = ownerUserUuid,
            capability = capability,
        )
        if (syncState.isSynced(token, fingerprint)) return true
        val ok = runCatching { api.register(token, capability) }.getOrDefault(false)
        if (ok) {
            syncState.markSynced(token, fingerprint)
        }
        ok
    }

    suspend fun unregister(): Boolean = mutex.withLock {
        val token = tokenStore.get() ?: syncState.syncedToken()
        if (token == null) {
            syncState.clear()
            return true
        }
        val ok = runCatching { api.unregister(token) }.getOrDefault(false)
        if (ok) syncState.clear()
        ok
    }
}
