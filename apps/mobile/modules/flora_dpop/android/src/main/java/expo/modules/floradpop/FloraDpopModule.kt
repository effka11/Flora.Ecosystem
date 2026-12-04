package expo.modules.floradpop

import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import expo.modules.kotlin.exception.CodedException
import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition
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

// The alias is part of the frozen native contract: the same tag is used by iOS.
private const val KEY_ALIAS = "social.flora.dpop.v1"
private const val ANDROID_KEY_STORE = "AndroidKeyStore"
private const val CURVE_NAME = "secp256r1"
private const val COORDINATE_LENGTH_BYTES = 32
private const val SIGNATURE_ALGORITHM = "SHA256withECDSA"
private const val HASH_ALGORITHM = "SHA-256"

private const val ERROR_UNAVAILABLE = "dpop_unavailable"
private const val ERROR_KEY_MISSING = "dpop_key_missing"
private const val ERROR_SIGNING_FAILED = "dpop_signing_failed"
private const val ERROR_INVALID_INPUT = "dpop_invalid_input"

private val BASE64_URL_FLAGS = Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING

// Key generation and deletion run on Expo's background queue and can overlap; the OS keystore
// keeps one entry per alias, so replacing a key while another call signs would break the pair.
private val KEY_LOCK = Any()

// The message repeats the code: native messages never leave the wrapper, which maps by code only.
private class DpopError(code: String) : CodedException(code, code, null)

class FloraDpopModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("FloraDpop")

    AsyncFunction("isAvailable") {
      isKeyStoreAvailable()
    }

    AsyncFunction("ensureKey") {
      val publicKey = ensurePublicKey()
      publicCoordinates(publicKey)
    }

    AsyncFunction("sign") { signingInput: String ->
      if (signingInput.isEmpty()) {
        throw DpopError(ERROR_INVALID_INPUT)
      }
      mapOf("signatureDer" to signSigningInput(signingInput))
    }

    AsyncFunction("accessTokenHash") { accessToken: String ->
      if (accessToken.isEmpty()) {
        throw DpopError(ERROR_INVALID_INPUT)
      }
      mapOf("hash" to hashBase64Url(accessToken))
    }

    AsyncFunction("sha256Base64Url") { input: String ->
      if (input.isEmpty()) {
        throw DpopError(ERROR_INVALID_INPUT)
      }
      mapOf("hash" to hashBase64Url(input))
    }

    AsyncFunction("deleteKey") {
      deleteKeyEntry()
    }
  }

  private fun isKeyStoreAvailable(): Boolean = try {
    loadKeyStore()
    true
  } catch (error: Exception) {
    false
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
    } catch (error: Exception) {
      throw DpopError(ERROR_UNAVAILABLE)
    }
    val entry = try {
      keyStore.getEntry(KEY_ALIAS, null)
    } catch (error: Exception) {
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
      } catch (error: Exception) {
        throw DpopError(ERROR_UNAVAILABLE)
      }
    } else if (entry != null) {
      try {
        keyStore.deleteEntry(KEY_ALIAS)
      } catch (error: Exception) {
        throw DpopError(ERROR_UNAVAILABLE)
      }
    }
    return generateKeyPair()
  }

  private fun generateKeyPair(): KeyPair {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      try {
        return generateKeyPair(strongBox = true)
      } catch (error: Exception) {
        // StrongBox is optional: some devices expose the feature and still refuse the key.
        try {
          loadKeyStore().deleteEntry(KEY_ALIAS)
        } catch (ignored: Exception) {
          // Nothing to clean up when the failed attempt left no alias.
        }
      }
    }
    return try {
      generateKeyPair(strongBox = false)
    } catch (error: Exception) {
      throw DpopError(ERROR_UNAVAILABLE)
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

  private fun publicCoordinates(publicKey: PublicKey): Map<String, String> {
    val ecKey = publicKey as? ECPublicKey ?: throw DpopError(ERROR_UNAVAILABLE)
    return mapOf(
      "x" to encodeCoordinate(ecKey.w.affineX),
      "y" to encodeCoordinate(ecKey.w.affineY),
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
      throw DpopError(ERROR_UNAVAILABLE)
    }
    val padded = ByteArray(COORDINATE_LENGTH_BYTES)
    System.arraycopy(
      raw,
      start,
      padded,
      COORDINATE_LENGTH_BYTES - significant,
      significant,
    )
    return encodeBase64Url(padded)
  }

  private fun signSigningInput(signingInput: String): String {
    val privateKey = loadPrivateKey() ?: throw DpopError(ERROR_KEY_MISSING)
    val der = try {
      val signature = Signature.getInstance(SIGNATURE_ALGORITHM)
      signature.initSign(privateKey)
      signature.update(signingInput.toByteArray(Charsets.UTF_8))
      signature.sign()
    } catch (error: Exception) {
      throw DpopError(ERROR_SIGNING_FAILED)
    }
    return encodeBase64Url(der)
  }

  private fun loadPrivateKey(): PrivateKey? {
    val keyStore = try {
      loadKeyStore()
    } catch (error: Exception) {
      throw DpopError(ERROR_UNAVAILABLE)
    }
    val entry = try {
      keyStore.getEntry(KEY_ALIAS, null)
    } catch (error: Exception) {
      throw DpopError(ERROR_UNAVAILABLE)
    }
    return (entry as? KeyStore.PrivateKeyEntry)?.privateKey
  }

  private fun hashBase64Url(value: String): String {
    val digest = try {
      MessageDigest.getInstance(HASH_ALGORITHM).digest(value.toByteArray(Charsets.UTF_8))
    } catch (error: Exception) {
      throw DpopError(ERROR_SIGNING_FAILED)
    }
    return encodeBase64Url(digest)
  }

  private fun deleteKeyEntry(): Boolean {
    val keyStore = try {
      loadKeyStore()
    } catch (error: Exception) {
      return false
    }
    val existed = try {
      keyStore.containsAlias(KEY_ALIAS)
    } catch (error: Exception) {
      return false
    }
    if (!existed) {
      return false
    }
    return try {
      keyStore.deleteEntry(KEY_ALIAS)
      true
    } catch (error: Exception) {
      false
    }
  }

  private fun encodeBase64Url(bytes: ByteArray): String =
    Base64.encodeToString(bytes, BASE64_URL_FLAGS)
}
