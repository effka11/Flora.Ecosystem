import ExpoModulesCore
import Foundation

/// Typed error for the JS boundary; Expo converts it into a rejected call.
struct FloraClientFfiError: Error, LocalizedError {
  let message: String

  var errorDescription: String? {
    message
  }
}

/// Expo bridge over the `flora-client-ffi` C ABI (`documents/security/ffi_abi.md`).
///
/// The C symbols come from `libflora_client_ffi.a` vendored as `FloraClientFfi.xcframework`; the
/// module owns one poll thread and forwards the ABI verbatim — kinds, payloads, request ids and
/// status codes stay owned by the Rust core and `flora-client-bridge-contracts`. No token, key or
/// raw state crosses this surface.
public final class FloraClientFfiModule: Module {
  private let poller = FloraClientFfiPoller()

  public func definition() -> ModuleDefinition {
    Name("FloraClientFfi")

    Events("onFfiEvent")

    OnDestroy {
      self.poller.stop()
    }

    Function("isAvailable") { () -> Bool in
      flora_ffi_abi_version() > 0
    }

    Function("abiVersion") { () -> Int in
      Int(flora_ffi_abi_version())
    }

    Function("subscribe") { (kindMask: Int) -> Int in
      self.poller.start(kindMask: UInt32(truncatingIfNeeded: kindMask)) { frames in
        self.sendEvent("onFfiEvent", ["events": frames])
      }
    }

    Function("unsubscribe") { (subscriptionId: Double) in
      guard let id = FloraClientFfiPoller.safeUInt64(subscriptionId) else {
        throw FloraClientFfiError(message: "flora-client-ffi: subscriptionId \(subscriptionId) is out of range")
      }
      self.poller.stop(matching: id)
    }

    Function("pollEvents") { () -> [[String: Any]] in
      self.poller.drainNow()
    }

    Function("command") { (kind: Int, requestId: Double, payload: String?) -> Int in
      guard let id = FloraClientFfiPoller.safeUInt64(requestId) else {
        throw FloraClientFfiError(message: "flora-client-ffi: requestId \(requestId) is not a non-negative safe integer")
      }
      let abiKind = UInt32(truncatingIfNeeded: kind)
      guard let payload, !payload.isEmpty else {
        return Int(flora_ffi_command(abiKind, id, nil, 0))
      }
      let bytes = Array(payload.utf8)
      let status = bytes.withUnsafeBufferPointer { buffer in
        flora_ffi_command(abiKind, id, buffer.baseAddress, buffer.count)
      }
      return Int(status)
    }

    Function("cancel") { (requestId: Double) -> Int in
      guard let id = FloraClientFfiPoller.safeUInt64(requestId) else {
        throw FloraClientFfiError(message: "flora-client-ffi: requestId \(requestId) is not a non-negative safe integer")
      }
      return Int(flora_ffi_cancel(id))
    }
  }
}
