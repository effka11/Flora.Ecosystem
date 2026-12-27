package social.flora.mobile.app

import android.os.SystemClock
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.zIndex
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraActivity
import social.flora.ui.FloraActivityReason
import social.flora.ui.shouldSkipFloraMotion

/** RN `tab_route_transition.tsx` reveal timings captured from the token set. */
data class FloraTabRevealTiming(
    val delayMs: Int = FloraMotion.TAB_TRANSITION_DELAY_MS,
    val durationMs: Int = FloraMotion.TAB_TRANSITION_DURATION_MS,
    val clearMs: Int = FloraMotion.ROUTE_TRANSITION_CLEAR_MS,
)

val FloraTabRevealSpec = FloraTabRevealTiming()

/**
 * Pure port of RN `createRouteTransitionBusyController`
 * (`lib/route_transition_busy.ts`): holds the ROUTE activity reason from cover
 * until the reveal fade finishes; a later cover/reset bumps the generation so
 * a stale fade callback cannot clear a newer hold.
 */
class FloraRouteBusyController(
    private val onBusy: (Boolean) -> Unit = {},
) {
    var generation: Long = 0L
        private set
    var isBusy: Boolean = false
        private set
    private var disposed: Boolean = false

    fun cover() {
        if (disposed) return
        generation += 1
        setBusy(true)
    }

    fun reveal(): Long = generation

    fun finishReveal(lease: Long) {
        if (disposed || lease != generation) return
        setBusy(false)
    }

    fun reset() {
        if (disposed) return
        generation += 1
        setBusy(false)
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        isBusy = false
        onBusy(false)
    }

    private fun setBusy(next: Boolean) {
        isBusy = next
        onBusy(next)
    }
}

/** Payload of RN `revealSafetyTimer`: cover reset vs reveal busy release. */
enum class FloraRouteCoverSafety {
    NONE,
    RESET_COVER,
    FINISH_REVEAL,
}

/** Result of processing a safety deadline in [FloraTabRouteCoverState.tick]. */
enum class FloraCoverTick {
    NONE,
    COVER_RESET,
    REVEAL_FINISHED,
}

/**
 * Pure port of `useTabRouteTransition` (`components/tab_route_transition.tsx`):
 * cover overlay commits at opacity 1, reveal fades 1 → 0 after
 * `TAB_TRANSITION_DELAY_MS` over `TAB_TRANSITION_DURATION_MS` with
 * `FloraEasing.Open`, and a safety deadline (`ROUTE_TRANSITION_CLEAR_MS`)
 * resets a cover that never revealed or releases a stalled reveal busy hold.
 */
