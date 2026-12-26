package social.flora.platform

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.File
import java.security.KeyStore
import java.util.Locale
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Per-installation secure-push preview capability published to the server. */
data class SecurePushCapability(
    val installationUuid: String,
    val previewKeyId: String,
    val publicKeyBase64Url: String,
)

data class GeneratedSecurePushKeyPair(
    val privateKeyBase64Url: String,
    val previewKeyId: String,
    val publicKeyBase64Url: String,
)

interface SecurePushKeyPairGenerator {
    val available: Boolean
    fun generate(): GeneratedSecurePushKeyPair?
}

data class SealedSecret(
    val ciphertextBase64: String,
    val ivBase64: String,
)

interface SecurePushSecretBox {
    fun encrypt(plaintext: ByteArray): SealedSecret?
    fun decrypt(ciphertextBase64: String, ivBase64: String): ByteArray?
}

interface SecurePushPrivateKeyFile {
    fun readLines(): List<String>?
    fun write(ivBase64: String, ciphertextBase64: String)
    fun delete()
}

/** Read seam used by the push notification planner (never logs keys). */
interface SecurePushMaterial {
    fun previewsEnabled(): Boolean
    fun capability(): SecurePushCapability?
    fun ownerUserUuid(): String?
    fun readPrivateKey(): String?
}

/**
 * Bridge to the FSCP native preview library (`libfscp_mobile_ffi.so`), now
 * packaged by `:core:platform` and bound directly through [FscpPreviewNative]'s
 * JNI shim. When the library is absent (or a JVM test runs) the decoder
 * reports unavailable and the planner shows the generic encrypted-message
 * fallback.
 */
internal object PlatformFscpNative {
    val available: Boolean
        get() = FscpPreviewNative.available

    fun generateKeypair(): String? = FscpPreviewNative.generateKeypair()

    fun openPreview(
        envelope: String,
        recipientUserUuid: String,
        installationUuid: String,
        previewKeyId: String,
        privateKeyBase64Url: String,
    ): String? = FscpPreviewNative.openPreview(
        envelope,
        recipientUserUuid,
        installationUuid,
        previewKeyId,
        privateKeyBase64Url,
    )
}

object PlatformFscpPreviewDecoder : SecurePushPreviewDecoder {
    override val available: Boolean
        get() = PlatformFscpNative.available

    override fun openPreview(
        envelope: String,
        recipientUserUuid: String,
        installationUuid: String,
        previewKeyId: String,
        privateKeyBase64Url: String,
    ): String? = PlatformFscpNative.openPreview(
        envelope,
        recipientUserUuid,
        installationUuid,
        previewKeyId,
        privateKeyBase64Url,
    )
}

object PlatformSecurePushKeyGenerator : SecurePushKeyPairGenerator {
    override val available: Boolean
        get() = PlatformFscpNative.available

    override fun generate(): GeneratedSecurePushKeyPair? {
        val raw = PlatformFscpNative.generateKeypair() ?: return null
        return runCatching {
            val obj = Json.parseToJsonElement(raw).jsonObject
            val privateKey = obj.getValue("privateKeyBase64Url").jsonPrimitive.content
            val previewKeyId = obj.getValue("previewKeyId").jsonPrimitive.content
            val publicKey = obj.getValue("publicKeyBase64Url").jsonPrimitive.content
            if (privateKey.isEmpty() || previewKeyId.isEmpty() || publicKey.isEmpty()) {
                return null
            }
            GeneratedSecurePushKeyPair(privateKey, previewKeyId, publicKey)
        }.getOrNull()
    }
}

/**
 * AndroidKeyStore AES-256-GCM sealing for the per-installation preview private
 * key (port of the Expo module `SecurePushKeyStore`). Failures return `null`.
 */
