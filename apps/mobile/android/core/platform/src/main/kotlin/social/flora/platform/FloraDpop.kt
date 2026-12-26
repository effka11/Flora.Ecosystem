package social.flora.platform

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import java.math.BigInteger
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

/**
 * AndroidKeyStore-backed P-256 device key for DPoP proof signing.
 *
 * The alias is part of the frozen native contract (the same tag is used by
 * iOS). Signatures, hashes and coordinates use base64url without padding,
 * equivalent to `URL_SAFE or NO_WRAP or NO_PADDING` of the original module.
 */
object FloraDpop {
    private const val KEY_ALIAS = "social.flora.dpop.v1"
    private const val ANDROID_KEY_STORE = "AndroidKeyStore"
    private const val CURVE_NAME = "secp256r1"
    private const val COORDINATE_LENGTH_BYTES = 32
    private const val SIGNATURE_ALGORITHM = "SHA256withECDSA"
    private const val HASH_ALGORITHM = "SHA-256"

    const val ERROR_UNAVAILABLE = "dpop_unavailable"
    const val ERROR_KEY_MISSING = "dpop_key_missing"
    const val ERROR_SIGNING_FAILED = "dpop_signing_failed"
    const val ERROR_INVALID_INPUT = "dpop_invalid_input"

    // Key generation and deletion run on background threads and can overlap; the OS keystore
    // keeps one entry per alias, so replacing a key while another call signs would break the pair.
    private val KEY_LOCK = Any()

    private const val BASE64_URL_ALPHABET =
        "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"

    fun isAvailable(): Boolean = try {
        loadKeyStore()
        true
    } catch (_: Exception) {
        false
    }

    /** Creates or reuses the device key pair and returns its public P-256 coordinates. */
    fun ensureKey(): DpopPublicKey = publicCoordinates(ensurePublicKey())

    /** Signs [signingInput] UTF-8 bytes with SHA256withECDSA; returns DER base64url. */
    fun sign(signingInput: String): String {
        if (signingInput.isEmpty()) {
            throw DpopException(ERROR_INVALID_INPUT)
        }
        val privateKey = loadPrivateKey() ?: throw DpopException(ERROR_KEY_MISSING)
        val der = try {
            val signature = Signature.getInstance(SIGNATURE_ALGORITHM)
            signature.initSign(privateKey)
            signature.update(signingInput.toByteArray(Charsets.UTF_8))
            signature.sign()
        } catch (_: Exception) {
            throw DpopException(ERROR_SIGNING_FAILED)
        }
        return encodeBase64Url(der)
    }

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
    fun deleteKey(): Boolean {
        val keyStore = try {
            loadKeyStore()
        } catch (_: Exception) {
            return false
        }
        val existed = try {
            keyStore.containsAlias(KEY_ALIAS)
        } catch (_: Exception) {
            return false
        }
        if (!existed) {
            return false
        }
        return try {
            keyStore.deleteEntry(KEY_ALIAS)
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun loadKeyStore(): KeyStore =
        KeyStore.getInstance(ANDROID_KEY_STORE).apply { load(null) }

    private fun ensurePublicKey(): PublicKey {
        val keyPair = synchronized(KEY_LOCK) { loadKeyPairOrGenerate() }
        return keyPair.public
    }

    private fun loadKeyPairOrGenerate(): KeyPair {
        val keyStore = try {
            loadKeyStore()
        } catch (_: Exception) {
            throw DpopException(ERROR_UNAVAILABLE)
        }
        val entry = try {
            keyStore.getEntry(KEY_ALIAS, null)
        } catch (_: Exception) {
            null
        }
        if (entry is KeyStore.PrivateKeyEntry) {
            val publicKey = entry.certificate?.publicKey
            if (entry.privateKey.algorithm == KeyProperties.KEY_ALGORITHM_EC && publicKey is ECPublicKey) {
                return KeyPair(publicKey, entry.privateKey)
            }
            // The alias belongs to this module but no longer holds a P-256 signing pair.
            try {
                keyStore.deleteEntry(KEY_ALIAS)
            } catch (_: Exception) {
                throw DpopException(ERROR_UNAVAILABLE)
            }
        } else if (entry != null) {
            try {
                keyStore.deleteEntry(KEY_ALIAS)
            } catch (_: Exception) {
                throw DpopException(ERROR_UNAVAILABLE)
            }
        }
        return generateKeyPair()
    }

    private fun generateKeyPair(): KeyPair {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            try {
                return generateKeyPair(strongBox = true)
            } catch (_: Exception) {
                // StrongBox is optional: some devices expose the feature and still refuse the key.
                try {
                    loadKeyStore().deleteEntry(KEY_ALIAS)
                } catch (_: Exception) {
                    // Nothing to clean up when the failed attempt left no alias.
                }
            }
        }
        return try {
            generateKeyPair(strongBox = false)
        } catch (_: Exception) {
            throw DpopException(ERROR_UNAVAILABLE)
        }
    }

    private fun generateKeyPair(strongBox: Boolean): KeyPair {
        val generator = KeyPairGenerator.getInstance(
            KeyProperties.KEY_ALGORITHM_EC,
            ANDROID_KEY_STORE,
        )
        val builder = KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_SIGN)
            .setAlgorithmParameterSpec(ECGenParameterSpec(CURVE_NAME))
            .setDigests(KeyProperties.DIGEST_SHA256)
            .setUserAuthenticationRequired(false)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            builder.setIsStrongBoxBacked(strongBox)
        }
        generator.initialize(builder.build())
        return generator.generateKeyPair()
    }

    private fun publicCoordinates(publicKey: PublicKey): DpopPublicKey {
        val ecKey = publicKey as? ECPublicKey ?: throw DpopException(ERROR_UNAVAILABLE)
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
            throw DpopException(ERROR_UNAVAILABLE)
        }
        val padded = ByteArray(COORDINATE_LENGTH_BYTES)
        System.arraycopy(raw, start, padded, COORDINATE_LENGTH_BYTES - significant, significant)
        return encodeBase64Url(padded)
    }

    private fun loadPrivateKey(): PrivateKey? {
        val keyStore = try {
            loadKeyStore()
        } catch (_: Exception) {
            throw DpopException(ERROR_UNAVAILABLE)
        }
        val entry = try {
            keyStore.getEntry(KEY_ALIAS, null)
        } catch (_: Exception) {
            throw DpopException(ERROR_UNAVAILABLE)
        }
        return (entry as? KeyStore.PrivateKeyEntry)?.privateKey
    }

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
