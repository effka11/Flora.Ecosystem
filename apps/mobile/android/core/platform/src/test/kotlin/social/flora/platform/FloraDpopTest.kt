package social.flora.platform

import java.security.KeyPair
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.PublicKey
import java.security.Signature
import java.security.cert.Certificate
import java.security.cert.CertificateException
import java.security.interfaces.ECPublicKey
import java.security.spec.ECGenParameterSpec
import java.util.Base64
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class FloraDpopTest {
    @Test
    fun `sha256Base64Url matches known vectors without padding`() {
        assertEquals(
            "LPJNul-wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ",
            FloraDpop.sha256Base64Url("hello"),
        )
        assertEquals(
            "hrOQHuo3oE6FR82RIiX1SNLgqSB4iHaCzoMaQzBy-dE",
            FloraDpop.sha256Base64Url("access_token"),
        )
    }

    @Test
    fun `accessTokenHash is sha256 base64url of the token`() {
        assertEquals(
            "hrOQHuo3oE6FR82RIiX1SNLgqSB4iHaCzoMaQzBy-dE",
            FloraDpop.accessTokenHash("access_token"),
        )
        assertEquals(FloraDpop.sha256Base64Url("token"), FloraDpop.accessTokenHash("token"))
    }

    @Test
    fun `empty inputs are rejected with invalid input code`() {
        assertInvalidInput { FloraDpop.sha256Base64Url("") }
        assertInvalidInput { FloraDpop.accessTokenHash("") }
        assertInvalidInput { FloraDpop.sign("") }
    }

    @Test
    fun `keystore paths report unavailable on jvm`() {
        assertFalse(FloraDpop.isAvailable())
        assertFalse(FloraDpop.deleteKey())
        assertEquals(
            FloraDpop.ERROR_UNAVAILABLE,
            assertThrows(DpopException::class.java) { FloraDpop.ensureKey() }.code,
        )
        assertEquals(
            FloraDpop.ERROR_UNAVAILABLE,
            assertThrows(DpopException::class.java) { FloraDpop.sign("header.payload") }.code,
        )
    }

    @Test
    fun `repeated ensureKey and sign reuse cached pair without reloading keystore`() {
        val pair = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply { installEntry(pair) }
        val cache = DpopKeyStoreCache(access)

        val first = cache.ensureKey()
        assertEquals(coordinate(pair.public, x = true), first.x)
        assertEquals(coordinate(pair.public, x = false), first.y)
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)

        assertEquals(first, cache.ensureKey())
        val firstSignature = cache.sign("header.payload")
        val secondSignature = cache.sign("header.payload")
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)
        assertEquals(0, access.generateCalls)
        assertTrue(verifySignature(pair.public, "header.payload", firstSignature))
        assertTrue(verifySignature(pair.public, "header.payload", secondSignature))
    }

    @Test
    fun `sign before ensureKey caches pair so later ensureKey does not reload`() {
        val pair = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply { installEntry(pair) }
        val cache = DpopKeyStoreCache(access)

        val signature = cache.sign("header.payload")
        assertTrue(verifySignature(pair.public, "header.payload", signature))
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)

        val publicKey = cache.ensureKey()
        assertEquals(coordinate(pair.public, x = true), publicKey.x)
        assertEquals(coordinate(pair.public, x = false), publicKey.y)
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)
    }

    @Test
    fun `deleteKey clears cached pair and next ensureKey regenerates from keystore`() {
        val pair = testKeyPair()
        val generated = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply {
            installEntry(pair)
            generatedPair = generated
        }
        val cache = DpopKeyStoreCache(access)
        val initial = cache.ensureKey()
        assertEquals(coordinate(pair.public, x = true), initial.x)

        assertTrue(cache.deleteKey())
        assertEquals(2, access.loadKeyStoreCalls)
        assertEquals(1, access.state.deleteEntryCalls)

        val next = cache.ensureKey()
        assertEquals(coordinate(generated.public, x = true), next.x)
        assertEquals(coordinate(generated.public, x = false), next.y)
        assertEquals(3, access.loadKeyStoreCalls)
        assertEquals(2, access.state.getEntryCalls)
        assertEquals(1, access.generateCalls)

        assertEquals(next, cache.ensureKey())
        val signature = cache.sign("header.payload")
        assertEquals(3, access.loadKeyStoreCalls)
        assertEquals(2, access.state.getEntryCalls)
        assertEquals(1, access.generateCalls)
        assertTrue(verifySignature(generated.public, "header.payload", signature))
    }

    @Test
    fun `ensureKey replaces a StrongBox-backed pair with a fresh TEE key`() {
        val legacy = testKeyPair()
        val tee = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply {
            installEntry(legacy)
            strongBoxEntry = state.entry
            generatedPair = tee
        }
        val cache = DpopKeyStoreCache(access)

        val publicKey = cache.ensureKey()
        assertEquals(coordinate(tee.public, x = true), publicKey.x)
        assertEquals(coordinate(tee.public, x = false), publicKey.y)
        assertEquals(1, access.state.deleteEntryCalls)
        assertEquals(1, access.generateCalls)
        val signature = cache.sign("header.payload")
        assertTrue(verifySignature(tee.public, "header.payload", signature))
    }

    @Test
    fun `deleteKey clears cache even when alias is already gone`() {
        val pair = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply { installEntry(pair) }
        val cache = DpopKeyStoreCache(access)
        cache.ensureKey()
        assertEquals(1, access.loadKeyStoreCalls)

        access.state.entry = null
        assertFalse(cache.deleteKey())
        assertEquals(2, access.loadKeyStoreCalls)
        assertEquals(0, access.state.deleteEntryCalls)

        val error = assertThrows(DpopException::class.java) { cache.sign("header.payload") }
        assertEquals(FloraDpop.ERROR_KEY_MISSING, error.code)
        assertEquals(3, access.loadKeyStoreCalls)
        assertEquals(2, access.state.getEntryCalls)
    }

    @Test
    fun `signing error clears cache and next call reloads the key`() {
        val pair = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply {
            installEntry(pair, FakePrivateKey())
        }
        val cache = DpopKeyStoreCache(access)
        cache.ensureKey()
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)

        val error = assertThrows(DpopException::class.java) { cache.sign("header.payload") }
        assertEquals(FloraDpop.ERROR_SIGNING_FAILED, error.code)

        access.installEntry(pair)
        val signature = cache.sign("header.payload")
        assertEquals(2, access.loadKeyStoreCalls)
        assertEquals(2, access.state.getEntryCalls)
        assertTrue(verifySignature(pair.public, "header.payload", signature))

        val publicKey = cache.ensureKey()
        assertEquals(coordinate(pair.public, x = true), publicKey.x)
        assertEquals(2, access.loadKeyStoreCalls)
        assertEquals(2, access.state.getEntryCalls)
    }

    @Test
    fun `keystore errors keep DpopException mapping and clear cache for reload`() {
        val pair = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply {
            installEntry(pair)
            loadKeyStoreError = IllegalStateException("keystore unavailable")
        }
        val cache = DpopKeyStoreCache(access)
        assertEquals(
            FloraDpop.ERROR_UNAVAILABLE,
            assertThrows(DpopException::class.java) { cache.ensureKey() }.code,
        )
        assertEquals(1, access.loadKeyStoreCalls)

        access.loadKeyStoreError = null
        val publicKey = cache.ensureKey()
        assertEquals(coordinate(pair.public, x = true), publicKey.x)
        assertEquals(2, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)
    }

    @Test
    fun `sign keystore error maps to unavailable and next sign reloads`() {
        val pair = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply { installEntry(pair) }
        val cache = DpopKeyStoreCache(access)
        access.state.getEntryError = IllegalStateException("entry unavailable")
        assertEquals(
            FloraDpop.ERROR_UNAVAILABLE,
            assertThrows(DpopException::class.java) { cache.sign("header.payload") }.code,
        )
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)

        access.state.getEntryError = null
        val signature = cache.sign("header.payload")
        assertEquals(2, access.loadKeyStoreCalls)
        assertEquals(2, access.state.getEntryCalls)
        assertTrue(verifySignature(pair.public, "header.payload", signature))
    }

    @Test
    fun `ensureKey replaces foreign alias once and caches generated pair`() {
        val stale = testKeyPair()
        val generated = testKeyPair()
        val access = FakeDpopKeyStoreAccess().apply {
            generatedPair = generated
            state.entry = KeyStore.TrustedCertificateEntry(FakeCertificate(stale.public))
        }
        val cache = DpopKeyStoreCache(access)

        val publicKey = cache.ensureKey()
        assertEquals(coordinate(generated.public, x = true), publicKey.x)
        assertEquals(coordinate(generated.public, x = false), publicKey.y)
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)
        assertEquals(1, access.state.deleteEntryCalls)
        assertEquals(1, access.generateCalls)

        assertEquals(publicKey, cache.ensureKey())
        assertEquals(1, access.loadKeyStoreCalls)
        assertEquals(1, access.state.getEntryCalls)
    }

    private fun assertInvalidInput(block: () -> Unit) {
        val error = assertThrows(DpopException::class.java) { block() }
        assertEquals(FloraDpop.ERROR_INVALID_INPUT, error.code)
    }
}

