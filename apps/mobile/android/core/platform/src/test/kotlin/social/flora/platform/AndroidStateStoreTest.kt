package social.flora.platform

import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import social.flora.ffi.FfiStateSealer

class AndroidStateStoreTest {
    @Test
    fun `store implements the ffi state sealer seam`() {
        val sealer: FfiStateSealer = AndroidStateStore
        assertSame(AndroidStateStore, sealer)
    }

    @Test
    fun `seal and unseal fail closed without android keystore`() {
        assertNull(AndroidStateStore.seal("owner".toByteArray(), "plain".toByteArray()))
        assertNull(AndroidStateStore.unseal("owner".toByteArray(), ByteArray(13)))
        assertNull(AndroidStateStore.unseal("owner".toByteArray(), ByteArray(12)))
        assertNull(AndroidStateStore.unseal("owner".toByteArray(), ByteArray(0)))
    }
}
