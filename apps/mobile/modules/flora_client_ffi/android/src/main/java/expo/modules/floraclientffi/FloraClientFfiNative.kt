package expo.modules.floraclientffi

import androidx.annotation.Keep

/**
 * JNI surface of `libflora_client_ffi.so` (`documents/security/ffi_abi.md` §1–§2).
 *
 * The Rust crate exports plain C symbols. `libflora_client_ffi_jni.so`
 * (`src/main/cpp/flora_client_ffi_jni.c`) registers exactly these methods with `RegisterNatives`,
 * so the Kotlin names mirror the ABI verbatim; `@Keep` pins them for R8.
 */
@Keep
object FloraClientFfiNative {
  /**
   * Set by [FloraClientFfiPoller] while a subscription is live; invoked from the Rust wake thread
   * and must stay cheap. The callback carries no payload — events travel through `poll_events`.
   */
  @Volatile
  var wakeHandler: (() -> Unit)? = null

  private val libraryLoaded: Boolean = try {
    // The Rust cdylib must be packaged from jniLibs first; the shim resolves its symbols lazily.
    System.loadLibrary("flora_client_ffi")
    System.loadLibrary("flora_client_ffi_jni")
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
    FloraClientStateStore.seal(owner, plaintext)

  /** Unseal one native v2 state document for `owner`; `null` fails closed. */
  @Keep
  fun onStateUnseal(owner: ByteArray, sealed: ByteArray): ByteArray? =
    FloraClientStateStore.unseal(owner, sealed)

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
   * Configures the Rust core's host-sealed v2 state store: registers the AndroidKeyStore
   * seal/unseal callbacks and the private directory. Returns `0` on success.
   */
  external fun configureStateStore(path: String): Int
}
