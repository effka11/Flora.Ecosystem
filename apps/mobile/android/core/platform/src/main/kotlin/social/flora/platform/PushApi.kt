package social.flora.platform

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import social.flora.ffi.FloraApiClient

/** Seam for the server push-token API (`POST/DELETE /api/auth/push-token`). */
interface PushTokenApi {
    suspend fun register(token: String, capability: SecurePushCapability?): Boolean
    suspend fun unregister(token: String): Boolean
}

/** Request bodies mirroring `packages/flora_client_core/src/api/push.ts`. */
object PushTokenPayloads {
    const val PATH = "/api/auth/push-token"
    const val PLATFORM_ANDROID = "android"
    const val PLATFORM_IOS = "ios"
    const val PROVIDER_FCM = "fcm"
    const val PROVIDER_APNS = "apns"
    const val SECURE_PREVIEW_VERSION = 1

    fun registerBody(
        token: String,
        platform: String = PLATFORM_ANDROID,
        provider: String = PROVIDER_FCM,
        capability: SecurePushCapability? = null,
    ): JsonObject = buildJsonObject {
        put("token", token)
        put("platform", platform)
        put("provider", provider)
        if (capability != null) {
            put("installationUuid", capability.installationUuid)
            put("securePreviewVersion", SECURE_PREVIEW_VERSION)
            put("previewKeyId", capability.previewKeyId)
            put("previewPublicKeyBase64Url", capability.publicKeyBase64Url)
        }
    }

    fun unregisterBody(token: String): JsonObject = buildJsonObject {
        put("token", token)
    }
}

/** [PushTokenApi] over the authenticated `api.request` proxy. */
class FloraPushApi(
    private val api: FloraApiClient,
    private val platform: String = PushTokenPayloads.PLATFORM_ANDROID,
) : PushTokenApi {
    private val provider: String =
        if (platform == PushTokenPayloads.PLATFORM_IOS) {
            PushTokenPayloads.PROVIDER_APNS
        } else {
            PushTokenPayloads.PROVIDER_FCM
        }

    override suspend fun register(token: String, capability: SecurePushCapability?): Boolean {
        val body = PushTokenPayloads.registerBody(
            token = token,
            platform = platform,
            provider = provider,
            capability = capability,
        )
        return api.post(PushTokenPayloads.PATH, body).isSuccess
    }

    override suspend fun unregister(token: String): Boolean =
        api.delete(PushTokenPayloads.PATH, PushTokenPayloads.unregisterBody(token)).isSuccess
}
