package social.flora.ffi

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FfiHostServicesTest {
    private class FakeHostServices : FfiHostServices {
        var execute: (ByteArray) -> ByteArray? = { null }
        var transfer: (ByteArray) -> ByteArray? = { null }
        var dpop: (ByteArray) -> ByteArray? = { null }
        var load: () -> ByteArray? = { null }
        var store: (ByteArray) -> Unit = {}
        var clear: () -> Unit = {}

        override fun httpExecute(requestJson: ByteArray): ByteArray? = execute(requestJson)

        override fun httpTransfer(requestJson: ByteArray): ByteArray? = transfer(requestJson)

        override fun dpopSign(requestJson: ByteArray): ByteArray? = dpop(requestJson)

        override fun tokenLoad(): ByteArray? = load()

        override fun tokenStore(bytes: ByteArray) = store(bytes)

        override fun tokenClear() = clear()
    }

    private fun withHostServices(services: FfiHostServices?, block: () -> Unit) {
        val previous = FloraClientFfiNative.hostServices
        try {
            FloraClientFfiNative.hostServices = services
            block()
        } finally {
            FloraClientFfiNative.hostServices = previous
        }
    }

    @Test
    fun `http callbacks return bytes with OK status`() {
        val services = FakeHostServices()
        val response = "{\"status\":200}".toByteArray()
        services.execute = { request ->
            assertEquals("req", String(request, Charsets.UTF_8))
            response
        }
        services.transfer = { response }
        withHostServices(services) {
            val status = IntArray(1)
            assertArrayEquals(
                response,
                FloraClientFfiNative.onHostHttpExecute("req".toByteArray(), status),
            )
            assertEquals(FfiHostStatus.OK, status[0])
            status[0] = -1
            assertArrayEquals(
                response,
                FloraClientFfiNative.onHostHttpTransfer("req".toByteArray(), status),
            )
            assertEquals(FfiHostStatus.OK, status[0])
        }
    }

    @Test
    fun `http null maps to network and typed failures keep their status`() {
        val services = FakeHostServices()
        withHostServices(services) {
            val status = IntArray(1)
            services.execute = { null }
            assertNull(FloraClientFfiNative.onHostHttpExecute(byteArrayOf(), status))
            assertEquals(FfiHostStatus.NETWORK, status[0])

            services.execute = { throw FfiHostCallException(FfiHostStatus.TIMEOUT) }
            assertNull(FloraClientFfiNative.onHostHttpExecute(byteArrayOf(), status))
            assertEquals(FfiHostStatus.TIMEOUT, status[0])

            services.transfer = { throw FfiHostCallException(FfiHostStatus.PROTOCOL) }
            assertNull(FloraClientFfiNative.onHostHttpTransfer(byteArrayOf(), status))
            assertEquals(FfiHostStatus.PROTOCOL, status[0])

            services.execute = { throw IllegalStateException("boom") }
            assertNull(FloraClientFfiNative.onHostHttpExecute(byteArrayOf(), status))
            assertEquals(FfiHostStatus.INTERNAL, status[0])
        }
    }

    @Test
    fun `dpop null omits the proof without failing`() {
        val services = FakeHostServices()
        val proof = "header.payload.signature".toByteArray()
        withHostServices(services) {
            val status = IntArray(1)
            services.dpop = { null }
            assertNull(FloraClientFfiNative.onHostDpopSign(byteArrayOf(), status))
            assertEquals(FfiHostStatus.OK, status[0])

            services.dpop = { proof }
            assertArrayEquals(proof, FloraClientFfiNative.onHostDpopSign(byteArrayOf(), status))
            assertEquals(FfiHostStatus.OK, status[0])

            services.dpop = { throw IllegalStateException("boom") }
            assertNull(FloraClientFfiNative.onHostDpopSign(byteArrayOf(), status))
            assertEquals(FfiHostStatus.INTERNAL, status[0])
        }
    }

    @Test
    fun `token callbacks map absent, present and failures`() {
        val services = FakeHostServices()
        withHostServices(services) {
            val status = IntArray(1)
            services.load = { null }
            assertNull(FloraClientFfiNative.onHostTokenLoad(status))
            assertEquals(FfiHostStatus.NETWORK, status[0])

            val pair = "{\"access\":\"a\",\"refresh\":\"r\",\"expiresAtMs\":1}".toByteArray()
            services.load = { pair }
            assertArrayEquals(pair, FloraClientFfiNative.onHostTokenLoad(status))
            assertEquals(FfiHostStatus.OK, status[0])

            services.load = { ByteArray(0) }
            assertNull(FloraClientFfiNative.onHostTokenLoad(status))
            assertEquals(FfiHostStatus.INTERNAL, status[0])

            services.load = { throw IllegalStateException("corrupt") }
            assertNull(FloraClientFfiNative.onHostTokenLoad(status))
            assertEquals(FfiHostStatus.INTERNAL, status[0])

            var stored: ByteArray? = null
            services.store = { stored = it }
            assertEquals(FfiHostStatus.OK, FloraClientFfiNative.onHostTokenStore(pair))
            assertArrayEquals(pair, stored)
            services.store = { throw IllegalStateException("readonly") }
            assertEquals(FfiHostStatus.INTERNAL, FloraClientFfiNative.onHostTokenStore(pair))

            var cleared = false
            services.clear = { cleared = true }
            assertEquals(FfiHostStatus.OK, FloraClientFfiNative.onHostTokenClear())
            assertEquals(true, cleared)
            services.clear = { throw IllegalStateException("busy") }
            assertEquals(FfiHostStatus.INTERNAL, FloraClientFfiNative.onHostTokenClear())
        }
    }

    @Test
    fun `missing host services fail closed`() {
        withHostServices(null) {
            val status = IntArray(1)
            assertNull(FloraClientFfiNative.onHostHttpExecute(byteArrayOf(), status))
            assertEquals(FfiHostStatus.INTERNAL, status[0])
            assertNull(FloraClientFfiNative.onHostTokenLoad(status))
            assertEquals(FfiHostStatus.INTERNAL, status[0])
            assertNull(FloraClientFfiNative.onHostDpopSign(byteArrayOf(), status))
            assertEquals(FfiHostStatus.OK, status[0])
            assertEquals(FfiHostStatus.INTERNAL, FloraClientFfiNative.onHostTokenStore(byteArrayOf()))
            assertEquals(FfiHostStatus.INTERNAL, FloraClientFfiNative.onHostTokenClear())
        }
    }
}
