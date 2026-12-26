package social.flora.ffi

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FloraClientFfiNativeTest {
    @Test
    fun `state hooks fail closed without a sealer`() {
        val previous = FloraClientFfiNative.stateSealer
        try {
            FloraClientFfiNative.stateSealer = null
            assertNull(FloraClientFfiNative.onStateSeal("owner".toByteArray(), "plain".toByteArray()))
            assertNull(FloraClientFfiNative.onStateUnseal("owner".toByteArray(), "sealed".toByteArray()))
        } finally {
            FloraClientFfiNative.stateSealer = previous
        }
    }

    @Test
    fun `state hooks delegate to the injected sealer`() {
        val previous = FloraClientFfiNative.stateSealer
        try {
            FloraClientFfiNative.stateSealer = object : FfiStateSealer {
                override fun seal(owner: ByteArray, plaintext: ByteArray): ByteArray = owner + plaintext

                override fun unseal(owner: ByteArray, sealed: ByteArray): ByteArray =
                    sealed.copyOfRange(owner.size, sealed.size)
            }
            val owner = "owner".toByteArray()
            val plain = "plain".toByteArray()
            assertArrayEquals(owner + plain, FloraClientFfiNative.onStateSeal(owner, plain))
            assertArrayEquals(plain, FloraClientFfiNative.onStateUnseal(owner, owner + plain))
        } finally {
            FloraClientFfiNative.stateSealer = previous
        }
    }

    @Test
    fun `state hooks fail closed when the sealer throws`() {
        val previous = FloraClientFfiNative.stateSealer
        try {
            FloraClientFfiNative.stateSealer = object : FfiStateSealer {
                override fun seal(owner: ByteArray, plaintext: ByteArray): ByteArray? =
                    throw IllegalStateException("keystore unavailable")

                override fun unseal(owner: ByteArray, sealed: ByteArray): ByteArray? =
                    throw IllegalStateException("keystore unavailable")
            }
            assertNull(FloraClientFfiNative.onStateSeal(byteArrayOf(1), byteArrayOf(2)))
            assertNull(FloraClientFfiNative.onStateUnseal(byteArrayOf(1), byteArrayOf(2)))
        } finally {
            FloraClientFfiNative.stateSealer = previous
        }
    }

    @Test
    fun `wake hook delegates to the wake handler`() {
        val previous = FloraClientFfiNative.wakeHandler
        try {
            var woke = 0
            FloraClientFfiNative.wakeHandler = { woke++ }
            FloraClientFfiNative.onFfiWake()
            assertEquals(1, woke)
        } finally {
            FloraClientFfiNative.wakeHandler = previous
        }
    }
}