class FloraTabRouteCoverState(
    val busy: FloraRouteBusyController = FloraRouteBusyController(),
) {
    var coverActive: Boolean = false
        private set
    var opacity: Float = 0f
        private set
    var safety: FloraRouteCoverSafety = FloraRouteCoverSafety.NONE
        private set
    var safetyDeadlineMs: Long? = null
        private set
    var animationGeneration: Long = 0L
        private set
    var activeRevealToken: Long? = null
        private set
    private var busyLease: Long? = null

    val hasPendingSafety: Boolean get() = safety != FloraRouteCoverSafety.NONE && safetyDeadlineMs != null

    fun cover(skip: Boolean, nowMs: Long): Boolean {
        if (skip) return false
        coverActive = true
        busy.cover()
        opacity = 1f
        animationGeneration += 1
        activeRevealToken = null
        busyLease = null
        safety = FloraRouteCoverSafety.RESET_COVER
        safetyDeadlineMs = nowMs + FloraMotion.ROUTE_TRANSITION_CLEAR_MS
        return true
    }

    /** RN reveal: returns the fade token, or null when no reveal started. */
    fun reveal(skip: Boolean, nowMs: Long): Long? {
        if (skip) {
            reset()
            return null
        }
        if (!coverActive) return null
        coverActive = false
        val lease = busy.reveal()
        animationGeneration += 1
        activeRevealToken = animationGeneration
        busyLease = lease
        safety = FloraRouteCoverSafety.FINISH_REVEAL
        safetyDeadlineMs = nowMs + FloraMotion.ROUTE_TRANSITION_CLEAR_MS
        return animationGeneration
    }

    fun completeReveal(token: Long) {
        if (token != animationGeneration) return
        if (activeRevealToken == null) return
        activeRevealToken = null
        val lease = busyLease
        busyLease = null
        clearSafety()
        opacity = 0f
        if (lease != null) busy.finishReveal(lease)
    }

    fun tick(nowMs: Long): FloraCoverTick {
        val deadline = safetyDeadlineMs ?: return FloraCoverTick.NONE
        if (nowMs < deadline) return FloraCoverTick.NONE
        return when (safety) {
            FloraRouteCoverSafety.RESET_COVER -> {
                if (!coverActive) {
                    clearSafety()
                    FloraCoverTick.NONE
                } else {
                    reset()
                    FloraCoverTick.COVER_RESET
                }
            }

            FloraRouteCoverSafety.FINISH_REVEAL -> {
                clearSafety()
                activeRevealToken = null
                opacity = 0f
                val lease = busyLease
                busyLease = null
                if (lease != null) busy.finishReveal(lease)
                FloraCoverTick.REVEAL_FINISHED
            }

            FloraRouteCoverSafety.NONE -> FloraCoverTick.NONE
        }
    }

    fun reset() {
        coverActive = false
        activeRevealToken = null
        busyLease = null
        animationGeneration += 1
        clearSafety()
        opacity = 0f
        busy.reset()
    }

    fun dispose() {
        coverActive = false
        activeRevealToken = null
        busyLease = null
        animationGeneration += 1
        clearSafety()
        opacity = 0f
        busy.dispose()
    }

    private fun clearSafety() {
        safety = FloraRouteCoverSafety.NONE
        safetyDeadlineMs = null
    }
}

/** Auth and root stacks live outside the RN tabs layout. */
fun floraRouteIsShellSurface(surface: FloraSurface): Boolean =
    surface.stackKey != "auth" && surface.stackKey != "root"

/** RN `shouldCoverTabSwitch` on Android stack/section keys. */
fun floraTabRouteSwitchRequiresCover(from: FloraSurface?, to: FloraSurface?): Boolean {
    if (from == null || to == null) return false
    if (!floraRouteIsShellSurface(from) || !floraRouteIsShellSurface(to)) return false
    return from.stackKey != to.stackKey
}

/** Push transition kinds mirrored from RN `chat_push_transition.ts`. */
enum class FloraPushTransitionKind { CHAT, COMPOSE }

enum class FloraPushDirection { ENTER, EXIT }

data class FloraPushMove(
    val kind: FloraPushTransitionKind,
    val direction: FloraPushDirection,
)

/** Parent ↔ child push pairs of the chat and compose screens. */
fun floraPushMoveFor(from: FloraRoute?, to: FloraRoute?): FloraPushMove? = when {
    from == null || to == null -> null
    from.surface == FloraSurface.MESSAGES && to.surface == FloraSurface.MESSAGES_THREAD ->
        FloraPushMove(FloraPushTransitionKind.CHAT, FloraPushDirection.ENTER)

    from.surface == FloraSurface.FEED && to.surface == FloraSurface.FEED_COMPOSE ->
        FloraPushMove(FloraPushTransitionKind.COMPOSE, FloraPushDirection.ENTER)

    from.surface == FloraSurface.MESSAGES_THREAD && to.surface == FloraSurface.MESSAGES ->
        FloraPushMove(FloraPushTransitionKind.CHAT, FloraPushDirection.EXIT)

    from.surface == FloraSurface.FEED_COMPOSE && to.surface == FloraSurface.FEED ->
        FloraPushMove(FloraPushTransitionKind.COMPOSE, FloraPushDirection.EXIT)

    else -> null
}

fun floraPushIncomingTranslateX(progress: Float, widthPx: Float): Float = (1f - progress) * widthPx

fun floraPushOutgoingParallaxPx(progress: Float, widthPx: Float): Float =
    -FloraMotion.CHAT_PUSH_PARALLAX * widthPx * progress

fun floraPushDimAlpha(progress: Float): Float = FloraMotion.CHAT_PUSH_DIM * progress

