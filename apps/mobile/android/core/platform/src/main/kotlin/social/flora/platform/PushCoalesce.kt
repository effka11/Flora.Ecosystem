package social.flora.platform

import android.os.Handler
import android.os.Looper

/** Cancellable scheduled task returned by [PushTimerScheduler]. */
fun interface PushCancellable {
    fun cancel()
}

/** Timer seam so coalescing logic is deterministic in JVM tests. */
interface PushTimerScheduler {
    fun schedule(delayMs: Long, task: () -> Unit): PushCancellable
}

/** Main-looper scheduler used by the Android shell. */
class HandlerPushTimerScheduler(
    looper: Looper = Looper.getMainLooper(),
) : PushTimerScheduler {
    private val handler = Handler(looper)

    override fun schedule(delayMs: Long, task: () -> Unit): PushCancellable {
        val runnable = Runnable { task() }
        handler.postDelayed(runnable, delayMs)
        return PushCancellable { handler.removeCallbacks(runnable) }
    }
}

/**
 * Shared scroll-activity registry (subset of `scroll_activity.ts`): busy while
 * any owner reports an active reason; listeners fire on settled flips only.
 */
class ScrollSettledGate {
    private val active = HashMap<Any, MutableSet<String>>()
    private val listeners = LinkedHashSet<(Boolean) -> Unit>()
    private var settled = true

    fun setActivity(owner: Any, reason: String, active: Boolean) {
        val reasons = this.active.getOrPut(owner) { LinkedHashSet() }
        if (active) {
            reasons.add(reason)
            this.active[owner] = reasons
        } else {
            reasons.remove(reason)
            if (reasons.isEmpty()) this.active.remove(owner)
        }
        refresh()
    }

    fun clearOwner(owner: Any) {
        if (active.remove(owner) != null) refresh()
    }

    fun isSettled(): Boolean = settled

    fun subscribe(listener: (Boolean) -> Unit): PushCancellable {
        listeners.add(listener)
        return PushCancellable { listeners.remove(listener) }
    }

    fun reset() {
        active.clear()
        listeners.clear()
        settled = true
    }

    private fun refresh() {
        val next = active.values.all { it.isEmpty() }
        if (next == settled) return
        settled = next
        for (listener in listeners.toList()) listener(settled)
    }
}

/**
 * Debounced list refresh triggered by push events (port of
 * `conversations_push_coalesce.ts` / `notifications_push_coalesce.ts`):
 * - default delay 400 ms, focused list 100 ms;
 * - a new schedule cancels the pending timer and any idle wait;
 * - while scroll is busy the task waits for the shared settled flip.
 */
class PushCoalescer(
    private val scheduler: PushTimerScheduler,
    private val scroll: ScrollSettledGate,
    private val defaultDelayMs: Long = DEFAULT_COALESCE_MS,
    private val focusedDelayMs: Long = FOCUSED_COALESCE_MS,
) {
    var focused: Boolean = false

    private var pendingTimer: PushCancellable? = null
    private var idleWait: PushCancellable? = null
    private var queuedTask: (() -> Unit)? = null

    fun scheduleRefresh(task: () -> Unit) {
        pendingTimer?.cancel()
        pendingTimer = null
        clearIdleWait()
        val delay = if (focused) focusedDelayMs else defaultDelayMs
        pendingTimer = scheduler.schedule(delay) {
            pendingTimer = null
            fireRefresh(task)
        }
    }

    /** Clears pending timers/idle wait and resets focus like RN `__reset...`. */
    fun reset() {
        pendingTimer?.cancel()
        pendingTimer = null
        clearIdleWait()
        focused = false
    }

    private fun fireRefresh(task: () -> Unit) {
        if (scroll.isSettled()) {
            task()
            return
        }
        queuedTask = task
        if (idleWait != null) return
        idleWait = scroll.subscribe { settled ->
            if (!settled) return@subscribe
            val next = queuedTask
            clearIdleWait()
            next?.invoke()
        }
    }

    private fun clearIdleWait() {
        idleWait?.cancel()
        idleWait = null
        queuedTask = null
    }

    companion object {
        const val DEFAULT_COALESCE_MS = 400L
        const val FOCUSED_COALESCE_MS = 100L
    }
}

/** The two push-driven list refreshers share the scroll gate. */
class PushRefreshCoalescers(
    scheduler: PushTimerScheduler,
    private val scroll: ScrollSettledGate = ScrollSettledGate(),
) {
    val conversations = PushCoalescer(scheduler, scroll)
    val notifications = PushCoalescer(scheduler, scroll)

    fun reset() {
        conversations.reset()
        notifications.reset()
        scroll.reset()
    }
}
