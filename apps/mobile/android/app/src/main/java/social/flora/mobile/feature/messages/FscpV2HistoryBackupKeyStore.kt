package social.flora.mobile.feature.messages

import android.content.Context
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.put
import social.flora.platform.AndroidKeystoreSecretBox
import social.flora.platform.SecurePushSecretBox

/**
 * Per-owner sealed storage for derived history-backup key material
 * (port of `apps/mobile/lib/fscp/v2_history_backup_key_store.ts`).
 *
 * Only the derived key and its KDF block are stored, never the account password and never
 * message plaintext. The Android implementation seals the JSON record with an AndroidKeyStore
 * AES-256-GCM key and keeps the sealed blob in app-private SharedPreferences; a small index
 * lists owners so logout can wipe every cached key. Any failure reads as "no cached key".
 */
internal interface FscpV2HistoryBackupKeyStore {
    fun load(ownerUserUuid: String): FscpHistoryBackupKeyMaterial?
    fun save(ownerUserUuid: String, material: FscpHistoryBackupKeyMaterial)
    fun clear(ownerUserUuid: String)
    fun clearAll()
}

internal class FscpV2AndroidHistoryBackupKeyStore(
    context: Context,
    private val secretBox: SecurePushSecretBox = AndroidKeystoreSecretBox(KEY_ALIAS),
) : FscpV2HistoryBackupKeyStore {
    private val prefs = (context.applicationContext ?: context)
        .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private fun normalizeOwner(ownerUserUuid: String): String =
        normalizeHistoryBackupOwner(ownerUserUuid)

    private fun itemKey(owner: String): String = "$KEY_PREFIX$owner"

    private fun readOwners(): List<String> {
        return try {
            val raw = prefs.getString(OWNERS_INDEX_KEY, null)
            if (raw.isNullOrEmpty()) return emptyList()
            val parsed = Json.parseToJsonElement(raw)
            (parsed as? JsonArray)
                ?.mapNotNull { element ->
                    (element as? JsonPrimitive)?.takeIf { it.isString }?.content?.takeIf { it.isNotEmpty() }
                }
                .orEmpty()
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun writeOwners(owners: List<String>) {
        try {
            if (owners.isEmpty()) {
                prefs.edit().remove(OWNERS_INDEX_KEY).apply()
            } else {
                val encoded = buildJsonArray {
                    owners.distinct().forEach { add(JsonPrimitive(it)) }
                }.toString()
                prefs.edit().putString(OWNERS_INDEX_KEY, encoded).apply()
            }
        } catch (_: Exception) {
            // The index is only needed to wipe every key on logout.
        }
    }

    private fun rememberOwner(owner: String) {
        val owners = readOwners()
        if (owner !in owners) writeOwners(owners + owner)
    }

    private fun forgetOwner(owner: String) {
        val owners = readOwners()
        if (owner in owners) writeOwners(owners.filter { it != owner })
    }

    override fun load(ownerUserUuid: String): FscpHistoryBackupKeyMaterial? {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return null
        val raw = try {
            prefs.getString(itemKey(owner), null)
        } catch (_: Exception) {
            return null
        }
        val result = decideHistoryBackupKeyStoreLoad(owner, raw, secretBox::decrypt)
        return when (result.decision) {
            HistoryBackupKeyStoreLoadDecision.ABSENT,
            HistoryBackupKeyStoreLoadDecision.KEEP_STORED,
            -> null
            HistoryBackupKeyStoreLoadDecision.REMOVE_STORED -> {
                removeStored(owner)
                null
            }
            HistoryBackupKeyStoreLoadDecision.LOADED -> result.material
            HistoryBackupKeyStoreLoadDecision.UPGRADE_LEGACY -> {
                val material = result.material ?: return null
                // Best-effort upgrade of a legacy owner-unbound blob to the owner-bound envelope.
                save(owner, material)
                material
            }
        }
    }

    override fun save(ownerUserUuid: String, material: FscpHistoryBackupKeyMaterial) {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        val plaintext = encodeHistoryBackupKeyStorePlaintext(owner, material) ?: return
        try {
            val sealed = secretBox.encrypt(plaintext) ?: return
            val value = buildJsonObject {
                put("v", ENVELOPE_VERSION)
                put("iv", sealed.ivBase64)
                put("ciphertext", sealed.ciphertextBase64)
            }.toString()
            prefs.edit().putString(itemKey(owner), value).apply()
            rememberOwner(owner)
        } catch (_: Exception) {
            // Best-effort: the in-memory key still works for this process.
        } finally {
            plaintext.fill(0)
        }
    }

    override fun clear(ownerUserUuid: String) {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return
        removeStored(owner)
    }

    private fun removeStored(owner: String) {
        try {
            prefs.edit().remove(itemKey(owner)).apply()
        } catch (_: Exception) {
            // Best-effort cleanup.
        }
        forgetOwner(owner)
    }

    override fun clearAll() {
        try {
            val keys = prefs.all.keys.filter { it.startsWith(KEY_PREFIX) }
            val editor = prefs.edit()
            for (key in keys) editor.remove(key)
            editor.remove(OWNERS_INDEX_KEY)
            editor.apply()
        } catch (_: Exception) {
            // Best-effort cleanup.
        }
    }

    companion object {
        private const val PREFS_NAME = "flora_fscp_v2_history_backup"
        private const val KEY_PREFIX = "flora.fscp.v2.historyKey."
        private const val OWNERS_INDEX_KEY = "flora.fscp.v2.historyKey.owners"
        private const val KEY_ALIAS = "flora_fscp_history_backup_aes_v1"
    }
}

private const val ENVELOPE_VERSION = 2
private const val OWNER_FIELD = "ownerUserUuid"
private const val MATERIAL_FIELD = "keyMaterial"

private fun JsonObject.stringMember(name: String): String? =
    (this[name] as? JsonPrimitive)?.takeIf { it.isString }?.content

internal enum class HistoryBackupKeyStoreLoadDecision {
    /** No sealed record exists for the owner. */
    ABSENT,
    /** Malformed or foreign record: the caller drops it from storage. */
    REMOVE_STORED,
    /** Transient decrypt failure or a newer envelope: the stored record stays intact. */
    KEEP_STORED,
    /** Owner-bound v2 material decoded. */
    LOADED,
    /** Legacy owner-unbound material decoded and ready to re-save as the v2 envelope. */
    UPGRADE_LEGACY,
}

internal data class HistoryBackupKeyStoreLoadResult(
    val decision: HistoryBackupKeyStoreLoadDecision,
    val material: FscpHistoryBackupKeyMaterial? = null,
)

/**
 * Pure state machine behind [FscpV2AndroidHistoryBackupKeyStore.load].
 *
 * The envelope version is inspected before the record shape so a newer envelope (even with an
 * unfamiliar field layout or a non-integer `v`) is preserved instead of being removed as
 * malformed. [decrypt] returns the sealed plaintext bytes or `null` when the keystore is
 * unavailable; a `null` result is transient and keeps the stored blob.
 */
internal fun decideHistoryBackupKeyStoreLoad(
    ownerUserUuid: String,
    raw: String?,
    decrypt: (ciphertextBase64: String, ivBase64: String) -> ByteArray?,
): HistoryBackupKeyStoreLoadResult {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    if (owner.isEmpty() || raw.isNullOrEmpty()) {
        return HistoryBackupKeyStoreLoadResult(HistoryBackupKeyStoreLoadDecision.ABSENT)
    }
    val sealed = try {
        Json.parseToJsonElement(raw) as? JsonObject
    } catch (_: Exception) {
        null
    } ?: return HistoryBackupKeyStoreLoadResult(HistoryBackupKeyStoreLoadDecision.KEEP_STORED)
    val versionElement = sealed["v"]
    val version = (versionElement as? JsonPrimitive)?.takeIf { !it.isString }?.intOrNull
    if (versionElement != null && version != ENVELOPE_VERSION) {
        // A newer or unrecognized envelope stays intact: an older app must not destroy the key.
        return HistoryBackupKeyStoreLoadResult(HistoryBackupKeyStoreLoadDecision.KEEP_STORED)
    }
    val iv = sealed.stringMember("iv")
    val ciphertext = sealed.stringMember("ciphertext")
    if (iv == null || ciphertext == null) {
        return HistoryBackupKeyStoreLoadResult(HistoryBackupKeyStoreLoadDecision.REMOVE_STORED)
    }
    val plaintext = try {
        decrypt(ciphertext, iv)
    } catch (_: Exception) {
        null
    } ?: return HistoryBackupKeyStoreLoadResult(HistoryBackupKeyStoreLoadDecision.KEEP_STORED)
    val material = try {
        decodeHistoryBackupKeyStorePlaintext(
            ownerUserUuid = owner,
            plaintext = plaintext,
            legacy = versionElement == null,
        )
    } finally {
        plaintext.fill(0)
    }
    if (material == null) {
        return HistoryBackupKeyStoreLoadResult(HistoryBackupKeyStoreLoadDecision.REMOVE_STORED)
    }
    return HistoryBackupKeyStoreLoadResult(
        decision = if (versionElement == null) {
            HistoryBackupKeyStoreLoadDecision.UPGRADE_LEGACY
        } else {
            HistoryBackupKeyStoreLoadDecision.LOADED
        },
        material = material,
    )
}

/** Owner-bound plaintext sealed into the keystore blob (v2 envelope). */
internal fun encodeHistoryBackupKeyStorePlaintext(
    ownerUserUuid: String,
    material: FscpHistoryBackupKeyMaterial,
): ByteArray? {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    if (owner.isEmpty()) return null
    val parsed = parseHistoryBackupKeyMaterialV2(material.toJson()) ?: return null
    val envelope = buildJsonObject {
        put(OWNER_FIELD, owner)
        put(MATERIAL_FIELD, parsed.toJson())
    }
    return envelope.toString().toByteArray(Charsets.UTF_8)
}

/**
 * Decodes sealed keystore plaintext for [ownerUserUuid].
 *
 * A v2 envelope must name the same normalized owner; a legacy (owner-unbound) plaintext is the
 * material JSON written before the envelope existed and is accepted for a best-effort upgrade.
 */
internal fun decodeHistoryBackupKeyStorePlaintext(
    ownerUserUuid: String,
    plaintext: ByteArray,
    legacy: Boolean,
): FscpHistoryBackupKeyMaterial? {
    val owner = normalizeHistoryBackupOwner(ownerUserUuid)
    if (owner.isEmpty()) return null
    return try {
        val parsed = Json.parseToJsonElement(String(plaintext, Charsets.UTF_8))
        if (legacy) return parseHistoryBackupKeyMaterialV2(parsed)
        val obj = parsed as? JsonObject ?: return null
        if (obj.size != 2) return null
        val storedOwner = obj.stringMember(OWNER_FIELD) ?: return null
        if (normalizeHistoryBackupOwner(storedOwner) != owner) return null
        parseHistoryBackupKeyMaterialV2(obj[MATERIAL_FIELD])
    } catch (_: Exception) {
        null
    }
}
