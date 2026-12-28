package social.flora.mobile.preload

const val IDLE_TAB_PRELOAD_QUIET_MS = 400L
const val IDLE_TAB_PRELOAD_SERIAL_GAP_MS = 120L

enum class IdleTabStage {
    MESSAGES, NOTIFICATIONS, PROFILE, MUSIC, PEOPLE, COMMUNITIES, SETTINGS, SEARCH, CONTRIBUTE;

    val predecessor: IdleTabStage? get() = entries.getOrNull(ordinal - 1)
}

data class IdleTabPreloadGate(
    val platform: String,
    val appActive: Boolean,
    val dataSuccess: Boolean,
    val scrollSettled: Boolean,
    val quietForMs: Long,
    val tabActive: Boolean,
    val alreadyPrefetched: Boolean,
    val predecessorComplete: Boolean,
    val predecessorCompleteForMs: Long,
)

fun canPrefetchIdleTab(gate: IdleTabPreloadGate): Boolean = with(gate) {
    platform == "android" && appActive && dataSuccess && scrollSettled &&
        quietForMs >= IDLE_TAB_PRELOAD_QUIET_MS && predecessorComplete &&
        predecessorCompleteForMs >= IDLE_TAB_PRELOAD_SERIAL_GAP_MS && !tabActive && !alreadyPrefetched
}

data class IdleTabPrefetchFireGate(
    val cancelled: Boolean,
    val platform: String,
    val appActive: Boolean,
    val dataSuccess: Boolean,
    val scrollSettled: Boolean,
    val quietForMs: Long,
    val tabActive: Boolean,
    val predecessorComplete: Boolean,
    val predecessorCompleteForMs: Long,
)

fun canRunQueuedIdleTabPrefetch(gate: IdleTabPrefetchFireGate): Boolean = with(gate) {
    !cancelled && canPrefetchIdleTab(IdleTabPreloadGate(
        platform, appActive, dataSuccess, scrollSettled, quietForMs, tabActive,
        false, predecessorComplete, predecessorCompleteForMs,
    ))
}

data class IdleTabPreloadSnapshot(
    val platform: String,
    val appActive: Boolean,
    val dataSuccess: Boolean,
    val tabActive: Boolean,
    val predecessorComplete: Boolean,
    val predecessorCompleteForMs: Long,
)

/** Returns an idempotent cancellation function. Callbacks run on the controller's owner thread. */
typealias IdlePreloadSchedule = (Long, () -> Unit) -> (() -> Unit)

/** Confined to its owner event loop, like the RN reference. No Android timer dependency. */
class IdleTabPreloadController(
    private val schedule: IdlePreloadSchedule,
    private val isScrollSettled: () -> Boolean,
    private val getSnapshot: () -> IdleTabPreloadSnapshot,
    private val prefetch: () -> Unit,
    private val onSkip: () -> Unit = {},
    private val now: () -> Long = { System.currentTimeMillis() },
    private val quietMs: Long = IDLE_TAB_PRELOAD_QUIET_MS,
) {
    private var alreadyPrefetched = false
    private var skipLatched = false
    private var lastSettledAt: Long? = null
    private var timer: (() -> Unit)? = null
    private var disposed = false

    private fun cancelTimer() {
        timer?.invoke()
        timer = null
    }

    fun evaluate() {
        if (disposed || alreadyPrefetched) {
            cancelTimer()
            return
        }
        val snapshot = getSnapshot()
        if (snapshot.tabActive) {
            alreadyPrefetched = true
            skipLatched = true
            cancelTimer()
            onSkip()
            return
        }
        if (!isScrollSettled()) {
            lastSettledAt = null
            cancelTimer()
            return
        }
        if (lastSettledAt == null) lastSettledAt = now()
        val gate = with(snapshot) {
            IdleTabPreloadGate(platform, appActive, dataSuccess, true, quietForMs(), tabActive,
                alreadyPrefetched, predecessorComplete, predecessorCompleteForMs)
        }
        if (canPrefetchIdleTab(gate)) {
            alreadyPrefetched = true
            cancelTimer()
            prefetch()
            return
        }
        if (!snapshot.predecessorComplete || !canPrefetchIdleTab(gate.copy(
                quietForMs = quietMs,
                predecessorCompleteForMs = maxOf(gate.predecessorCompleteForMs, IDLE_TAB_PRELOAD_SERIAL_GAP_MS),
            ))) {
            cancelTimer()
            return
        }
        val wait = maxOf(quietMs - gate.quietForMs,
            IDLE_TAB_PRELOAD_SERIAL_GAP_MS - gate.predecessorCompleteForMs, 0L)
        cancelTimer()
        timer = schedule(wait) {
            timer = null
            evaluate()
        }
    }

    fun onScrollSettled(settled: Boolean) {
        if (disposed) return
        lastSettledAt = if (settled) now() else null
        if (!settled) cancelTimer()
        evaluate()
    }

    fun onAppActive(active: Boolean) {
        if (disposed) return
        if (!active) {
            lastSettledAt = null
            cancelTimer()
            return
        }
        lastSettledAt = if (isScrollSettled()) now() else null
        evaluate()
    }

    fun dispose() {
        disposed = true
        cancelTimer()
    }

    fun hasPendingTimer(): Boolean = timer != null
    fun hasPrefetched(): Boolean = alreadyPrefetched
    fun unlatch() {
        if (!disposed && !skipLatched) alreadyPrefetched = false
    }
    fun quietForMs(): Long = lastSettledAt?.takeIf { isScrollSettled() }
        ?.let { (now() - it).coerceAtLeast(0) } ?: 0
}

