package expo.modules.floraclientffi

import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * Background reader of the FFI event queue.
 *
 * `ffi_poll_events` is the only reader (`ffi_abi.md` §1), so one poll thread drains after every
 * subscription wake and on a slow safety tick: a lost wake only delays delivery, because the core
 * keeps the events. `stop()` unsubscribes first, which is what removes the Rust wake callback.
 *
 * A session has one subscription and one mask; [start] is idempotent while the thread runs.
 */
internal class FloraClientFfiPoller(
  private val onFrames: (List<FloraClientFfiFrame>) -> Unit,
) {
  private val lock = ReentrantLock()
  private val wakeSignal = lock.newCondition()
  private var woke = false
  private var running = false
  private var thread: Thread? = null
  private var currentSubscription = 0L
  private var capacity = INITIAL_CAPACITY

  val subscriptionId: Long
    get() = lock.withLock { currentSubscription }

  /** Subscribe and start the poll thread; `0` when the core refuses the subscription. */
  fun start(kindMask: Int): Long {
    lock.withLock {
      if (running) {
        return currentSubscription
      }
    }

    FloraClientFfiNative.wakeHandler = { wakeUp() }
    val id = try {
      FloraClientFfiNative.flora_ffi_subscribe(kindMask)
    } catch (_: UnsatisfiedLinkError) {
      0L
    }
    if (id == 0L) {
      FloraClientFfiNative.wakeHandler = null
      return 0L
    }

    lock.withLock {
      currentSubscription = id
      running = true
      woke = false
      thread = Thread({ loop() }, "flora-client-ffi-poll").also {
        it.isDaemon = true
        it.start()
      }
      return id
    }
  }

  /** Unsubscribe and stop the poll thread; safe to call repeatedly. */
  fun stop() {
    val id = lock.withLock {
      if (!running && currentSubscription == 0L) {
        return
      }
      running = false
      woke = true
      wakeSignal.signalAll()
      val current = currentSubscription
      currentSubscription = 0L
      FloraClientFfiNative.wakeHandler = null
      current
    }

    if (id != 0L) {
      runCatching { FloraClientFfiNative.flora_ffi_unsubscribe(id) }
    }
    thread?.join(STOP_JOIN_MS)
    thread = null
  }

  /** One manual drain; the caller takes the frames instead of [onFrames]. */
  fun drainNow(): List<FloraClientFfiFrame> {
    val collected = ArrayList<FloraClientFfiFrame>()
    try {
      drainInto { collected.addAll(it) }
    } catch (_: IllegalArgumentException) {
      // A malformed stream is a core bug; report what was decoded so far to the caller.
    } catch (_: UnsatisfiedLinkError) {
      // The library disappeared; the caller still gets an empty list instead of a crash.
    }
    return collected
  }

  fun wakeUp() {
    lock.withLock {
      woke = true
      wakeSignal.signal()
    }
  }

  private fun loop() {
    while (true) {
      val shouldRun = lock.withLock {
        if (!running) {
          return
        }
        if (!woke) {
          wakeSignal.await(SAFETY_TICK_MS, TimeUnit.MILLISECONDS)
        }
        woke = false
        running
      }
      if (!shouldRun) {
        return
      }
      try {
        drainInto(onFrames)
      } catch (_: IllegalArgumentException) {
        // Keep the loop alive: the next tick retries and the core still holds undelivered events.
      } catch (_: UnsatisfiedLinkError) {
        return
      }
    }
  }

  private fun drainInto(sink: (List<FloraClientFfiFrame>) -> Unit) {
    while (true) {
      val report = LongArray(2)
      val bytes = FloraClientFfiNative.flora_ffi_poll_events(capacity, report)
      when (report[0].toInt()) {
        STATUS_OK -> {
          if (bytes != null && bytes.isNotEmpty()) {
            val frames = FloraClientFfiFrames.decode(bytes)
            if (frames.isNotEmpty()) {
              sink(frames)
            }
          }
          return
        }
        STATUS_BUFFER_TOO_SMALL -> {
          val required = report[1]
          if (required <= capacity || required > MAX_DRAIN_BYTES) {
            return
          }
          capacity = required.toInt()
        }
        else -> return
      }
    }
  }

  private companion object {
    /** Mirrors `FLORA_FFI_OK` / `FLORA_FFI_BUFFER_TOO_SMALL` of `include/flora_client_ffi.h`. */
    const val STATUS_OK = 0
    const val STATUS_BUFFER_TOO_SMALL = -2

    const val INITIAL_CAPACITY = 64 * 1024

    /** One queue limit worth of frames: `FLORA_FFI_CRITICAL_QUEUE_LIMIT` * (envelope + payload). */
    const val MAX_DRAIN_BYTES = 64 * (24 + 256 * 1024)

    const val SAFETY_TICK_MS = 250L
    const val STOP_JOIN_MS = 500L
  }
}
