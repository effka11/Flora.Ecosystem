package social.flora.ffi

/**
 * Narrow seam over the JNI surface. Production uses [JniFfiTransport]; JVM tests inject a fake
 * so frame decoding, polling and event correlation run without native libraries.
 */
interface FfiTransport {
    fun available(): Boolean

    fun abiVersion(): Int

    fun subscribe(mask: Int): Long

    fun unsubscribe(id: Long): Int

    fun pollEvents(capacity: Int, report: LongArray): ByteArray?

    fun command(kind: Int, requestId: Long, payload: ByteArray?): Int

    fun cancel(requestId: Long): Int

    fun configureStateStore(path: String): Int
}

/** [FfiTransport] backed by [FloraClientFfiNative]. */
object JniFfiTransport : FfiTransport {
    override fun available(): Boolean = FloraClientFfiNative.available()

    override fun abiVersion(): Int = FloraClientFfiNative.flora_ffi_abi_version()

    override fun subscribe(mask: Int): Long = FloraClientFfiNative.flora_ffi_subscribe(mask)

    override fun unsubscribe(id: Long): Int = FloraClientFfiNative.flora_ffi_unsubscribe(id)

    override fun pollEvents(capacity: Int, report: LongArray): ByteArray? =
        FloraClientFfiNative.flora_ffi_poll_events(capacity, report)

    override fun command(kind: Int, requestId: Long, payload: ByteArray?): Int =
        FloraClientFfiNative.flora_ffi_command(kind, requestId, payload)

    override fun cancel(requestId: Long): Int = FloraClientFfiNative.flora_ffi_cancel(requestId)

    override fun configureStateStore(path: String): Int =
        FloraClientFfiNative.configureStateStore(path)
}
