package social.flora.ffi

import androidx.annotation.Keep

/**
 * Host-side sealing for the native durable FCS-2 state. The platform module supplies an
 * AndroidKeyStore-backed implementation; `null` refuses the operation and fails closed.
 */
interface FfiStateSealer {
    fun seal(owner: ByteArray, plaintext: ByteArray): ByteArray?

    fun unseal(owner: ByteArray, sealed: ByteArray): ByteArray?
}

/**
 * JNI surface of `libflora_client_ffi.so` (`documents/security/ffi_abi.md` §1–§2).
 *
 * The Rust crate exports plain C symbols. `libflora_ffi_jni.so`
 * (`src/main/cpp/flora_client_ffi_jni.c`) registers exactly these methods with `RegisterNatives`,
 * so the Kotlin names mirror the ABI verbatim; `@Keep` pins them for R8.
 */
@Keep
object FloraClientFfiNative {
    /**
     * Set by [FfiPoller] while a subscription is live; invoked from the Rust wake thread and
     * must stay cheap. The callback carries no payload — events travel through `poll_events`.
     */
    @Volatile
    var wakeHandler: (() -> Unit)? = null

    /**
     * Injected by the platform module before [configureStateStore]. When `null`, the native
     * state callbacks return `null` and the Rust store fails closed instead of starting empty.
     */
    @Volatile
    var stateSealer: FfiStateSealer? = null

    /**
     * Injected by the platform module before [configureHostServices]. Calls arrive on the
     * Rust worker thread; `null` fails closed.
     */
    @Volatile
    var hostServices: FfiHostServices? = null

    private val libraryLoaded: Boolean = try {
        System.loadLibrary("flora_client_ffi")
        System.loadLibrary("flora_ffi_jni")
        true
    } catch (_: UnsatisfiedLinkError) {
        false
    }

    /** True when both libraries loaded and the ABI answers. */
    fun available(): Boolean {
        if (!libraryLoaded) {
            return false
        }
        return try {
            flora_ffi_abi_version() > 0
        } catch (_: UnsatisfiedLinkError) {
            false
        }
    }

    /** Entered from the JNI shim on the Rust wake thread; a throwing handler would cross JNI. */
    @Keep
    fun onFfiWake() {
        runCatching { wakeHandler?.invoke() }
    }

    /** Seal one native v2 state document for `owner`; entered from the JNI shim on a worker thread. */
    @Keep
    fun onStateSeal(owner: ByteArray, plaintext: ByteArray): ByteArray? =
        runCatching { stateSealer?.seal(owner, plaintext) }.getOrNull()

    /** Unseal one native v2 state document for `owner`; `null` fails closed. */
    @Keep
    fun onStateUnseal(owner: ByteArray, sealed: ByteArray): ByteArray? =
        runCatching { stateSealer?.unseal(owner, sealed) }.getOrNull()

    /** Entered from the JNI shim on a Rust worker thread; status goes back via [status]. */
    @Keep
    fun onHostHttpExecute(requestJson: ByteArray, status: IntArray): ByteArray? =
        runHttpHostCall(status) { it.httpExecute(requestJson) }

    @Keep
    fun onHostHttpTransfer(requestJson: ByteArray, status: IntArray): ByteArray? =
        runHttpHostCall(status) { it.httpTransfer(requestJson) }

    @Keep
    fun onHostDpopSign(requestJson: ByteArray, status: IntArray): ByteArray? {
        val services = hostServices
        if (services == null) {
            status[0] = FfiHostStatus.OK
            return null
        }
        return try {
            val proof = services.dpopSign(requestJson)
            status[0] = FfiHostStatus.OK
            proof
        } catch (error: FfiHostCallException) {
            status[0] = error.status
            null
        } catch (_: Throwable) {
            status[0] = FfiHostStatus.INTERNAL
            null
        }
    }

    @Keep
    fun onHostTokenLoad(status: IntArray): ByteArray? {
        val services = hostServices
        if (services == null) {
            status[0] = FfiHostStatus.INTERNAL
            return null
        }
        return try {
            val bytes = services.tokenLoad()
            when {
                bytes == null -> {
                    status[0] = FfiHostStatus.NETWORK
                    null
                }
                bytes.isEmpty() -> {
                    status[0] = FfiHostStatus.INTERNAL
                    null
                }
                else -> {
                    status[0] = FfiHostStatus.OK
                    bytes
                }
            }
        } catch (error: FfiHostCallException) {
            status[0] = error.status
            null
        } catch (_: Throwable) {
            status[0] = FfiHostStatus.INTERNAL
            null
        }
    }

    @Keep
    fun onHostTokenStore(bytes: ByteArray): Int {
        val services = hostServices ?: return FfiHostStatus.INTERNAL
        return try {
            services.tokenStore(bytes)
            FfiHostStatus.OK
        } catch (_: Throwable) {
            FfiHostStatus.INTERNAL
        }
    }

    @Keep
    fun onHostTokenClear(): Int {
        val services = hostServices ?: return FfiHostStatus.INTERNAL
        return try {
            services.tokenClear()
            FfiHostStatus.OK
        } catch (_: Throwable) {
            FfiHostStatus.INTERNAL
        }
    }

    private fun runHttpHostCall(
        status: IntArray,
        call: (FfiHostServices) -> ByteArray?,
    ): ByteArray? {
        val services = hostServices
        if (services == null) {
            status[0] = FfiHostStatus.INTERNAL
            return null
        }
        return try {
            val result = call(services)
            status[0] = if (result == null) FfiHostStatus.NETWORK else FfiHostStatus.OK
            result
        } catch (error: FfiHostCallException) {
            status[0] = error.status
            null
        } catch (_: Throwable) {
            status[0] = FfiHostStatus.INTERNAL
            null
        }
    }

    /** ABI revision of the library. */
    external fun flora_ffi_abi_version(): Int

    /** Registers the wake-only subscription; `0` when the core refuses it. */
    external fun flora_ffi_subscribe(kindMask: Int): Long

    /** Removes the subscription and releases the wake trampoline. */
    external fun flora_ffi_unsubscribe(subscriptionId: Long): Int

    /**
     * One drain of the event queue.
     *
     * `out` receives two longs: `out[0]` is the ABI status, `out[1]` is the written byte count, or
     * the required size on `FFI_BUFFER_TOO_SMALL`. The frames come back as the return value, `null`
     * when the status is not `FFI_OK`.
     */
    external fun flora_ffi_poll_events(capacity: Int, out: LongArray): ByteArray?

    /** Submits one command with a UTF-8 JSON payload (already serialized by the caller). */
    external fun flora_ffi_command(kind: Int, requestId: Long, payload: ByteArray?): Int

    /** Cancels an in-flight asynchronous command. */
    external fun flora_ffi_cancel(requestId: Long): Int

    /**
     * Configures the Rust core's host-sealed v2 state store: registers the seal/unseal callbacks
     * and the private directory. Returns `0` on success.
     */
    external fun configureStateStore(path: String): Int

    /**
     * Installs [hostServices] as the core's host-call boundary (`ffi_abi.md` §2.5). Returns `0`
     * on success, `-1` when the library is missing or predates the boundary.
     */
    external fun configureHostServices(): Int
}