class AndroidKeystoreSecretBox(
    private val keyAlias: String = DEFAULT_KEY_ALIAS,
) : SecurePushSecretBox {
    override fun encrypt(plaintext: ByteArray): SealedSecret? = runCatching {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, secretKey())
        val ciphertext = cipher.doFinal(plaintext)
        SealedSecret(
            ciphertextBase64 = Base64.encodeToString(ciphertext, Base64.NO_WRAP),
            ivBase64 = Base64.encodeToString(cipher.iv, Base64.NO_WRAP),
        )
    }.getOrNull()

    override fun decrypt(ciphertextBase64: String, ivBase64: String): ByteArray? = runCatching {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
            Cipher.DECRYPT_MODE,
            secretKey(),
            GCMParameterSpec(TAG_BITS, Base64.decode(ivBase64, Base64.NO_WRAP)),
        )
        cipher.doFinal(Base64.decode(ciphertextBase64, Base64.NO_WRAP))
    }.getOrNull()

    private fun secretKey(): SecretKey {
        val keyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (keyStore.getKey(keyAlias, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(
                KeyGenParameterSpec.Builder(
                    keyAlias,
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

    companion object {
        const val DEFAULT_KEY_ALIAS = "flora_secure_push_aes_v1"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        private const val TAG_BITS = 128
    }
}

class FileSecurePushPrivateKeyFile(private val file: File) : SecurePushPrivateKeyFile {
    override fun readLines(): List<String>? = runCatching {
        if (!file.exists()) return null
        file.readLines(Charsets.UTF_8)
    }.getOrNull()

    override fun write(ivBase64: String, ciphertextBase64: String) {
        file.writeText("$ivBase64\n$ciphertextBase64", Charsets.UTF_8)
    }

    override fun delete() {
        file.delete()
    }
}

/**
 * Secure push preview key material and per-app presence state (port of the
 * native `SecurePushKeyStore`). Private key bytes live only in
 * `noBackupFilesDir`, sealed with AndroidKeyStore; capability metadata is in
 * SharedPreferences; no key or plaintext is ever logged.
 */
class SecurePushKeyStore(
    private val prefs: PushKeyValueStorage,
    private val privateKeyFile: SecurePushPrivateKeyFile,
    private val secretBox: SecurePushSecretBox,
    private val keyGenerator: SecurePushKeyPairGenerator,
    private val uuidProvider: () -> String = { UUID.randomUUID().toString() },
) : SecurePushMaterial {
    fun ensure(ownerUserUuid: String): SecurePushCapability {
        if (!keyGenerator.available) {
            throw IllegalStateException("FSCP native preview crypto is unavailable")
        }
        val owner = ownerUserUuid.trim().lowercase(Locale.ROOT)
        val existing = capability()
        if (prefs.getString(KEY_OWNER) == owner && existing != null && readPrivateKey() != null) {
            return existing
        }
        clear()
        val generated = keyGenerator.generate()
            ?: throw IllegalStateException("FSCP native preview crypto is unavailable")
        val encrypted = secretBox.encrypt(generated.privateKeyBase64Url.toByteArray(Charsets.UTF_8))
            ?: throw IllegalStateException("secure push key storage is unavailable")
        privateKeyFile.write(encrypted.ivBase64, encrypted.ciphertextBase64)
        val capability = SecurePushCapability(
            installationUuid = uuidProvider(),
            previewKeyId = generated.previewKeyId,
            publicKeyBase64Url = generated.publicKeyBase64Url,
        )
        prefs.putString(KEY_OWNER, owner)
        prefs.putString(KEY_INSTALLATION, capability.installationUuid)
        prefs.putString(KEY_ID, capability.previewKeyId)
        prefs.putString(KEY_PUBLIC, capability.publicKeyBase64Url)
        return capability
    }

    override fun capability(): SecurePushCapability? {
        val installation = prefs.getString(KEY_INSTALLATION) ?: return null
        val keyId = prefs.getString(KEY_ID) ?: return null
        val publicKey = prefs.getString(KEY_PUBLIC) ?: return null
        return SecurePushCapability(installation, keyId, publicKey)
    }

    override fun ownerUserUuid(): String? = prefs.getString(KEY_OWNER)

    override fun readPrivateKey(): String? {
        val parts = privateKeyFile.readLines() ?: return null
        if (parts.size != 2) return null
        val iv = parts[0]
        val encrypted = parts[1]
        val decrypted = runCatching { secretBox.decrypt(encrypted, iv) }.getOrNull() ?: return null
        return runCatching { String(decrypted, Charsets.UTF_8) }.getOrNull()
    }

    override fun previewsEnabled(): Boolean = prefs.getBoolean(KEY_ENABLED, true)

    fun setPreviewsEnabled(enabled: Boolean) {
        prefs.putBoolean(KEY_ENABLED, enabled)
    }

    fun activeConversation(): String? =
        prefs.getString(KEY_ACTIVE_CONVERSATION)
            ?.trim()
            ?.lowercase(Locale.ROOT)
            ?.takeIf { it.isNotEmpty() }

    fun isAppForeground(): Boolean = prefs.getBoolean(KEY_APP_FOREGROUND, false)

    fun setActiveConversation(conversationUuid: String?) {
        val normalized = conversationUuid?.trim()?.lowercase(Locale.ROOT).orEmpty()
        if (normalized.isEmpty()) {
            prefs.remove(KEY_ACTIVE_CONVERSATION)
        } else {
            prefs.putString(KEY_ACTIVE_CONVERSATION, normalized)
        }
    }

    fun setAppForeground(foreground: Boolean) {
        prefs.putBoolean(KEY_APP_FOREGROUND, foreground)
    }

    fun clear() {
        val enabled = previewsEnabled()
        privateKeyFile.delete()
        prefs.clear()
        prefs.putBoolean(KEY_ENABLED, enabled)
    }

    companion object {
        const val PREFS_NAME = "flora_secure_push_v1"
        const val PRIVATE_KEY_FILE = "flora_secure_push_private_v1"
        private const val KEY_OWNER = "owner"
        private const val KEY_INSTALLATION = "installation"
        private const val KEY_ID = "key_id"
        private const val KEY_PUBLIC = "public"
        private const val KEY_ENABLED = "enabled"
        private const val KEY_ACTIVE_CONVERSATION = "active_conversation"
        private const val KEY_APP_FOREGROUND = "app_foreground"

        fun android(context: Context): SecurePushKeyStore {
            val appContext = context.applicationContext ?: context
            return SecurePushKeyStore(
                prefs = SharedPreferencesPushStorage(appContext, PREFS_NAME),
                privateKeyFile = FileSecurePushPrivateKeyFile(
                    File(appContext.noBackupFilesDir, PRIVATE_KEY_FILE),
                ),
                secretBox = AndroidKeystoreSecretBox(),
                keyGenerator = PlatformSecurePushKeyGenerator,
                uuidProvider = { UUID.randomUUID().toString() },
            )
        }
    }
}
