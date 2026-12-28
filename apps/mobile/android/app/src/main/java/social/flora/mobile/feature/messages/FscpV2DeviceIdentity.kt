package social.flora.mobile.feature.messages

import android.content.Context
import androidx.core.content.edit
import java.util.Locale
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap

/**
 * Persistent v2 installation identifier (RN `getOrCreateStoredV2DeviceUuid`).
 *
 * The value names the local device of a v2 bootstrap and is not a secret: it must never be used
 * as key material. A canonical stored UUIDv4 is reused lowercased; an absent or malformed value
 * is replaced by a fresh UUIDv4 and written back best-effort, so a failed read or write still
 * yields a usable identifier for the call. The FCS-2 kernel pins UUIDv4 for protocol ids and
 * rejects a v7 device id when the ratchet state backup serializes `initiatorDeviceUuid`.
 */
internal class FscpV2DeviceUuidStore(
    context: Context,
    private val newUuid: () -> String = { UUID.randomUUID().toString() },
) {
    private val prefs = context.applicationContext
        .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    @Synchronized
    fun getOrCreate(): String {
        val stored = runCatching { prefs.getString(KEY_DEVICE_UUID, null) }.getOrNull()
        canonicalFscpV2DeviceUuid(stored.orEmpty())?.let { return it }
        val fresh = newUuid()
        runCatching { prefs.edit { putString(KEY_DEVICE_UUID, fresh) } }
        return fresh
    }

    companion object {
        const val KEY_DEVICE_UUID: String = "flora.fscp.v2.deviceUuid"
        private const val PREFS_NAME: String = "flora_fscp_v2_device"
    }
}

/**
 * Session-scoped map of owner → verified local v2 device id.
 *
 * A restored installation keeps the sealed material of the device it came from while the Kotlin
 * store mints a fresh install id, so a provisioning pass may find a local device id that differs
 * from [installation]. Only an id the pass verified against the trusted local material and the
 * server record is [remember]ed; every other owner keeps the installation fallback in [get].
 * Nothing is persisted, no key is read and the values are not secrets.
 */
internal class FscpV2OwnerDeviceIds(
    private val installation: () -> String,
) {
    private val verified = ConcurrentHashMap<String, String>()

    /** Verified device id of [owner], or the installation id while none was verified. */
    fun get(owner: String): String {
        val normalizedOwner = normalizeFscpV2Id(owner)
        if (normalizedOwner.isNotEmpty()) {
            verified[normalizedOwner]?.let { return it }
        }
        return installation()
    }

    /** Records [deviceUuid] for [owner]; a blank or non-canonical UUIDv4 id is ignored. */
    fun remember(owner: String, deviceUuid: String) {
        val normalizedOwner = normalizeFscpV2Id(owner)
        if (normalizedOwner.isEmpty()) return
        val canonicalDevice = canonicalFscpV2DeviceUuid(deviceUuid) ?: return
        verified[normalizedOwner] = canonicalDevice
    }

    /** Drops every binding so [get] falls back to the installation id again. */
    fun clear() {
        verified.clear()
    }
}

/** Canonical lowercase v4 UUID or `null`; the only device id shape a verified id may take. */
internal fun canonicalFscpV2DeviceUuid(value: String): String? {
    val trimmed = value.trim()
    if (!FSCP_V2_DEVICE_UUID_V4.matches(trimmed)) return null
    return trimmed.lowercase(Locale.ROOT)
}

/** Canonical lowercase 8-4-4-4-12 UUID with the version-4 and RFC 4122 variant digits. */
private val FSCP_V2_DEVICE_UUID_V4 = Regex(
    "^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$",
    RegexOption.IGNORE_CASE,
)