/** Single-flight FIFO with a release-to-start gap; confined to one event loop. */
class IdleTabPreloadSerializer(
    private val schedule: IdlePreloadSchedule,
    private val now: () -> Long = { System.currentTimeMillis() },
    private val gapMs: Long = IDLE_TAB_PRELOAD_SERIAL_GAP_MS,
    private val onInFlight: (Any, Boolean) -> Unit = { _, _ -> },
) {
    private data class Entry(
        val owner: Any,
        val job: (() -> Unit) -> Unit,
        val shouldRun: () -> Boolean,
        val onAbort: () -> Unit,
    )
    private val queue = ArrayDeque<Entry>()
    private var inflight: Any? = null
    private var lastReleasedAt: Long? = null
    private var gapTimer: (() -> Unit)? = null
    private var disposed = false

    fun enqueue(
        owner: Any,
        job: (() -> Unit) -> Unit,
        shouldRun: () -> Boolean = { true },
        onAbort: () -> Unit = {},
    ) {
        if (disposed) return
        queue.addLast(Entry(owner, job, shouldRun, onAbort))
        startNext()
    }

    private fun clearGapTimer() {
        gapTimer?.invoke()
        gapTimer = null
    }

    private fun abortHeadIfNeeded() {
        while (queue.isNotEmpty() && !queue.first().shouldRun()) {
            queue.removeFirst().onAbort()
        }
    }

    private fun startNext() {
        if (disposed || inflight != null) return
        abortHeadIfNeeded()
        if (queue.isEmpty()) return
        val remaining = lastReleasedAt?.let { gapMs - (now() - it) } ?: 0
        if (remaining > 0) {
            if (gapTimer == null) gapTimer = schedule(remaining) {
                gapTimer = null
                startNext()
            }
            return
        }
        abortHeadIfNeeded()
        if (queue.isEmpty()) return
        clearGapTimer()
        val next = queue.removeFirst()
        inflight = next.owner
        onInFlight(next.owner, true)
        var released = false
        val releaseOnce = {
            if (!released) {
                released = true
                release(next.owner)
            }
        }
        try {
            next.job(releaseOnce)
        } catch (error: Exception) {
            releaseOnce()
            throw error
        }
    }

    fun release(owner: Any) {
        if (disposed) return
        queue.removeAll { it.owner === owner }
        if (inflight !== owner) return
        onInFlight(owner, false)
        inflight = null
        lastReleasedAt = now()
        clearGapTimer()
        startNext()
    }

    fun dropQueued(owner: Any) {
        if (disposed) return
        val wasHead = queue.firstOrNull()?.owner === owner
        val removed = queue.removeAll { it.owner === owner }
        if (!removed) return
        if (wasHead) clearGapTimer()
        startNext()
    }

    fun isInFlight(): Boolean = inflight != null || queue.isNotEmpty()
    fun isOwnerInFlight(owner: Any): Boolean = inflight === owner
    fun isOwnerQueuedOrInFlight(owner: Any): Boolean = inflight === owner || queue.any { it.owner === owner }

    fun dispose() {
        disposed = true
        clearGapTimer()
        queue.clear()
        inflight?.let { onInFlight(it, false) }
        inflight = null
        lastReleasedAt = null
    }
}

fun abortQueuedIdleTabPrefetch(serializer: IdleTabPreloadSerializer, owner: Any, unlatch: () -> Unit) {
    serializer.dropQueued(owner)
    if (!serializer.isOwnerInFlight(owner)) unlatch()
}

/**
 * Retry policy for a failed idle stage: the next attempt is allowed only
 * after the 15 s default TTL, and only when a gate/route pass re-evaluates
 * the stage (no self-scheduling timer).
 */
class IdleStageRetryGate(private val retryMs: Long = FloraPreloadTtl.DEFAULT_MS) {
    private val nextAttemptAt = mutableMapOf<IdleTabStage, Long>()

    fun canAttempt(stage: IdleTabStage, nowMs: Long): Boolean =
        nextAttemptAt[stage]?.let { nowMs >= it } ?: true

    fun onSuccess(stage: IdleTabStage) {
        nextAttemptAt.remove(stage)
    }

    fun onFailure(stage: IdleTabStage, nowMs: Long) {
        nextAttemptAt[stage] = nowMs + retryMs
    }

    fun reset() {
        nextAttemptAt.clear()
    }
}

private class StageState {
    var epoch = 0L
    var completeEpoch = -1L
    var completeAt: Long? = null
    val listeners = linkedSetOf<() -> Unit>()
}

private val stageLock = Any()
private val stages = IdleTabStage.entries.associateWith { StageState() }

fun beginIdleTabPreloadEpoch(stage: IdleTabStage) {
    val listeners = synchronized(stageLock) {
        stages.getValue(stage).run {
            epoch++
            completeAt = null
            listeners.toList()
        }
    }
    listeners.forEach { it() }
}

fun markIdleTabPreloadComplete(stage: IdleTabStage, at: Long = System.currentTimeMillis()) {
    val listeners = synchronized(stageLock) {
        stages.getValue(stage).run {
            if (completeEpoch == epoch && completeAt != null) return
            completeEpoch = epoch
            completeAt = at
            listeners.toList()
        }
    }
    listeners.forEach { it() }
}

fun getIdleTabPreloadCompleteAt(stage: IdleTabStage): Long? = synchronized(stageLock) {
    stages.getValue(stage).run { completeAt.takeIf { completeEpoch == epoch } }
}

fun subscribeIdleTabPreloadComplete(stage: IdleTabStage, listener: () -> Unit): () -> Unit {
    synchronized(stageLock) { stages.getValue(stage).listeners.add(listener) }
    return { synchronized(stageLock) { stages.getValue(stage).listeners.remove(listener) }; Unit }
}
