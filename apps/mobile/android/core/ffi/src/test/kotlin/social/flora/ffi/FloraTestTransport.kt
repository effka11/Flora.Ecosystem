package social.flora.ffi

/** Shared JVM fake for the session/API client tests; no native library is loaded. */
internal class FloraTestTransport : FfiTransport {
    data class CommandCall(
        val kind: Int,
        val requestId: Long,
        val payload: ByteArray?,
    )

    var availableValue: Boolean = true
    var onCommand: (Int, Long, ByteArray?) -> Int = { _, _, _ -> FfiAbi.OK }
    val commands = ArrayList<CommandCall>()
    val cancelledIds = ArrayList<Long>()
    private val pending = ArrayDeque<ByteArray>()

    override fun available(): Boolean = availableValue

    override fun abiVersion(): Int = FfiAbi.FFI_ABI_VERSION

    override fun subscribe(mask: Int): Long = 77L

    override fun unsubscribe(id: Long): Int = FfiAbi.OK

    override fun pollEvents(capacity: Int, report: LongArray): ByteArray? =
        synchronized(pending) {
            val bytes = pending.removeFirstOrNull()
            if (bytes == null) {
                report[0] = FfiAbi.OK.toLong()
                report[1] = 0L
                null
            } else {
                report[0] = FfiAbi.OK.toLong()
                report[1] = bytes.size.toLong()
                bytes
            }
        }

    override fun command(kind: Int, requestId: Long, payload: ByteArray?): Int {
        synchronized(pending) {
            commands.add(CommandCall(kind, requestId, payload))
        }
        return onCommand(kind, requestId, payload)
    }

    override fun cancel(requestId: Long): Int {
        synchronized(pending) {
            cancelledIds.add(requestId)
        }
        return FfiAbi.OK
    }

    override fun configureStateStore(path: String): Int = FfiAbi.OK

    fun enqueueFrames(vararg frames: ByteArray) {
        val combined = encodeFrames(*frames)
        synchronized(pending) {
            pending.addLast(combined)
        }
    }

    fun wake() {
        FloraClientFfiNative.wakeHandler?.invoke()
    }
}
