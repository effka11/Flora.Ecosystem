package social.flora.platform

import java.io.File
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Public account label bound to the verified token session together with its owner.
 * Stored only inside the encrypted [AndroidSessionOwnerStore] blob (AndroidKeyStore
 * AES-GCM, `noBackupFilesDir`), wiped with the token pair and on logout/wipe.
 */
data class StoredSessionIdentity(
    val owner: String,
    val username: String,
    val displayName: String,
    val avatarUuid: String?,
)

/**
 * Owner uuid bound to the encrypted session token pair in `noBackupFilesDir`.
 *
 * The binding is written only after `/me` verified the account for the active
 * token session, survives token rotation (the token file already exists), and
 * is cleared whenever the token pair is cleared or a fresh login stores tokens
 * into an empty store. D1 cold-start hydration uses it as the stable owner for
 * the first frame; a later `/me` mismatch still resets and wipes the cache.
 * The same envelope carries the public account label (username, display name,
 * avatar uuid) so the chrome and cached lists can render before `/me` resolves
 * offline. All failures fail closed to `null` (no hydration, ordinary loading frame).
 */
internal object AndroidSessionOwnerStore {
    private const val KEY_ALIAS = "flora_v2_session_owner_v1"
    private const val FILE_NAME = "flora_v2_session_owner_v1.sealed"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128
    private const val MAX_FIELD_CHARS = 256
    private val AAD = "flora_v2_session_owner_v1".toByteArray(Charsets.UTF_8)
    private val lock = Any()

    fun hasFile(directory: File): Boolean = synchronized(lock) {
        File(directory, FILE_NAME).isFile
    }

    fun load(directory: File): String? = synchronized(lock) {
        loadIdentityLocked(directory)?.owner
    }

    fun loadIdentity(directory: File): StoredSessionIdentity? = synchronized(lock) {
        loadIdentityLocked(directory)
    }

    fun store(directory: File, owner: String) = synchronized(lock) {
        val normalized = normalizeOwner(owner)
        if (normalized == null) {
            clearLocked(directory)
            return
        }
        val existing = loadIdentityLocked(directory)
        val identity = if (existing?.owner == normalized) {
            existing
        } else {
            StoredSessionIdentity(normalized, "", "", null)
        }
        writeLocked(directory, identity)
    }

    fun storeIdentity(directory: File, identity: StoredSessionIdentity) = synchronized(lock) {
        val normalized = normalizeOwner(identity.owner)
        if (normalized == null) {
            clearLocked(directory)
            return
        }
        writeLocked(directory, identity.copy(owner = normalized))
    }

    fun clear(directory: File) = synchronized(lock) {
        clearLocked(directory)
    }

    private fun normalizeOwner(owner: String): String? =
        owner.trim().lowercase().takeIf { it.isNotEmpty() }

    private fun loadIdentityLocked(directory: File): StoredSessionIdentity? {
        val file = File(directory, FILE_NAME)
        if (!file.isFile) return null
        val plain = runCatching {
            decrypt(file.readBytes())
        }.getOrNull() ?: return null
        val lines = String(plain, Charsets.UTF_8).split('\n')
        val owner = normalizeOwner(lines.getOrNull(0).orEmpty()) ?: return null
        return StoredSessionIdentity(
            owner = owner,
            username = lines.getOrNull(1).orEmpty().trim(),
            displayName = lines.getOrNull(2).orEmpty().trim(),
            avatarUuid = lines.getOrNull(3).orEmpty().trim().takeIf { it.isNotEmpty() },
        )
    }

    private fun writeLocked(directory: File, identity: StoredSessionIdentity) {
        val payload = listOf(
            identity.owner,
            identity.username,
            identity.displayName,
            identity.avatarUuid.orEmpty(),
        ).joinToString("\n") { field -> field.replace('\n', ' ').replace('\r', ' ').take(MAX_FIELD_CHARS) }
        val sealed = runCatching {
            encrypt(payload.toByteArray(Charsets.UTF_8))
        }.getOrElse {
            throw IllegalStateException("session owner encrypt failed")
        }
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw IllegalStateException("session owner directory unavailable")
        }
        val target = File(directory, FILE_NAME)
        val temp = File(directory, "$FILE_NAME.${UUID.randomUUID()}.tmp")
        try {
            temp.outputStream().use { output ->
                output.write(sealed)
                output.flush()
            }
            if (!replaceFile(temp, target)) {
                throw IllegalStateException("session owner write failed")
            }
        } catch (error: Exception) {
            temp.delete()
            if (error is IllegalStateException) throw error
            throw IllegalStateException("session owner write failed")
        }
    }

    private fun clearLocked(directory: File) {
        val file = File(directory, FILE_NAME)
        if (file.exists()) file.delete()
    }

    private fun replaceFile(temp: File, target: File): Boolean {
        if (temp.renameTo(target)) return true
        if (target.exists() && !target.delete()) return false
        return temp.renameTo(target)
    }

    private fun encrypt(plain: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, secretKey())
        cipher.updateAAD(AAD)
        val ciphertext = cipher.doFinal(plain)
        val iv = cipher.iv
        return ByteArray(iv.size + ciphertext.size).also { sealed ->
            System.arraycopy(iv, 0, sealed, 0, iv.size)
            System.arraycopy(ciphertext, 0, sealed, iv.size, ciphertext.size)
        }
    }

    private fun decrypt(sealed: ByteArray): ByteArray {
        if (sealed.size <= IV_BYTES) throw IllegalStateException("corrupt owner blob")
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
            Cipher.DECRYPT_MODE,
            secretKey(),
            GCMParameterSpec(TAG_BITS, sealed.copyOfRange(0, IV_BYTES)),
        )
        cipher.updateAAD(AAD)
        return cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
    }

    private fun secretKey(): SecretKey = androidKeystoreAesKey(KEY_ALIAS)
}
