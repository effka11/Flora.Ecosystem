package social.flora.platform

import android.content.Context
import javax.crypto.Cipher
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import social.flora.ffi.FfiStateSealer
import social.flora.ffi.FloraClientFfiNative

/**
 * AndroidKeyStore-backed sealing for the native FCS-2 store (D1).
 *
 * The Rust core owns the state document and the sealed file layout; Kotlin runs
 * AES-256-GCM with a non-exportable keystore key and binds each blob to its owner
 * as AAD. The directory is `noBackupFilesDir`, so app backup never captures device
 * material. Any seal/unseal failure returns `null` and the native store fails
 * closed instead of starting empty.
 */
object AndroidStateStore : FfiStateSealer {
    private const val KEY_ALIAS = "flora_v2_state_aes_v1"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_BYTES = 12
    private const val TAG_BITS = 128

    @Volatile
    private var configured = false

    fun isConfigured(): Boolean = configured

    /**
     * Injects this sealer into the native FFI bridge and registers the private
     * state directory. Idempotent: `0` once configured, `-1` when the native
     * library is unavailable, otherwise the native status.
     */
    @Synchronized
    fun configure(context: Context): Int {
        if (configured) {
            return 0
        }
        if (!FloraClientFfiNative.available()) {
            return -1
        }
        FloraClientFfiNative.stateSealer = this
        val directory = context.applicationContext.noBackupFilesDir.absolutePath
        val status = FloraClientFfiNative.configureStateStore(directory)
        if (status == 0) {
            configured = true
        }
        return status
    }

    /** Invoked from the JNI shim on a Rust worker thread; `null` fails closed. */
    override fun seal(owner: ByteArray, plaintext: ByteArray): ByteArray? = runCatching {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, secretKey())
        cipher.updateAAD(owner)
        val ciphertext = cipher.doFinal(plaintext)
        val iv = cipher.iv
        ByteArray(iv.size + ciphertext.size).also { sealed ->
            System.arraycopy(iv, 0, sealed, 0, iv.size)
            System.arraycopy(ciphertext, 0, sealed, iv.size, ciphertext.size)
        }
    }.getOrNull()

    /** Invoked from the JNI shim on a Rust worker thread; `null` fails closed. */
    override fun unseal(owner: ByteArray, sealed: ByteArray): ByteArray? {
        if (sealed.size <= IV_BYTES) {
            return null
        }
        return runCatching {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(
                Cipher.DECRYPT_MODE,
                secretKey(),
                GCMParameterSpec(TAG_BITS, sealed.copyOfRange(0, IV_BYTES)),
            )
            cipher.updateAAD(owner)
            cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
        }.getOrNull()
    }

    private fun secretKey(): SecretKey = androidKeystoreAesKey(KEY_ALIAS)
}
