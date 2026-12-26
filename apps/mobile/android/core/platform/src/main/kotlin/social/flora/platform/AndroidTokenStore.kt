package social.flora.platform

import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.io.File
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * AndroidKeyStore-backed TokenStore for the core session token pair (`ffi_abi.md` §2.5).
 *
 * The core owns the JSON pair (`{"access","refresh","expiresAtMs"}`); this store only encrypts
 * those bytes with AES-256-GCM under a non-exportable keystore key (`flora_v2_session_tokens_v1`)
 * and writes the blob into `noBackupFilesDir`, bound to a fixed owner as AAD. Plaintext never
 * touches disk or logs; a missing file means "absent" (`null`), while a corrupt or undecryptable
 * blob is an error so the core fails closed.
 */
internal object AndroidTokenStore {
    private const val KEY_ALIAS = "flora_v2_session_tokens_v1"
    private const val FILE_NAME = "flora_v2_session_tokens_v1.sealed"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128
    private val AAD = "flora_v2_session_tokens_v1".toByteArray(Charsets.UTF_8)
    private val lock = Any()

    fun load(directory: File): ByteArray? = synchronized(lock) {
        val file = File(directory, FILE_NAME)
        if (!file.exists()) {
            return null
        }
        val sealed = try {
            file.readBytes()
        } catch (_: Exception) {
            throw IllegalStateException("token store read failed")
        }
        if (sealed.size <= IV_BYTES) {
            throw IllegalStateException("token store blob is corrupt")
        }
        try {
            decrypt(sealed)
        } catch (_: Exception) {
            throw IllegalStateException("token store decrypt failed")
        }
    }

    fun store(directory: File, bytes: ByteArray) = synchronized(lock) {
        val sealed = try {
            encrypt(bytes)
        } catch (_: Exception) {
            throw IllegalStateException("token store encrypt failed")
        }
        if (!directory.isDirectory && !directory.mkdirs()) {
            throw IllegalStateException("token store directory unavailable")
        }
        val target = File(directory, FILE_NAME)
        val temp = File(directory, "$FILE_NAME.${UUID.randomUUID()}.tmp")
        try {
            temp.outputStream().use { output ->
                output.write(sealed)
                output.flush()
            }
            if (!temp.renameTo(target)) {
                throw IllegalStateException("token store write failed")
            }
        } catch (error: Exception) {
            temp.delete()
            if (error is IllegalStateException) {
                throw error
            }
            throw IllegalStateException("token store write failed")
        }
    }

    fun clear(directory: File) = synchronized(lock) {
        val file = File(directory, FILE_NAME)
        if (file.exists() && !file.delete()) {
            throw IllegalStateException("token store clear failed")
        }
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
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
            Cipher.DECRYPT_MODE,
            secretKey(),
            GCMParameterSpec(TAG_BITS, sealed.copyOfRange(0, IV_BYTES)),
        )
        cipher.updateAAD(AAD)
        return cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
    }

    private fun secretKey(): SecretKey {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keyStore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(
                    KEY_ALIAS,
                    KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
                )
                    .setKeySize(256)
                    .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                    .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                    .setRandomizedEncryptionRequired(true)
                    .build(),
            )
            generateKey()
        }
    }
}
