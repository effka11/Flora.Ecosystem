import Foundation

/// Entry point handed to `ffi_subscribe`; a top-level function converts to a C function pointer,
/// while a method reference would need an explicit `@convention(c)` trampoline.
private func floraClientFfiWake(_ raw: UnsafeMutableRawPointer?) {
  FloraClientFfiPoller.wake(raw)
}

/// Background reader of the FFI event queue.
///
/// `ffi_poll_events` is the only reader (`ffi_abi.md` §1), so one thread drains after every
/// subscription wake and on a slow safety tick: a lost wake only delays delivery, because the
/// core keeps the events. `stop()` unsubscribes first, which is what removes the Rust callback.
///
/// The wake callback arrives on a Rust thread with an unretained pointer, so the subscription
/// holds a retain on the poller (`passRetained`) and `stop()` releases it only after
/// `ffi_unsubscribe` and under the same lock the callback takes.
final class FloraClientFfiPoller {
  static let initialCapacity = 64 * 1024
  /// One queue worth of bytes: `FLORA_FFI_CRITICAL_QUEUE_LIMIT` * (envelope + payload).
  static let maxDrainBytes = 64 * (24 + 256 * 1024)
  static let safetyTick: TimeInterval = 0.25
  static let maxSafeRequestId: Double = 9_007_199_254_740_991

  /// Exactly one live subscription per process, guarded together with the retained context.
  private static let wakeLock = NSLock()
  private static var liveContext: UnsafeMutableRawPointer?

  /// Entry point of the `ffi_subscribe` wake callback; carries no payload.
  static func wake(_ raw: UnsafeMutableRawPointer?) {
    wakeLock.lock()
    defer { wakeLock.unlock() }
    guard let current = liveContext, current == raw else {
      return
    }
    Unmanaged<FloraClientFfiPoller>.fromOpaque(current).takeUnretainedValue().signalWake()
  }

  /// Bridge ids and request ids travel as JS numbers; only safe integers are accepted.
  static func safeUInt64(_ value: Double) -> UInt64? {
    guard value >= 0, value <= maxSafeRequestId, value.rounded() == value else {
      return nil
    }
    return UInt64(value)
  }

  private let lock = NSCondition()
  private var running = false
  private var woke = false
  private var thread: Thread?
  private var subscription: UInt64 = 0
  private var capacity = initialCapacity

  /// Subscribe and start the poll thread; `0` when the core refuses the subscription.
  func start(kindMask: UInt32, emit: @escaping ([[String: Any]]) -> Void) -> Int {
    lock.lock()
    if running {
      let existing = subscription
      lock.unlock()
      return Int(existing)
    }
    lock.unlock()

    let context = Unmanaged.passRetained(self).toOpaque()
    let id = flora_ffi_subscribe(kindMask, floraClientFfiWake, context)
    guard id != 0 else {
      Unmanaged<FloraClientFfiPoller>.fromOpaque(context).release()
      return 0
    }

    Self.wakeLock.lock()
    Self.liveContext = context
    Self.wakeLock.unlock()

    let worker = Thread { [weak self] in
      self?.loop(emit: emit)
    }
    worker.name = "flora-client-ffi-poll"

    lock.lock()
    subscription = id
    running = true
    woke = false
    thread = worker
    lock.unlock()

    worker.start()
    return Int(id)
  }

  /// Unsubscribe and stop the poll thread; safe to call repeatedly.
  func stop(matching expected: UInt64? = nil) {
    lock.lock()
    if subscription == 0 || (expected != nil && expected != subscription) {
      lock.unlock()
      return
    }
    let id = subscription
    subscription = 0
    running = false
    woke = true
    lock.broadcast()
    lock.unlock()

    _ = flora_ffi_unsubscribe(id)

    Self.wakeLock.lock()
    if let context = Self.liveContext {
      Self.liveContext = nil
      Unmanaged<FloraClientFfiPoller>.fromOpaque(context).release()
    }
    Self.wakeLock.unlock()

    thread = nil
  }

  /// One manual drain; the caller takes the frames instead of the poll loop.
  func drainNow() -> [[String: Any]] {
    pollFrames()
  }

  func signalWake() {
    lock.lock()
    woke = true
    lock.signal()
    lock.unlock()
  }

  private func loop(emit: @escaping ([[String: Any]]) -> Void) {
    while true {
      lock.lock()
      if !running {
        lock.unlock()
        return
      }
      if !woke {
        _ = lock.wait(until: Date(timeIntervalSinceNow: Self.safetyTick))
      }
      woke = false
      let alive = running
      lock.unlock()
      if !alive {
        return
      }
      let frames = pollFrames()
      if !frames.isEmpty {
        emit(frames)
      }
    }
  }

  private func pollFrames() -> [[String: Any]] {
    while true {
      let requested = capacity
      var written = 0
      var frames: [[String: Any]] = []
      let buffer = UnsafeMutablePointer<UInt8>.allocate(capacity: requested)
      let status = flora_ffi_poll_events(buffer, requested, &written)
      if status == 0 && written > 0 {
        frames = FloraClientFfiFrames.decode(Data(bytes: buffer, count: written))
      }
      buffer.deallocate()

      if status == 0 {
        return frames
      }
      // FFI_BUFFER_TOO_SMALL: `written` is the required size; grow once and retry.
      if status == -2 && written > requested && written <= Self.maxDrainBytes {
        capacity = written
        continue
      }
      return []
    }
  }
}