private const val TEST_DPOP_ALIAS = "social.flora.dpop.v1"

private fun testKeyPair(): KeyPair {
    val generator = KeyPairGenerator.getInstance("EC")
    generator.initialize(ECGenParameterSpec("secp256r1"))
    return generator.generateKeyPair()
}

private fun coordinate(publicKey: PublicKey, x: Boolean): String {
    val w = (publicKey as ECPublicKey).w
    val value = if (x) w.affineX else w.affineY
    val raw = value.toByteArray()
    val start = if (raw.size > 32 && raw[0] == 0.toByte()) 1 else 0
    val significant = raw.size - start
    val padded = ByteArray(32)
    System.arraycopy(raw, start, padded, 32 - significant, significant)
    return Base64.getUrlEncoder().withoutPadding().encodeToString(padded)
}

private fun verifySignature(publicKey: PublicKey, input: String, signatureValue: String): Boolean {
    val der = DpopProof.base64UrlDecode(signatureValue) ?: return false
    val verifier = Signature.getInstance("SHA256withECDSA")
    verifier.initVerify(publicKey)
    verifier.update(input.toByteArray(Charsets.UTF_8))
    return verifier.verify(der)
}

private class FakeKeyStoreState {
    var entry: KeyStore.Entry? = null
    var getEntryError: Exception? = null
    var containsAliasError: Exception? = null
    var deleteEntryError: Exception? = null
    var getEntryCalls = 0
    var containsAliasCalls = 0
    var deleteEntryCalls = 0
}

