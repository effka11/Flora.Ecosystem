package social.flora.ffi

/** Status codes returned by host-call boundary callbacks (`ffi_abi.md` §2.5). */
object FfiHostStatus {
    const val OK = 0

    /** Network failure, or the token pair is absent for `token_load`. */
    const val NETWORK = 1

    /** Host timeout. */
    const val TIMEOUT = 2

    /** Protocol refusal (malformed request, invalid status or handle). */
    const val PROTOCOL = 3

    /** Internal host failure; the core maps any other value to an unavailable host. */
    const val INTERNAL = 4
}

/** Failure of one host callback carrying a stable [FfiHostStatus] code. */
class FfiHostCallException(val status: Int) : Exception("ffi host call status $status")

/**
 * Host-call boundary callbacks (`ffi_abi.md` §2.5): HTTP executor, streaming transfer, DPoP
 * signer and the OS TokenStore.
 *
 * The core invokes every method synchronously on its worker thread, so implementations perform
 * blocking I/O themselves and never dispatch to the main thread. Request/response bytes are
 * UTF-8 JSON with camelCase fields; headers, bodies and tokens must never be logged.
 *
 * `httpExecute`, `httpTransfer` and `tokenLoad` return `null` for the network/absent outcome.
 * `dpopSign` returns `null` when the header should be omitted (no signer or no key). Any other
 * failure throws [FfiHostCallException]; other exceptions map to an internal failure.
 */
interface FfiHostServices {
    fun httpExecute(requestJson: ByteArray): ByteArray?

    fun httpTransfer(requestJson: ByteArray): ByteArray?

    fun dpopSign(requestJson: ByteArray): ByteArray?

    fun tokenLoad(): ByteArray?

    fun tokenStore(bytes: ByteArray)

    fun tokenClear()
}
