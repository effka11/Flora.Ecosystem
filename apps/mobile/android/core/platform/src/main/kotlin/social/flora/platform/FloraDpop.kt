package social.flora.platform

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyInfo
import android.security.keystore.KeyProperties
import java.math.BigInteger
import java.security.KeyFactory
import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.MessageDigest
import java.security.PrivateKey
import java.security.PublicKey
import java.security.Signature
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec

/** DPoP P-256 public key coordinates, each 32 big-endian bytes encoded base64url. */
data class DpopPublicKey(val x: String, val y: String)

/** DPoP failure identified by a stable code; the message repeats the code only. */
class DpopException(val code: String) : Exception(code)

private const val KEY_ALIAS = "social.flora.dpop.v1"
private const val ANDROID_KEY_STORE = "AndroidKeyStore"
private const val CURVE_NAME = "secp256r1"
private const val COORDINATE_LENGTH_BYTES = 32
private const val SIGNATURE_ALGORITHM = "SHA256withECDSA"
private const val HASH_ALGORITHM = "SHA-256"

/** Platform keystore access for [DpopKeyStoreCache]; internal so JVM tests can supply a fake. */
internal interface DpopKeyStoreAccess {
    fun loadKeyStore(): KeyStore

    fun getEntry(keyStore: KeyStore, alias: String): KeyStore.Entry?

    fun containsAlias(keyStore: KeyStore, alias: String): Boolean

    fun deleteEntry(keyStore: KeyStore, alias: String)

    fun generateKeyPair(): KeyPair

    /** Whether [entry] lives in StrongBox; `false` for test and TEE-backed entries. */
    fun isStrongBoxBacked(entry: KeyStore.Entry): Boolean = false
}

private object AndroidKeyStoreAccess : DpopKeyStoreAccess {
    override fun loadKeyStore(): KeyStore =
        KeyStore.getInstance(ANDROID_KEY_STORE).apply { load(null) }

    override fun getEntry(keyStore: KeyStore, alias: String): KeyStore.Entry? =
        keyStore.getEntry(alias, null)

    override fun containsAlias(keyStore: KeyStore, alias: String): Boolean =
        keyStore.containsAlias(alias)

    override fun deleteEntry(keyStore: KeyStore, alias: String) {
        keyStore.deleteEntry(alias)
    }

    override fun isStrongBoxBacked(entry: KeyStore.Entry): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return false
        }
        return try {
            val privateKey = (entry as? KeyStore.PrivateKeyEntry)?.privateKey ?: return false
            val factory = KeyFactory.getInstance(privateKey.algorithm, ANDROID_KEY_STORE)
            val info = factory.getKeySpec(privateKey, KeyInfo::class.java) as? KeyInfo ?: return false
            info.securityLevel == KeyProperties.SECURITY_LEVEL_STRONGBOX
        } catch (_: Exception) {
            false
        }
    }

    override fun generateKeyPair(): KeyPair {
        // TEE-backed AndroidKeyStore: StrongBox `initSign` takes 0.3-4.5 s per signature on
        // devices with a secure element, and every authenticated request signs one DPoP proof.
        return try {
            generateTeeKeyPair()
        } catch (_: Exception) {
            throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        }
    }

    private fun generateTeeKeyPair(): KeyPair {
        val generator = KeyPairGenerator.getInstance(
            KeyProperties.KEY_ALGORITHM_EC,
            ANDROID_KEY_STORE,
        )
        val builder = KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec(CURVE_NAME))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(false)
        generator.initialize(builder.build())
        return generator.generateKeyPair()
    }
}

/**
 * Process-wide cache of the AndroidKeyStore DPoP signing pair.
 *
 * Key generation, deletion and cache updates are serialized by [KEY_LOCK]. A cache hit avoids
 * opening AndroidKeyStore; signing and keystore failures clear the cache so the next call
 * reloads or regenerates the pair instead of reusing a stale key.
 */
