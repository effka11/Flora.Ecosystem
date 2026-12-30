import Foundation

/// Decoder of the frame stream produced by `ffi_poll_events` (`ffi_abi.md` §1).
///
/// The envelope is native-endian, like the C struct; every supported Apple architecture is
/// little-endian, so the fields are read explicitly in little-endian order. A malformed stream
/// stops the decode of the current batch instead of dropping frames — the core keeps unread
/// events until the reader consumes them.
enum FloraClientFfiFrames {
  static let envelopeSize = 24
  static let envelopeVersion: UInt32 = 1
  // Mirrors FLORA_FFI_MAX_PAYLOAD (ffi_abi.md §1, bridge v6): events may carry full v2 bundles.
  static let maxPayload = 256 * 1024

  static func decode(_ data: Data) -> [[String: Any]] {
    var frames: [[String: Any]] = []
    var offset = 0

    data.withUnsafeBytes { raw in
      while offset + envelopeSize <= raw.count {
        let version = readUInt32(raw, offset)
        let kind = readUInt32(raw, offset + 4)
        let generation = readUInt64(raw, offset + 8)
        let payloadVersion = readUInt32(raw, offset + 16)
        let payloadLength = Int(readUInt32(raw, offset + 20))
        let payloadStart = offset + envelopeSize

        guard version == envelopeVersion,
              payloadLength >= 0,
              payloadLength <= maxPayload,
              payloadStart + payloadLength <= raw.count else {
          return
        }

        let payload = String(decoding: raw[payloadStart..<(payloadStart + payloadLength)], as: UTF8.self)
        frames.append([
          "kind": Int(kind),
          "generation": Double(generation),
          "payloadVersion": Int(payloadVersion),
          "payload": payload,
        ])
        offset = payloadStart + payloadLength
      }
    }
    return frames
  }

  private static func readUInt32(_ raw: UnsafeRawBufferPointer, _ offset: Int) -> UInt32 {
    UInt32(raw[offset])
      | (UInt32(raw[offset + 1]) << 8)
      | (UInt32(raw[offset + 2]) << 16)
      | (UInt32(raw[offset + 3]) << 24)
  }

  private static func readUInt64(_ raw: UnsafeRawBufferPointer, _ offset: Int) -> UInt64 {
    UInt64(readUInt32(raw, offset)) | (UInt64(readUInt32(raw, offset + 4)) << 32)
  }
}
