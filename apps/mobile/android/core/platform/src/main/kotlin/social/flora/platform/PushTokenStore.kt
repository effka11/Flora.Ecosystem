package social.flora.platform

import android.content.Context
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject

/** Small key/value seam so token and dedupe stores are testable on the JVM. */
interface PushKeyValueStorage {
    fun getString(key: String): String?
    fun putString(key: String, value: String)
    fun remove(key: String)
    fun getBoolean(key: String, default: Boolean): Boolean
    fun putBoolean(key: String, value: Boolean)
    fun clear()
}

/** Android SharedPreferences-backed [PushKeyValueStorage]. */
class SharedPreferencesPushStorage(
    context: Context,
    prefsName: String,
) : PushKeyValueStorage {
    private val prefs = context.applicationContext.getSharedPreferences(
        prefsName,
        Context.MODE_PRIVATE,
    )

    override fun getString(key: String): String? = prefs.getString(key, null)

    override fun putString(key: String, value: String) {
        prefs.edit().putString(key, value).apply()
    }

    override fun remove(key: String) {
        prefs.edit().remove(key).apply()
    }

    override fun getBoolean(key: String, default: Boolean): Boolean =
        prefs.getBoolean(key, default)

    override fun putBoolean(key: String, value: Boolean) {
        prefs.edit().putBoolean(key, value).apply()
    }

    override fun clear() {
        prefs.edit().clear().apply()
    }
}

/**
 * Cold-start copy of the FCM registration token (port of the native
 * `PushTokenStore`). The token is a device-scoped identifier, not a secret, and
 * is never logged. Oversized/blank/control-character tokens are rejected by
 * the same normalizer as `push_token_source.ts`.
 */
class PushTokenStore(private val storage: PushKeyValueStorage) {
    fun set(token: String): Boolean {
        val normalized = PushTokenSource.normalize(token) ?: return false
        storage.putString(KEY_TOKEN, normalized)
        return true
    }

    fun get(): String? = PushTokenSource.normalize(storage.getString(KEY_TOKEN))

    fun clear() {
        storage.remove(KEY_TOKEN)
    }

    companion object {
        const val PREFS_NAME = "flora_secure_push_token_v1"
        const val KEY_TOKEN = "fcm_token"

        fun android(context: Context): PushTokenStore =
            PushTokenStore(SharedPreferencesPushStorage(context, PREFS_NAME))
    }
}

/** Dedupe seam for delivered message push ids (port of service `remember`). */
interface PushDedupe {
    fun isDuplicate(key: String): Boolean
    fun remember(key: String)
}

/**
 * Bounded LRU of the last [MAX_ENTRIES] shown message ids. Stored as newline
 * separated ids so ordering stays deterministic across process restarts.
 */
class PushDedupeStore(private val storage: PushKeyValueStorage) : PushDedupe {
    override fun isDuplicate(key: String): Boolean = load().contains(key)

    override fun remember(key: String) {
        val entries = load().toMutableList()
        entries.remove(key)
        entries.add(key)
        val kept = if (entries.size > MAX_ENTRIES) entries.takeLast(MAX_ENTRIES) else entries
        storage.putString(KEY_IDS, kept.joinToString("\n"))
    }

    fun clear() {
        storage.remove(KEY_IDS)
    }

    private fun load(): List<String> =
        storage.getString(KEY_IDS)
            ?.split('\n')
            ?.filter { it.isNotEmpty() }
            ?: emptyList()

    companion object {
        const val MAX_ENTRIES = 128
        const val PREFS_NAME = "flora_secure_push_dedupe"
        const val KEY_IDS = "message_ids"

        fun android(context: Context): PushDedupeStore =
            PushDedupeStore(SharedPreferencesPushStorage(context, PREFS_NAME))
    }
}

/**
 * Token registration sync state (port of the `flora.push.*` SecureStore keys
 * from `push_notifications.ts`): token, fingerprint and the synced marker.
 */
class PushTokenSyncStateStore(private val storage: PushKeyValueStorage) {
    fun isSynced(token: String, fingerprint: String): Boolean =
        storage.getString(KEY_SYNCED) == "1" &&
            storage.getString(KEY_TOKEN) == token &&
            storage.getString(KEY_FINGERPRINT) == fingerprint

    /** Last token recorded as synced (or attempted), used when unregistering. */
    fun syncedToken(): String? =
        PushTokenSource.normalize(storage.getString(KEY_TOKEN))

    fun markSynced(token: String, fingerprint: String) {
        storage.putString(KEY_TOKEN, token)
        storage.putString(KEY_FINGERPRINT, fingerprint)
        storage.putString(KEY_SYNCED, "1")
    }

    fun clear() {
        storage.remove(KEY_TOKEN)
        storage.remove(KEY_FINGERPRINT)
        storage.remove(KEY_SYNCED)
    }

    companion object {
        const val PREFS_NAME = "flora_push_sync_state_v1"
        const val KEY_TOKEN = "flora.push.token"
        const val KEY_SYNCED = "flora.push.serverSynced"
        const val KEY_FINGERPRINT = "flora.push.serverFingerprint"
        const val SYNC_SCHEMA = "secure-push-avatar-v2"

        fun android(context: Context): PushTokenSyncStateStore =
            PushTokenSyncStateStore(SharedPreferencesPushStorage(context, PREFS_NAME))

        /** Deterministic fingerprint matching the RN `JSON.stringify` shape. */
        fun fingerprint(
            schema: String,
            token: String,
            ownerUserUuid: String?,
            capability: SecurePushCapability?,
        ): String = buildJsonObject {
            put("schema", JsonPrimitive(schema))
            put("token", JsonPrimitive(token))
            put(
                "ownerUserUuid",
                ownerUserUuid?.let { JsonPrimitive(it) } ?: JsonNull,
            )
            put("capability", capabilityJson(capability))
        }.toString()

        private fun capabilityJson(capability: SecurePushCapability?): JsonElement {
            if (capability == null) return JsonNull
            return buildJsonObject {
                put("installationUuid", JsonPrimitive(capability.installationUuid))
                put("securePreviewVersion", JsonPrimitive(1))
                put("previewKeyId", JsonPrimitive(capability.previewKeyId))
                put(
                    "previewPublicKeyBase64Url",
                    JsonPrimitive(capability.publicKeyBase64Url),
                )
            }
        }
    }
}
