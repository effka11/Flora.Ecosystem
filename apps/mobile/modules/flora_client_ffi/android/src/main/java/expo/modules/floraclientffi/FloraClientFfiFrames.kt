package expo.modules.floraclientffi

import java.nio.ByteBuffer
import java.nio.ByteOrder

/** One drained frame: the `#[repr(C)]` envelope header plus the UTF-8 JSON payload it carries. */
internal data class FloraClientFfiFrame(
  val kind: Int,
  val generation: Long,
  val payloadVersion: Int,
  val payload: String,
)

/**
 * Decoder of the frame stream produced by `flora_ffi_poll_events` (`ffi_abi.md` §1).
 *
 * The envelope is native-endian, like the C struct; every supported Android ABI is little-endian.
 * A malformed stream throws instead of silently dropping frames — the core keeps unread events.
 */
internal object FloraClientFfiFrames {
  const val ENVELOPE_SIZE = 24
  const val ENVELOPE_VERSION = 1
  // Mirrors FLORA_FFI_MAX_PAYLOAD (ffi_abi.md §1, bridge v6): events may carry full v2 bundles.
  const val MAX_PAYLOAD = 256 * 1024

  fun decode(bytes: ByteArray): List<FloraClientFfiFrame> {
    val frames = ArrayList<FloraClientFfiFrame>()
    val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.nativeOrder())

    while (buffer.hasRemaining()) {
      require(buffer.remaining() >= ENVELOPE_SIZE) {
        "flora-client-ffi: truncated envelope header"
      }
      val version = buffer.int
      val kind = buffer.int
      val generation = buffer.long
      val payloadVersion = buffer.int
      val payloadLength = buffer.int
      require(version == ENVELOPE_VERSION) {
        "flora-client-ffi: unknown envelope version $version"
      }
      require(payloadLength in 0..MAX_PAYLOAD) {
        "flora-client-ffi: payload length $payloadLength is out of range"
      }
      require(buffer.remaining() >= payloadLength) {
        "flora-client-ffi: truncated payload"
      }
      val payload = ByteArray(payloadLength)
      buffer.get(payload)
      frames.add(
        FloraClientFfiFrame(
          kind = kind,
          generation = generation,
          payloadVersion = payloadVersion,
          payload = String(payload, Charsets.UTF_8),
        ),
      )
    }
    return frames
  }
}
