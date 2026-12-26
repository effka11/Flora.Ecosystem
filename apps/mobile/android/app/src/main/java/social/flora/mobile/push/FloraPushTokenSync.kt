package social.flora.mobile.push

import android.content.Context
import social.flora.ffi.FloraApiClient
import social.flora.platform.FloraPushApi
import social.flora.platform.PushTokenRegistrar
import social.flora.platform.PushTokenStore
import social.flora.platform.PushTokenSyncStateStore
import social.flora.platform.SecurePushKeyStore

/**
 * Process-scoped bridge between the debug shell runtime and the platform
 * [PushTokenRegistrar]: stores the FCM token copy, ensures the secure-preview
 * capability for the signed-in owner and syncs `/api/auth/push-token`.
 */
object FloraPushTokenSync {
    @Volatile
    private var cached: PushTokenRegistrar? = null

    fun registrar(context: Context, api: FloraApiClient): PushTokenRegistrar {
        cached?.let { return it }
        val app = context.applicationContext ?: context
        return synchronized(this) {
            cached ?: createRegistrar(app, api).also { cached = it }
        }
    }

    private fun createRegistrar(app: Context, api: FloraApiClient): PushTokenRegistrar {
        val keyStore = SecurePushKeyStore.android(app)
        return PushTokenRegistrar(
            api = FloraPushApi(api),
            tokenStore = PushTokenStore.android(app),
            syncState = PushTokenSyncStateStore.android(app),
            capabilityProvider = { owner -> keyStore.ensure(owner) },
            notificationsAllowed = { FloraPushNotifications.notificationsAllowed(app) },
        )
    }

    suspend fun register(
        context: Context,
        api: FloraApiClient,
        ownerUserUuid: String,
    ): Boolean = registrar(context, api).register(ownerUserUuid)

    suspend fun unregister(context: Context, api: FloraApiClient): Boolean =
        registrar(context, api).unregister()
}