private class FakeDpopKeyStoreAccess : DpopKeyStoreAccess {
    val state = FakeKeyStoreState()
    private val keyStore = KeyStore.getInstance("PKCS12")

    var loadKeyStoreCalls = 0
    var generateCalls = 0
    var loadKeyStoreError: Exception? = null
    var generateError: Exception? = null
    var generatedPair: KeyPair? = null
    var strongBoxEntry: KeyStore.Entry? = null

    override fun loadKeyStore(): KeyStore {
        loadKeyStoreCalls += 1
        loadKeyStoreError?.let { throw it }
        return keyStore
    }

    override fun getEntry(keyStore: KeyStore, alias: String): KeyStore.Entry? {
        state.getEntryCalls += 1
        state.getEntryError?.let { throw it }
        return if (alias == TEST_DPOP_ALIAS) state.entry else null
    }

    override fun containsAlias(keyStore: KeyStore, alias: String): Boolean {
        state.containsAliasCalls += 1
        state.containsAliasError?.let { throw it }
        return alias == TEST_DPOP_ALIAS && state.entry != null
    }

    override fun deleteEntry(keyStore: KeyStore, alias: String) {
        state.deleteEntryCalls += 1
        state.deleteEntryError?.let { throw it }
        if (alias == TEST_DPOP_ALIAS) {
            state.entry = null
        }
    }

    override fun generateKeyPair(): KeyPair {
        generateCalls += 1
        generateError?.let { throw it }
        val pair = generatedPair ?: testKeyPair().also { generatedPair = it }
        installEntry(pair)
        return pair
    }

    override fun isStrongBoxBacked(entry: KeyStore.Entry): Boolean = entry === strongBoxEntry

    fun installEntry(pair: KeyPair, privateKey: PrivateKey = pair.private) {
        state.entry = KeyStore.PrivateKeyEntry(
            privateKey,
            arrayOf(FakeCertificate(pair.public)),
        )
    }
}

private class FakePrivateKey : PrivateKey {
    override fun getAlgorithm(): String = "EC"

    override fun getFormat(): String = "PKCS#8"

    override fun getEncoded(): ByteArray = ByteArray(0)
}

private class FakeCertificate(private val publicKey: PublicKey) : Certificate("X.509") {
    override fun getEncoded(): ByteArray = ByteArray(0)

    override fun verify(key: PublicKey) = throw CertificateException("not supported")

    override fun verify(key: PublicKey, sigProvider: String) =
        throw CertificateException("not supported")

    override fun toString(): String = "FakeCertificate"

    override fun getPublicKey(): PublicKey = publicKey
}