private fun floraPushScreen(surface: FloraSurface): Boolean =
    surface == FloraSurface.MESSAGES_THREAD || surface == FloraSurface.FEED_COMPOSE

/** Push slide timings: enter and exit share `OPEN_MS` + `FloraEasing.Open`. */
data class FloraPushTiming(
    val durationMs: Int = FloraMotion.OPEN_MS,
    val claimTimeoutMs: Int = FloraMotion.CHAT_CLAIM_TIMEOUT_MS,
)

val FloraPushSpec = FloraPushTiming()

enum class FloraPushCoverPhase { IDLE, ARMED, ENTERING, EXITING }

/**
 * Pure port of RN `createCoverPush` (`lib/chat_push_transition.ts`):
 * arm before push, claim on the incoming screen mount, claim timeout
 * `CHAT_CLAIM_TIMEOUT_MS`, mirror exit with the same durations, and reset.
 */
class FloraPushCoverState(
    private val onActiveChanged: (Boolean) -> Unit = {},
) {
    var phase: FloraPushCoverPhase = FloraPushCoverPhase.IDLE
        private set
    var progress: Float = 0f
        private set
    var armDeadlineMs: Long? = null
        private set
    var kind: FloraPushTransitionKind? = null
        private set
    var generation: Long = 0L
        private set
    var disposed: Boolean = false
        private set
    private var active: Boolean = false

    fun armEnter(kind: FloraPushTransitionKind, nowMs: Long, skip: Boolean): Boolean {
        if (disposed || skip) return false
        phase = FloraPushCoverPhase.ARMED
        this.kind = kind
        armDeadlineMs = nowMs + FloraMotion.CHAT_CLAIM_TIMEOUT_MS
        progress = 0f
        setActive(true)
        return true
    }

    fun isEnterArmed(skip: Boolean): Boolean = phase == FloraPushCoverPhase.ARMED && !skip

    fun primeEnter(kind: FloraPushTransitionKind) {
        if (disposed) return
        phase = FloraPushCoverPhase.ARMED
        this.kind = kind
        armDeadlineMs = null
        setActive(true)
    }

    /** RN `runEnter`: returns true when the slide should play. */
    fun claimEnter(nowMs: Long, skip: Boolean): Boolean {
        if (disposed) return false
        val timedOut = armDeadlineMs?.let { nowMs > it } ?: false
        val play = phase == FloraPushCoverPhase.ARMED && !skip && !timedOut
        armDeadlineMs = null
        if (!play) {
            phase = FloraPushCoverPhase.IDLE
            progress = 1f
            setActive(false)
            return false
        }
        phase = FloraPushCoverPhase.ENTERING
        progress = 0f
        generation += 1
        return true
    }

    fun onEnterFinished(completed: Boolean) {
        if (disposed || phase != FloraPushCoverPhase.ENTERING || !completed) return
        phase = FloraPushCoverPhase.IDLE
        progress = 1f
        setActive(false)
    }

    /** RN `runExit`: returns true when the mirrored slide should play. */
    fun startExit(skip: Boolean, force: Boolean = false): Boolean {
        if (disposed) return false
        if (skip || (!force && progress <= 0.01f)) return false
        phase = FloraPushCoverPhase.EXITING
        armDeadlineMs = null
        generation += 1
        setActive(true)
        return true
    }

    fun onExitFinished() {
        if (disposed || phase != FloraPushCoverPhase.EXITING) return
        phase = FloraPushCoverPhase.IDLE
        progress = 0f
        setActive(false)
    }

    /** Claim timeout safety: resets a stalled pending arm. */
    fun onClaimTimeout(nowMs: Long): Boolean {
        if (disposed || phase != FloraPushCoverPhase.ARMED) return false
        val deadline = armDeadlineMs ?: return false
        if (nowMs < deadline) return false
        armDeadlineMs = null
        phase = FloraPushCoverPhase.IDLE
        progress = 1f
        setActive(false)
        return true
    }

    fun settle(covered: Boolean) {
        if (disposed) return
        armDeadlineMs = null
        phase = FloraPushCoverPhase.IDLE
        progress = if (covered) 1f else 0f
        setActive(false)
    }

    fun reset() {
        armDeadlineMs = null
        phase = FloraPushCoverPhase.IDLE
        progress = 0f
        setActive(false)
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        armDeadlineMs = null
        phase = FloraPushCoverPhase.IDLE
        progress = 0f
        active = false
        onActiveChanged(false)
    }

    private fun setActive(next: Boolean) {
        if (active == next) return
        active = next
        onActiveChanged(next)
    }
}

