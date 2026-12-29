package social.flora.platform

import java.security.GeneralSecurityException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.SecretKeySpec
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class AndroidStateSealerTest {
    @Test
    fun `repeated seal and unseal reuse cached key without reloading`() {
        val access = FakeStateSealerAccess()
        val sealer = AndroidStateSealer(access)
        val owner = "owner".toByteArray()

        val first = sealer.seal(owner, "one".toByteArray()).orFail()
        val second = sealer.seal(owner, "two".toByteArray()).orFail()
        assertNotNull(sealer.seal(owner, "three".toByteArray()))

        assertArrayEquals("one".toByteArray(), sealer.unseal(owner, first))
        assertArrayEquals("two".toByteArray(), sealer.unseal(owner, second))
        assertEquals(1, access.loadKeyCalls)
    }

    @Test
    fun `key load error fails closed and next call reloads key`() {
        val access = FakeStateSealerAccess()
        access.loadKeyError = IllegalStateException("keystore unavailable")
        val sealer = AndroidStateSealer(access)
        val owner = "owner".toByteArray()

        assertNull(sealer.seal(owner, "plain".toByteArray()))
        assertNull(sealer.unseal(owner, ByteArray(13)))
        assertEquals(2, access.loadKeyCalls)

        access.loadKeyError = null
        val sealed = sealer.seal(owner, "plain".toByteArray()).orFail()
        assertArrayEquals("plain".toByteArray(), sealer.unseal(owner, sealed))
        assertEquals(3, access.loadKeyCalls)
    }

    @Test
    fun `cipher provider error fails closed and clears cached key`() {
        val access = FakeStateSealerAccess()
        val sealer = AndroidStateSealer(access)
        val owner = "owner".toByteArray()
        assertNotNull(sealer.seal(owner, "plain".toByteArray()))
        assertEquals(1, access.loadKeyCalls)

        access.createCipherError = GeneralSecurityException("cipher unavailable")
        assertNull(sealer.seal(owner, "plain".toByteArray()))
        assertNull(sealer.unseal(owner, ByteArray(13)))

        access.createCipherError = null
        val sealed = sealer.seal(owner, "plain".toByteArray()).orFail()
        assertArrayEquals("plain".toByteArray(), sealer.unseal(owner, sealed))
        assertEquals(2, access.loadKeyCalls)
    }

    @Test
    fun `cipher init error fails closed and next call reloads key`() {
        val access = FakeStateSealerAccess()
        access.key = SecretKeySpec(ByteArray(8), "AES")
        val sealer = AndroidStateSealer(access)
        val owner = "owner".toByteArray()

        assertNull(sealer.seal(owner, "plain".toByteArray()))
        assertEquals(1, access.loadKeyCalls)

        access.key = generateAesKey()
        val sealed = sealer.seal(owner, "plain".toByteArray()).orFail()
        assertArrayEquals("plain".toByteArray(), sealer.unseal(owner, sealed))
        assertEquals(2, access.loadKeyCalls)
    }

    @Test
    fun `cipher doFinal error clears cached key and next call reloads key`() {
        val access = FakeStateSealerAccess()
        val sealer = AndroidStateSealer(access)
        val owner = "owner".toByteArray()
        val plaintext = "plain".toByteArray()
        val sealed = sealer.seal(owner, plaintext).orFail()
        assertEquals(1, access.loadKeyCalls)

        val corrupted = sealed.copyOf().also {
            it[it.size - 1] = (it[it.size - 1].toInt() xor 0x01).toByte()
        }
        assertNull(sealer.unseal(owner, corrupted))
        assertEquals(1, access.loadKeyCalls)

        val fresh = sealer.seal(owner, plaintext).orFail()
        assertArrayEquals(plaintext, sealer.unseal(owner, fresh))
        assertEquals(2, access.loadKeyCalls)
    }

    @Test
    fun `sealed blob keeps iv prefix and owner aad binding`() {
        val access = FakeStateSealerAccess()
        val sealer = AndroidStateSealer(access)
        val plaintext = "plain".toByteArray()
        val sealed = sealer.seal("owner-a".toByteArray(), plaintext).orFail()

        assertEquals(12 + plaintext.size + 16, sealed.size)
        assertArrayEquals(plaintext, sealer.unseal("owner-a".toByteArray(), sealed))
        assertNull(sealer.unseal("owner-b".toByteArray(), sealed))
    }
}

private fun ByteArray?.orFail(): ByteArray =
    this ?: throw AssertionError("expected seal/unseal result")

private class FakeStateSealerAccess : StateSealerAccess {
    var loadKeyCalls = 0
    var loadKeyError: Exception? = null
    var createCipherError: Exception? = null
    var key: SecretKey = generateAesKey()

    override fun loadKey(alias: String): SecretKey {
        loadKeyCalls += 1
        loadKeyError?.let { throw it }
        return key
    }

    override fun createCipher(transformation: String): Cipher {
        createCipherError?.let { throw it }
        return Cipher.getInstance(transformation)
    }
}

private fun generateAesKey(): SecretKey =
    KeyGenerator.getInstance("AES").apply { init(128) }.generateKey()