internal class DpopKeyStoreCache(
    private val access: DpopKeyStoreAccess,
) {
    // Key generation and deletion run on background threads and can overlap; the OS keystore
    // keeps one entry per alias, so replacing a key while another call signs would break the pair.
    private val KEY_LOCK = Any()

    private var cachedPrivateKey: PrivateKey? = null
    private var cachedPublicCoordinates: DpopPublicKey? = null

    fun isAvailable(): Boolean = try {
        access.loadKeyStore()
        true
    } catch (_: Exception) {
        false
    }

    fun ensureKey(): DpopPublicKey = synchronized(KEY_LOCK) {
        cachedPublicCoordinates?.let { return@synchronized it }
        val keyPair = try {
            loadKeyPairOrGenerate()
        } catch (error: Exception) {
            clearCacheLocked()
            throw error
        }
        val coordinates = try {
            publicCoordinates(keyPair.public)
        } catch (error: Exception) {
            clearCacheLocked()
            throw error
        }
        cachedPrivateKey = keyPair.private
        cachedPublicCoordinates = coordinates
        coordinates
    }

    fun sign(signingInput: String): String {
        if (signingInput.isEmpty()) {
            throw DpopException(FloraDpop.ERROR_INVALID_INPUT)
        }
        val loadedKey = try {
            loadPrivateKey()
        } catch (error: Exception) {
            clearCache()
            throw error
        }
        val privateKey = loadedKey ?: run {
            clearCache()
            throw DpopException(FloraDpop.ERROR_KEY_MISSING)
        }
        val der = try {
            val signature = Signature.getInstance(SIGNATURE_ALGORITHM)
            signature.initSign(privateKey)
            signature.update(signingInput.toByteArray(Charsets.UTF_8))
            signature.sign()
        } catch (_: Exception) {
            clearCache()
            throw DpopException(FloraDpop.ERROR_SIGNING_FAILED)
        }
        return FloraDpop.encodeBase64Url(der)
    }

    fun deleteKey(): Boolean = synchronized(KEY_LOCK) {
        clearCacheLocked()
        val keyStore = try {
            access.loadKeyStore()
        } catch (_: Exception) {
            return@synchronized false
        }
        val existed = try {
            access.containsAlias(keyStore, KEY_ALIAS)
        } catch (_: Exception) {
            return@synchronized false
        }
        if (!existed) {
            return@synchronized false
        }
        try {
            access.deleteEntry(keyStore, KEY_ALIAS)
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun loadPrivateKey(): PrivateKey? = synchronized(KEY_LOCK) {
        cachedPrivateKey?.let { return@synchronized it }
        val keyStore = try {
            access.loadKeyStore()
        } catch (_: Exception) {
            throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        }
        val entry = try {
            access.getEntry(keyStore, KEY_ALIAS)
        } catch (_: Exception) {
            throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        }
        val privateKeyEntry = entry as? KeyStore.PrivateKeyEntry ?: return@synchronized null
        val privateKey = privateKeyEntry.privateKey
        cachedPrivateKey = privateKey
        // Seed coordinates only for a pair ensureKey itself accepts, so a later ensureKey
        // never serves coordinates of an entry it would otherwise replace.
        val publicKey = privateKeyEntry.certificate?.publicKey
        if (privateKey.algorithm == KeyProperties.KEY_ALGORITHM_EC && publicKey is ECPublicKey) {
            try {
                cachedPublicCoordinates = publicCoordinates(publicKey)
            } catch (_: Exception) {
                // Coordinates belong to ensureKey; sign only needs the private key.
            }
        }
        privateKey
    }

    private fun loadKeyPairOrGenerate(): KeyPair {
        val keyStore = try {
            access.loadKeyStore()
        } catch (_: Exception) {
            throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        }
        val entry = try {
            access.getEntry(keyStore, KEY_ALIAS)
        } catch (_: Exception) {
            null
        }
        if (entry is KeyStore.PrivateKeyEntry) {
            val publicKey = entry.certificate?.publicKey
            if (entry.privateKey.algorithm == KeyProperties.KEY_ALGORITHM_EC &&
                publicKey is ECPublicKey &&
                !access.isStrongBoxBacked(entry)
            ) {
                return KeyPair(publicKey, entry.privateKey)
            }
            // The alias holds a non-P-256 pair or a legacy StrongBox pair whose per-request
            // signature cost blocks the API pool: replace it with a TEE-backed key.
            try {
                access.deleteEntry(keyStore, KEY_ALIAS)
            } catch (_: Exception) {
                throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
            }
        } else if (entry != null) {
            try {
                access.deleteEntry(keyStore, KEY_ALIAS)
            } catch (_: Exception) {
                throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
            }
        }
        return try {
            access.generateKeyPair()
        } catch (error: DpopException) {
            throw error
        } catch (_: Exception) {
            throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        }
    }

    private fun publicCoordinates(publicKey: PublicKey): DpopPublicKey {
        val ecKey = publicKey as? ECPublicKey ?: throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        return DpopPublicKey(
            x = encodeCoordinate(ecKey.w.affineX),
            y = encodeCoordinate(ecKey.w.affineY),
        )
    }

    private fun encodeCoordinate(value: BigInteger): String {
        val raw = value.toByteArray()
        var start = 0
        if (raw.size > COORDINATE_LENGTH_BYTES && raw[0] == 0.toByte()) {
            start = 1
        }
        val significant = raw.size - start
        if (significant <= 0 || significant > COORDINATE_LENGTH_BYTES) {
            throw DpopException(FloraDpop.ERROR_UNAVAILABLE)
        }
        val padded = ByteArray(COORDINATE_LENGTH_BYTES)
        System.arraycopy(raw, start, padded, COORDINATE_LENGTH_BYTES - significant, significant)
        return FloraDpop.encodeBase64Url(padded)
    }

    private fun clearCache() {
        synchronized(KEY_LOCK) { clearCacheLocked() }
    }

    private fun clearCacheLocked() {
        cachedPrivateKey = null
        cachedPublicCoordinates = null
    }
}

/**
 * AndroidKeyStore-backed P-256 device key for DPoP proof signing.
 *
 * The alias is part of the frozen native contract (the same tag is used by
 * iOS). Signatures, hashes and coordinates use base64url without padding,
 * equivalent to `URL_SAFE or NO_WRAP or NO_PADDING` of the original module.
 */
object FloraDpop {
    const val ERROR_UNAVAILABLE = "dpop_unavailable"
    const val ERROR_KEY_MISSING = "dpop_key_missing"
    const val ERROR_SIGNING_FAILED = "dpop_signing_failed"
    const val ERROR_INVALID_INPUT = "dpop_invalid_input"

    private const val BASE64_URL_ALPHABET =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"

    private val keyCache = DpopKeyStoreCache(AndroidKeyStoreAccess)

    fun isAvailable(): Boolean = keyCache.isAvailable()

    /** Creates or reuses the device key pair and returns its public P-256 coordinates. */
    fun ensureKey(): DpopPublicKey = keyCache.ensureKey()

    /** Signs [signingInput] UTF-8 bytes with SHA256withECDSA; returns DER base64url. */
    fun sign(signingInput: String): String = keyCache.sign(signingInput)

    /** SHA-256 of the access token, base64url without padding. */
    fun accessTokenHash(accessToken: String): String {
        if (accessToken.isEmpty()) {
            throw DpopException(ERROR_INVALID_INPUT)
        }
        return hashBase64Url(accessToken)
    }

    /** SHA-256 of [input] UTF-8 bytes, base64url without padding. */
    fun sha256Base64Url(input: String): String {
        if (input.isEmpty()) {
            throw DpopException(ERROR_INVALID_INPUT)
        }
        return hashBase64Url(input)
    }

    /** Deletes the alias; returns `true` when an existing key was removed. */
    fun deleteKey(): Boolean = keyCache.deleteKey()

    private fun hashBase64Url(value: String): String {
        val digest = try {
            MessageDigest.getInstance(HASH_ALGORITHM).digest(value.toByteArray(Charsets.UTF_8))
        } catch (_: Exception) {
            throw DpopException(ERROR_SIGNING_FAILED)
        }
        return encodeBase64Url(digest)
    }

    // Equivalent to android.util.Base64 URL_SAFE or NO_WRAP or NO_PADDING kept as pure
    // Kotlin so hash helpers stay JVM-testable without the framework stub (and API 24 safe).
    /** Base64url without padding; internal so DPoP proof assembly stays JVM-testable. */
    internal fun encodeBase64Url(bytes: ByteArray): String {
        val out = StringBuilder((bytes.size * 4 + 2) / 3)
        var index = 0
        while (index + 3 <= bytes.size) {
            val chunk = ((bytes[index].toInt() and 0xFF) shl 16) or
                ((bytes[index + 1].toInt() and 0xFF) shl 8) or
                (bytes[index + 2].toInt() and 0xFF)
            out.append(BASE64_URL_ALPHABET[(chunk ushr 18) and 0x3F])
            out.append(BASE64_URL_ALPHABET[(chunk ushr 12) and 0x3F])
            out.append(BASE64_URL_ALPHABET[(chunk ushr 6) and 0x3F])
            out.append(BASE64_URL_ALPHABET[chunk and 0x3F])
            index += 3
        }
        when (bytes.size - index) {
            1 -> {
                val chunk = (bytes[index].toInt() and 0xFF) shl 16
                out.append(BASE64_URL_ALPHABET[(chunk ushr 18) and 0x3F])
                out.append(BASE64_URL_ALPHABET[(chunk ushr 12) and 0x3F])
            }
            2 -> {
                val chunk = ((bytes[index].toInt() and 0xFF) shl 16) or
                    ((bytes[index + 1].toInt() and 0xFF) shl 8)
                out.append(BASE64_URL_ALPHABET[(chunk ushr 18) and 0x3F])
                out.append(BASE64_URL_ALPHABET[(chunk ushr 12) and 0x3F])
                out.append(BASE64_URL_ALPHABET[(chunk ushr 6) and 0x3F])
            }
        }
        return out.toString()
    }
}