/** Compose driver of the tab/drawer cover overlay. */
@Stable
class FloraTabRouteMotionController(
    private val enabled: Boolean,
) {
    private val owner = Any()
    private val busy = FloraRouteBusyController { active ->
        FloraActivity.set(owner, FloraActivityReason.ROUTE, active)
    }
    private val machine = FloraTabRouteCoverState(busy)

    var reduceMotion: Boolean? = null

    var overlayOpacity by mutableFloatStateOf(0f)
        private set
    var revealToken by mutableLongStateOf(0L)
        private set
    var activeReveal by mutableLongStateOf(0L)
        private set
    var safetyToken by mutableLongStateOf(0L)
        private set
    var hasPendingSafety by mutableStateOf(false)
        private set

    private var lastSurface: FloraSurface? = null
    private var observedSurface: Boolean = false
    private var disposed: Boolean = false

    fun observeRoute(surface: FloraSurface?, nowMs: Long) {
        if (disposed) return
        if (!observedSurface) {
            observedSurface = true
            lastSurface = surface
            return
        }
        if (surface == lastSurface) return
        val previous = lastSurface
        lastSurface = surface
        if (floraTabRouteSwitchRequiresCover(previous, surface)) {
            cover(nowMs)
            return
        }
        if (surface == null || !floraRouteIsShellSurface(surface)) {
            if (machine.coverActive || busy.isBusy || overlayOpacity > 0f) reset()
        }
    }

    fun onRouteCommitted(nowMs: Long) {
        if (disposed) return
        if (currentSkip()) {
            if (machine.coverActive || busy.isBusy || overlayOpacity > 0f) reset()
            return
        }
        if (!machine.coverActive) return
        val token = machine.reveal(skip = false, nowMs = nowMs) ?: return
        activeReveal = token
        hasPendingSafety = machine.hasPendingSafety
        revealToken += 1
        safetyToken += 1
    }

    fun onRevealFrame(value: Float) {
        overlayOpacity = value.coerceIn(0f, 1f)
    }

    fun onRevealFinished(token: Long) {
        if (disposed || token != activeReveal) return
        machine.completeReveal(token)
        overlayOpacity = 0f
        activeReveal = 0L
        hasPendingSafety = machine.hasPendingSafety
        safetyToken += 1
    }

    fun safetyRemainingMs(): Long {
        val deadline = machine.safetyDeadlineMs ?: return 0L
        return (deadline - SystemClock.uptimeMillis()).coerceAtLeast(0L)
    }

    fun onSafetyTimeout(token: Long) {
        if (disposed || token != safetyToken) return
        when (machine.tick(SystemClock.uptimeMillis())) {
            FloraCoverTick.NONE -> {
                hasPendingSafety = machine.hasPendingSafety
                if (machine.hasPendingSafety) safetyToken += 1
            }

            FloraCoverTick.COVER_RESET -> {
                overlayOpacity = 0f
                activeReveal = 0L
                hasPendingSafety = false
                revealToken += 1
                safetyToken += 1
            }

            FloraCoverTick.REVEAL_FINISHED -> {
                overlayOpacity = 0f
                activeReveal = 0L
                hasPendingSafety = false
                revealToken += 1
                safetyToken += 1
            }
        }
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        machine.dispose()
        FloraActivity.clearOwner(owner)
        overlayOpacity = 0f
        activeReveal = 0L
        hasPendingSafety = false
        revealToken += 1
        safetyToken += 1
    }

    private fun cover(nowMs: Long) {
        if (currentSkip()) return
        machine.cover(skip = false, nowMs = nowMs)
        overlayOpacity = 1f
        activeReveal = 0L
        hasPendingSafety = machine.hasPendingSafety
        revealToken += 1
        safetyToken += 1
    }

    private fun reset() {
        machine.reset()
        overlayOpacity = 0f
        activeReveal = 0L
        hasPendingSafety = false
        revealToken += 1
        safetyToken += 1
    }

    private fun currentSkip(): Boolean = !enabled || shouldSkipFloraMotion(reduceMotion)
}

