package social.flora.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import kotlinx.coroutines.flow.collect

enum class FloraActivityReason {
    DRAG,
    MOMENTUM,
    TOUCH,
    PAGER,
    STRIP,
    ROUTE,
    MOUNT,
}

object FloraActivity {
    private val lock = Any()
    private val activeReasons = mutableMapOf<Any, MutableSet<FloraActivityReason>>()
    private val listeners = mutableSetOf<(Boolean) -> Unit>()
    private var settled = true

    fun set(owner: Any, reason: FloraActivityReason, active: Boolean) {
        val notifications = synchronized(lock) {
            applyReason(owner, reason, active)
            refreshLocked()
        }
        notifyListeners(notifications)
    }

    fun clearOwner(owner: Any) {
        val notifications = synchronized(lock) {
            if (!activeReasons.containsKey(owner)) {
                emptyList()
            } else {
                activeReasons.remove(owner)
                refreshLocked()
            }
        }
        notifyListeners(notifications)
    }

    fun setPagerBusy(owner: Any, touch: Boolean, pager: Boolean, strip: Boolean) {
        val notifications = synchronized(lock) {
            applyReason(owner, FloraActivityReason.TOUCH, touch)
            applyReason(owner, FloraActivityReason.PAGER, pager)
            applyReason(owner, FloraActivityReason.STRIP, strip)
            refreshLocked()
        }
        notifyListeners(notifications)
    }

    fun isSettled(): Boolean = synchronized(lock) { settled }

    fun subscribeSettled(listener: (Boolean) -> Unit): () -> Unit {
        synchronized(lock) {
            listeners += listener
        }
        return {
            synchronized(lock) {
                listeners -= listener
            }
        }
    }

    private fun applyReason(owner: Any, reason: FloraActivityReason, active: Boolean) {
        if (active) {
            activeReasons.getOrPut(owner) { mutableSetOf() } += reason
            return
        }
        val reasons = activeReasons[owner] ?: return
        reasons -= reason
        if (reasons.isEmpty()) activeReasons.remove(owner)
    }

    private fun refreshLocked(): List<(Boolean) -> Unit> {
        val next = activeReasons.values.all { it.isEmpty() }
        if (next == settled) return emptyList()
        settled = next
        return listeners.toList()
    }

    private fun notifyListeners(notifications: List<(Boolean) -> Unit>) {
        if (notifications.isEmpty()) return
        val current = isSettled()
        notifications.forEach { it(current) }
    }
}

@Composable
fun FloraListScrollActivity(state: LazyListState, owner: Any) {
    LaunchedEffect(state, owner) {
        snapshotFlow { state.isScrollInProgress }
            .collect { FloraActivity.set(owner, FloraActivityReason.DRAG, it) }
    }
    DisposableEffect(owner) {
        onDispose { FloraActivity.clearOwner(owner) }
    }
}

@Composable
fun FloraScrollActivity(state: ScrollState, owner: Any) {
    LaunchedEffect(state, owner) {
        snapshotFlow { state.isScrollInProgress }
            .collect { FloraActivity.set(owner, FloraActivityReason.DRAG, it) }
    }
    DisposableEffect(owner) {
        onDispose { FloraActivity.clearOwner(owner) }
    }
}
