package social.flora.mobile.feature.messages

import android.content.Context
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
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
        return try {
            val raw = prefs.getString(itemKey(owner), null)
            if (raw.isNullOrEmpty()) return null
            val sealed = Json.parseToJsonElement(raw) as? JsonObject ?: run {
                prefs.edit().remove(itemKey(owner)).apply()
                forgetOwner(owner)
                return null
            }
            val iv = (sealed["iv"] as? JsonPrimitive)?.takeIf { it.isString }?.content
            val ciphertext = (sealed["ciphertext"] as? JsonPrimitive)?.takeIf { it.isString }?.content
            val plaintext = if (iv != null && ciphertext != null) {
                secretBox.decrypt(ciphertext, iv)
            } else {
                null
            }
            val material = plaintext?.let { bytes ->
                parseHistoryBackupKeyMaterialV2(
                    Json.parseToJsonElement(String(bytes, Charsets.UTF_8)),
                )
            }
            if (material == null) {
                prefs.edit().remove(itemKey(owner)).apply()
                forgetOwner(owner)
                return null
            }
            material
        } catch (_: Exception) {
            null
        }
    }

    override fun save(ownerUserUuid: String, material: FscpHistoryBackupKeyMaterial) {
        val owner = normalizeOwner(ownerUserUuid)
        val parsed = parseHistoryBackupKeyMaterialV2(material.toJson()) ?: return
        if (owner.isEmpty()) return
        try {
            val sealed = secretBox.encrypt(parsed.toJson().toString().toByteArray(Charsets.UTF_8))
                ?: return
            val value = buildJsonObject {
                put("iv", sealed.ivBase64)
                put("ciphertext", sealed.ciphertextBase64)
            }.toString()
            prefs.edit().putString(itemKey(owner), value).apply()
            rememberOwner(owner)
        } catch (_: Exception) {
            // Best-effort: the in-memory key still works for this process.
        }
    }

    override fun clear(ownerUserUuid: String) {
        val owner = normalizeOwner(ownerUserUuid)
        if (owner.isEmpty()) return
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