@Composable
fun rememberFloraTabRouteMotion(enabled: Boolean): FloraTabRouteMotionController =
    remember(enabled) { FloraTabRouteMotionController(enabled) }

/**
 * Cover overlay above the route content and below the tab bar / drawer:
 * `palette.bg` from the top down to the tab bar height plus bottom inset.
 */
@Composable
fun FloraTabRouteRevealOverlay(
    controller: FloraTabRouteMotionController,
    modifier: Modifier = Modifier,
    bottomPadding: Dp = 0.dp,
) {
    val revealGen = controller.revealToken
    val activeReveal = controller.activeReveal
    LaunchedEffect(revealGen) {
        val token = activeReveal.takeIf { it != 0L } ?: return@LaunchedEffect
        animate(
            initialValue = 1f,
            targetValue = 0f,
            animationSpec = tween(
                durationMillis = FloraMotion.TAB_TRANSITION_DURATION_MS,
                delayMillis = FloraMotion.TAB_TRANSITION_DELAY_MS,
                easing = FloraEasing.Open,
            ),
        ) { value, _ ->
            controller.onRevealFrame(value)
        }
        controller.onRevealFinished(token)
    }
    val safetyGen = controller.safetyToken
    val pendingSafety = controller.hasPendingSafety
    LaunchedEffect(safetyGen) {
        if (!pendingSafety) return@LaunchedEffect
        val remaining = controller.safetyRemainingMs()
        if (remaining > 0L) delay(remaining)
        controller.onSafetyTimeout(safetyGen)
    }
    val opacity = controller.overlayOpacity
    if (opacity <= 0f) return
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxWidth()
            .padding(bottom = bottomPadding)
            .graphicsLayer { alpha = opacity }
            .background(palette.bg),
    )
}

/** Compose driver of the chat/compose push slide. */
@Stable
class FloraPushHostController(
    private val runtime: FloraRuntime,
) {
    private val owner = Any()
    private val cover = FloraPushCoverState { active ->
        FloraActivity.set(owner, FloraActivityReason.ROUTE, active)
    }

    var reduceMotion: Boolean? = null
    var enabled: Boolean = true

    var currentRoute by mutableStateOf<FloraRoute?>(null)
        private set
    var currentSlot by mutableIntStateOf(0)
        private set
    var currentGeneration by mutableLongStateOf(0L)
        private set
    var outgoingRoute by mutableStateOf<FloraRoute?>(null)
        private set
    var outgoingSlot by mutableIntStateOf(1)
        private set
    var outgoingGeneration by mutableLongStateOf(0L)
        private set
    var direction by mutableStateOf<FloraPushDirection?>(null)
        private set
    var progress by mutableFloatStateOf(1f)
        private set
    var transitionId by mutableLongStateOf(0L)
        private set

    private var lastObservedRoute: FloraRoute? = null
    private var observed: Boolean = false
    private var active: Boolean = false
    private var disposed: Boolean = false

    fun onRouteObserved(route: FloraRoute?, nowMs: Long) {
        if (disposed) return
        if (!observed) {
            observed = true
            lastObservedRoute = route
            currentRoute = route
            currentSlot = 0
            currentGeneration += 1
            outgoingRoute = null
            outgoingGeneration = 0
            direction = null
            progress = 1f
            cover.settle(covered = route?.surface?.let(::floraPushScreen) == true)
            return
        }
        if (route == lastObservedRoute) return
        val previous = lastObservedRoute
        lastObservedRoute = route
        if (active) {
            // A new route change destroys the in-flight transition and settles.
            cancelActive()
            settleTo(route)
            return
        }
        val skip = currentSkip()
        val move = floraPushMoveFor(previous, route)
        if (route == null || skip || move == null) {
            settleTo(route)
            return
        }
        when (move.direction) {
            FloraPushDirection.ENTER -> {
                if (previous == null || !cover.armEnter(move.kind, nowMs, skip = false)) {
                    settleTo(route)
                    return
                }
                promoteToOutgoing()
                assignCurrent(route)
                direction = FloraPushDirection.ENTER
                progress = 0f
                active = true
                transitionId += 1
            }

            FloraPushDirection.EXIT -> {
                if (!cover.startExit(skip = false)) {
                    settleTo(route)
                    return
                }
                promoteToOutgoing()
                assignCurrent(route)
                direction = FloraPushDirection.EXIT
                progress = 1f
                active = true
                transitionId += 1
            }
        }
    }

    fun onClaimTimeoutFired(id: Long) {
        if (disposed || id != transitionId) return
        if (!cover.onClaimTimeout(SystemClock.uptimeMillis())) return
        progress = 1f
        outgoingRoute = null
        direction = null
        active = false
        transitionId += 1
    }

    suspend fun playTransition(id: Long) {
        if (disposed || id != transitionId) return
        when (direction) {
            FloraPushDirection.ENTER -> playEnter(id)
            FloraPushDirection.EXIT -> playExit(id)
            null -> Unit
        }
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        transitionId += 1
        active = false
        outgoingRoute = null
        direction = null
        cover.dispose()
        FloraActivity.clearOwner(owner)
    }

    private suspend fun playEnter(id: Long) {
        coroutineScope {
            val timeoutJob = launch {
                delay(FloraMotion.CHAT_CLAIM_TIMEOUT_MS.toLong())
                onClaimTimeoutFired(id)
            }
            // The armed incoming screen commits its first frame off the right edge.
            withFrameNanos { }
            if (disposed || id != transitionId) return@coroutineScope
            timeoutJob.cancel()
            val play = cover.claimEnter(SystemClock.uptimeMillis(), currentSkip())
            if (!play) {
                finishSkippedEnter(id)
                return@coroutineScope
            }
            animate(
                initialValue = 0f,
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraMotion.OPEN_MS,
                    easing = FloraEasing.Open,
                ),
            ) { value, _ ->
                if (id == transitionId) progress = value
            }
            if (disposed || id != transitionId) return@coroutineScope
            cover.onEnterFinished(completed = true)
            progress = 1f
            clearOutgoing()
        }
    }

    private suspend fun playExit(id: Long) {
        animate(
            initialValue = 1f,
            targetValue = 0f,
            animationSpec = tween(
                durationMillis = FloraMotion.OPEN_MS,
                easing = FloraEasing.Open,
            ),
        ) { value, _ ->
            if (id == transitionId) progress = value
        }
        if (disposed || id != transitionId) return
        cover.onExitFinished()
        progress = 0f
        clearOutgoing()
    }

    private fun finishSkippedEnter(id: Long) {
        if (disposed || id != transitionId) return
        progress = 1f
        clearOutgoing()
    }

    private fun cancelActive() {
        if (!active) return
        active = false
        transitionId += 1
        outgoingRoute = null
        direction = null
        progress = 1f
        cover.reset()
    }

    private fun settleTo(route: FloraRoute?) {
        val previousSurface = currentRoute?.surface
        outgoingRoute = null
        direction = null
        if (route != null && previousSurface == route.surface && currentRoute != null) {
            currentRoute = route
        } else {
            assignCurrent(route)
        }
        progress = 1f
        active = false
        cover.settle(covered = route?.surface?.let(::floraPushScreen) == true)
    }

    private fun promoteToOutgoing() {
        outgoingRoute = currentRoute
        outgoingSlot = currentSlot
        outgoingGeneration = currentGeneration
    }

    private fun assignCurrent(route: FloraRoute?) {
        currentRoute = route
        currentSlot = 1 - currentSlot
        currentGeneration += 1
    }

    private fun clearOutgoing() {
        outgoingRoute = null
        direction = null
        active = false
        // Deliberately keep transitionId: the running effect completes normally.
    }

    private fun currentSkip(): Boolean = !enabled || shouldSkipFloraMotion(reduceMotion)
}

/**
 * Route content host: renders the active screen with parallax/dim for the
 * outgoing list and the incoming screen sliding from the right. The outgoing
 * screen is composed only while a transition is active; a route change during
 * an animation destroys the transition cleanly.
 */
@Composable
fun FloraRouteMotionHost(
    route: FloraRoute?,
    runtime: FloraRuntime,
    enabled: Boolean,
    reduceMotion: Boolean?,
    modifier: Modifier = Modifier,
) {
    val controller = remember(runtime) { FloraPushHostController(runtime) }
    controller.enabled = enabled
    controller.reduceMotion = reduceMotion
    controller.onRouteObserved(route, SystemClock.uptimeMillis())
    DisposableEffect(controller) {
        onDispose { controller.dispose() }
    }
    val id = controller.transitionId
    LaunchedEffect(id) {
        controller.playTransition(id)
    }
    val widthPx = with(LocalDensity.current) {
        LocalConfiguration.current.screenWidthDp.dp.toPx()
    }
    val currentRoute = controller.currentRoute
    val currentSlot = controller.currentSlot
    val currentGeneration = controller.currentGeneration
    val outgoingRoute = controller.outgoingRoute
    val outgoingSlot = controller.outgoingSlot
    val outgoingGeneration = controller.outgoingGeneration
    val direction = controller.direction
    val progress = controller.progress
    Box(modifier = modifier.fillMaxSize()) {
        FloraRouteLayer(
            slot = 0,
            runtime = runtime,
            currentRoute = currentRoute,
            currentSlot = currentSlot,
            currentGeneration = currentGeneration,
            outgoingRoute = outgoingRoute,
            outgoingSlot = outgoingSlot,
            outgoingGeneration = outgoingGeneration,
            direction = direction,
            progress = progress,
            widthPx = widthPx,
        )
        FloraRouteLayer(
            slot = 1,
            runtime = runtime,
            currentRoute = currentRoute,
            currentSlot = currentSlot,
            currentGeneration = currentGeneration,
            outgoingRoute = outgoingRoute,
            outgoingSlot = outgoingSlot,
            outgoingGeneration = outgoingGeneration,
            direction = direction,
            progress = progress,
            widthPx = widthPx,
        )
    }
}

@Composable
private fun FloraRouteLayer(
    slot: Int,
    runtime: FloraRuntime,
    currentRoute: FloraRoute?,
    currentSlot: Int,
    currentGeneration: Long,
    outgoingRoute: FloraRoute?,
    outgoingSlot: Int,
    outgoingGeneration: Long,
    direction: FloraPushDirection?,
    progress: Float,
    widthPx: Float,
) {
    val isCurrent = currentRoute != null && currentSlot == slot
    val isOutgoing = outgoingRoute != null && outgoingSlot == slot
    val route = when {
        isCurrent -> currentRoute
        isOutgoing -> outgoingRoute
        else -> null
    } ?: return
    val generation = if (isCurrent) currentGeneration else outgoingGeneration
    val isEnter = outgoingRoute != null && direction == FloraPushDirection.ENTER
    val isExit = outgoingRoute != null && direction == FloraPushDirection.EXIT
    val layerZ = when {
        isCurrent && isEnter -> 1f
        isOutgoing && isExit -> 1f
        else -> 0f
    }
    val translationX = when {
        isCurrent && isEnter -> floraPushIncomingTranslateX(progress, widthPx)
        isCurrent && isExit -> floraPushOutgoingParallaxPx(progress, widthPx)
        isOutgoing && isEnter -> floraPushOutgoingParallaxPx(progress, widthPx)
        isOutgoing && isExit -> floraPushIncomingTranslateX(progress, widthPx)
        else -> 0f
    }
    val dimAlpha = when {
        isCurrent && isExit -> floraPushDimAlpha(progress)
        isOutgoing && isEnter -> floraPushDimAlpha(progress)
        else -> 0f
    }.coerceIn(0f, 1f)
    key(slot) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .zIndex(layerZ)
                .graphicsLayer { this.translationX = translationX },
        ) {
            key(generation) {
                FloraSurfaceScreen(
                    route = route,
                    runtime = runtime,
                    modifier = Modifier.fillMaxSize(),
                )
            }
            if (dimAlpha > 0f) {
                Box(
                    modifier = Modifier
                        .fillMaxSize()
                        .background(Color.Black.copy(alpha = dimAlpha)),
                )
            }
        }
    }
}
