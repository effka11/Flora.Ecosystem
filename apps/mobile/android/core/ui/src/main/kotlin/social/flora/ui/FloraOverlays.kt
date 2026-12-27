package social.flora.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.FloraSettle
import social.flora.design.FloraSheetMotion
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/**
 * Modal bottom sheet: dimmed scrim (tap to dismiss), bottom panel with drag
 * handle and vertical drag-to-dismiss. Fills the available overlay box.
 *
 * Motion mirrors RN `useEnergeticSheetMotion`: open and close both animate
 * `progress` with `OPEN_MS` + `FloraEasing.Open`; the sheet translates by
 * `(1 - progress) * windowHeight`, the backdrop draws `bg` at
 * `progress * SHEET_DIM_ALPHA`, and the sheet stays presented until the close
 * animation completes (a reopen during close restarts the open from off-screen).
 * Drag-to-dismiss settles through `FloraSettle` (150..450 ms, `FloraEasing.Open`)
 * and calls `onDismiss` only after the settle reaches progress 0.
 */
@Composable
fun FloraBottomSheet(
    visible: Boolean,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    testTag: String? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    var presented by remember { mutableStateOf(visible) }
    if (!FloraSheetMotion.shouldPresent(visible, presented)) return

    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val grid = LocalFloraGrid.current
    val density = LocalDensity.current
    val configuration = LocalConfiguration.current
    val skipMotion = shouldSkipFloraMotion(LocalFloraReduceMotion.current)
    val windowHeightPx = with(density) { configuration.screenHeightDp.dp.toPx() }
    val dismissThresholdPx = with(density) { (grid.k * 10).dp.toPx() }
    val scope = rememberCoroutineScope()
    val owner = remember { Any() }
    val progress = remember {
        Animatable(if (visible) FloraSheetMotion.firstPaintProgress(skipMotion) else 0f)
    }
    var dragOffsetPx by remember { mutableFloatStateOf(0f) }
    var dragSettleJob by remember { mutableStateOf<Job?>(null) }
    val wasOpen = remember { mutableStateOf<Boolean?>(null) }
    val latestSkip by rememberUpdatedState(skipMotion)
    val latestVisible by rememberUpdatedState(visible)
    val latestOnDismiss by rememberUpdatedState(onDismiss)
    val latestWindowHeightPx by rememberUpdatedState(windowHeightPx)

    LaunchedEffect(visible) {
        val previous = wasOpen.value
        wasOpen.value = visible
        if (FloraSheetMotion.openRising(previous, visible)) {
            presented = true
            dragSettleJob?.cancel()
            dragOffsetPx = 0f
            if (latestSkip) {
                progress.snapTo(1f)
                return@LaunchedEffect
            }
            progress.snapTo(FloraSheetMotion.firstPaintProgress(false))
            progress.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraMotion.OPEN_MS,
                    easing = FloraEasing.Open,
                ),
            )
            return@LaunchedEffect
        }
        val falling = FloraSheetMotion.closeFalling(previous, visible) ||
            (previous == null && !visible && presented)
        if (falling) {
            dragSettleJob?.cancel()
            FloraActivity.set(owner, FloraActivityReason.TOUCH, false)
            val current = floraSheetDragProgress(
                progress = progress.value,
                dragOffsetPx = dragOffsetPx,
                windowHeightPx = latestWindowHeightPx,
            )
            dragOffsetPx = 0f
            if (latestSkip || current <= 0f) {
                progress.snapTo(0f)
                if (FloraSheetMotion.shouldCommitClose(latestVisible)) {
                    presented = false
                }
                return@LaunchedEffect
            }
            progress.snapTo(current)
            progress.animateTo(
                targetValue = 0f,
                animationSpec = tween(
                    durationMillis = FloraMotion.OPEN_MS,
                    easing = FloraEasing.Open,
                ),
            )
            if (FloraSheetMotion.shouldCommitClose(latestVisible)) {
                presented = false
            }
        }
    }

    DisposableEffect(owner) {
        onDispose {
            dragSettleJob?.cancel()
            FloraActivity.clearOwner(owner)
        }
    }

    val draggableState = rememberDraggableState { delta ->
        dragOffsetPx = (dragOffsetPx + delta).coerceAtLeast(0f)
    }
    val shape = RoundedCornerShape(topStart = sPx(16).dp, topEnd = sPx(16).dp)
    Box(
        modifier = modifier
            .fillMaxSize()
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .graphicsLayer {
                    alpha = floraSheetDragProgress(progress.value, dragOffsetPx, windowHeightPx)
                }
                .background(palette.bg.copy(alpha = FloraMotion.SHEET_DIM_ALPHA))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClickLabel = strings.get("mobile.common.close"),
                    role = Role.Button,
                    onClick = onDismiss,
                ),
        )
        Column(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .graphicsLayer {
                    val effective = floraSheetDragProgress(
                        progress = progress.value,
                        dragOffsetPx = dragOffsetPx,
                        windowHeightPx = windowHeightPx,
                    )
                    translationY = (1f - effective) * windowHeightPx
                }
                .clip(shape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.grayDivider, shape)
                .draggable(
                    state = draggableState,
                    orientation = Orientation.Vertical,
                    enabled = visible,
                    onDragStarted = {
                        FloraActivity.set(owner, FloraActivityReason.TOUCH, true)
                        dragSettleJob?.cancel()
                        val current = floraSheetDragProgress(
                            progress = progress.value,
                            dragOffsetPx = dragOffsetPx,
                            windowHeightPx = windowHeightPx,
                        )
                        dragOffsetPx = 0f
                        progress.snapTo(current)
                    },
                    onDragStopped = { velocity ->
                        FloraActivity.set(owner, FloraActivityReason.TOUCH, false)
                        dragSettleJob?.cancel()
                        val current = floraSheetDragProgress(
                            progress = progress.value,
                            dragOffsetPx = dragOffsetPx,
                            windowHeightPx = windowHeightPx,
                        )
                        val dismiss = floraSheetDragDismiss(
                            dragOffsetPx = dragOffsetPx,
                            velocityPxPerSec = velocity,
                            dismissThresholdPx = dismissThresholdPx,
                            dismissVelocityPxPerSec = DRAG_DISMISS_VELOCITY,
                        )
                        dragOffsetPx = 0f
                        val skip = skipMotion
                        val settleHeightPx = windowHeightPx
                        dragSettleJob = scope.launch {
                            progress.snapTo(current)
                            val target = if (dismiss) 0f else 1f
                            val duration = if (skip) {
                                null
                            } else {
                                floraSheetDragSettleMs(
                                    currentProgress = current,
                                    targetProgress = target,
                                    windowHeightPx = settleHeightPx,
                                    velocityPxPerSec = velocity,
                                )
                            }
                            if (duration == null) {
                                progress.snapTo(target)
                            } else {
                                progress.animateTo(
                                    targetValue = target,
                                    animationSpec = tween(
                                        durationMillis = duration,
                                        easing = FloraEasing.Open,
                                    ),
                                )
                            }
                            if (dismiss) {
                                ensureActive()
                                latestOnDismiss()
                            }
                        }
                    },
                )
                .padding(bottom = sPx(12).dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(vertical = sPx(6).dp),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .width(sPx(40).dp)
                        .height(sPx(4).dp)
                        .clip(RoundedCornerShape(50))
                        .background(palette.grayDivider),
                )
            }
            content()
        }
    }
}

/** One action row of a [FloraMenuSheet]. */
@Immutable
data class FloraMenuItem(
    val id: String,
    val label: String,
    val icon: ImageVector? = null,
    val destructive: Boolean = false,
    val enabled: Boolean = true,
    val onClick: () -> Unit,
)

/**
 * Action sheet menu rendered through [FloraBottomSheet].
 *
 * RN `dropdown_menu_overlay.tsx` uses `Modal animationType="fade"`, which has
 * no JS timing tokens; this Kotlin menu keeps its action-sheet resting
 * geometry and inherits RN `useEnergeticSheetMotion` from [FloraBottomSheet]
 * (`OPEN_MS` + `FloraEasing.Open` both directions, dim `SHEET_DIM_ALPHA`
 * backdrop). No separate timing is invented for the menu layer.
 */
@Composable
fun FloraMenuSheet(
    visible: Boolean,
    items: List<FloraMenuItem>,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    title: String? = null,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    FloraBottomSheet(
        visible = visible,
        onDismiss = onDismiss,
        modifier = modifier,
        testTag = testTag ?: "flora_menu_sheet",
    ) {
        if (!title.isNullOrEmpty()) {
            FloraText(
                text = title,
                style = FloraTextStyles.sectionTitle(),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = sPx(16).dp, vertical = sPx(4).dp),
            )
        }
        items.forEach { item ->
            val tint = when {
                !item.enabled -> palette.textMuted
                item.destructive -> palette.signal
                else -> palette.textPrimary
            }
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(48).dp)
                    .clickable(enabled = item.enabled, role = Role.Button) {
                        item.onClick()
                        onDismiss()
                    }
                    .padding(horizontal = sPx(16).dp, vertical = sPx(8).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (item.icon != null) {
                    FloraIcon(
                        icon = item.icon,
                        contentDescription = null,
                        tint = tint,
                        size = sPx(20).dp,
                    )
                    Spacer(Modifier.width(sPx(10).dp))
                }
                FloraText(
                    text = item.label,
                    style = FloraTextStyles.body(),
                    color = tint,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

/**
 * Centered confirmation dialog with scrim, cancel and confirm actions.
 *
 * RN `settings_confirm_modal.tsx` uses `Modal animationType="fade"` without
 * custom timings; the token-aligned equivalent is the modal layer pair:
 * fade in with `OPEN_MS` + `FloraEasing.Open`, fade out with `CLOSE_MS` +
 * `FloraEasing.Close` (see `energetic_settle.ts` dialogIn/dialogOut comments).
 * Only opacity animates, so the resting card geometry and semantics stay
 * unchanged. Confirm/dismiss callbacks run after the close fade completes
 * (instant when reduce motion is active).
 */
@Composable
fun FloraConfirmDialog(
    title: String,
    message: String,
    confirmLabel: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    cancelLabel: String = LocalFloraStrings.current.get("mobile.common.cancel"),
    destructive: Boolean = false,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(16).dp)
    val skipMotion = shouldSkipFloraMotion(LocalFloraReduceMotion.current)
    val progress = remember {
        Animatable(FloraSheetMotion.firstPaintProgress(skipMotion))
    }
    val scope = rememberCoroutineScope()
    var closing by remember { mutableStateOf(false) }

    LaunchedEffect(Unit) {
        if (skipMotion) {
            progress.snapTo(1f)
            return@LaunchedEffect
        }
        progress.snapTo(0f)
        progress.animateTo(
            targetValue = 1f,
            animationSpec = tween(
                durationMillis = FloraMotion.OPEN_MS,
                easing = FloraEasing.Open,
            ),
        )
    }

    val closeThen: (() -> Unit) -> Unit = { action ->
        if (!closing) {
            closing = true
            val reduce = skipMotion
            scope.launch {
                if (reduce) {
                    progress.snapTo(0f)
                } else {
                    progress.animateTo(
                        targetValue = 0f,
                        animationSpec = tween(
                            durationMillis = FloraMotion.CLOSE_MS,
                            easing = FloraEasing.Close,
                        ),
                    )
                }
                action()
            }
        }
    }

    Box(
        modifier = modifier
            .fillMaxSize()
            .graphicsLayer { alpha = progress.value }
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg.copy(alpha = CONFIRM_SCRIM_ALPHA))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = { closeThen(onDismiss) },
                ),
        )
        Column(
            modifier = Modifier
                .padding(horizontal = sPx(12).dp)
                .fillMaxWidth()
                .clip(shape)
                .background(palette.surfaceElevated)
                .border(1.dp, palette.grayDivider, shape)
                .padding(sPx(16).dp),
        ) {
            FloraText(
                text = title,
                style = FloraTextStyles.title(),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(sPx(8).dp))
            FloraText(
                text = message,
                style = FloraTextStyles.secondary(),
            )
            Spacer(Modifier.height(sPx(16).dp))
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(sPx(44).dp),
                horizontalArrangement = Arrangement.spacedBy(sPx(8).dp),
            ) {
                FloraGhostButton(
                    text = cancelLabel,
                    onClick = { closeThen(onDismiss) },
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                )
                FloraPrimaryButton(
                    text = confirmLabel,
                    onClick = { closeThen(onConfirm) },
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxHeight(),
                    containerColor = if (destructive) palette.signalSolid else palette.accent,
                )
            }
        }
    }
}

/** One transient toast message. */
@Immutable
data class FloraToastMessage(
    val id: Long,
    val text: String,
    val isError: Boolean = false,
)

/** Host state for [FloraToastHost]; `show` replaces the current message. */
@Stable
class FloraToastHostState {
    var current: FloraToastMessage? by mutableStateOf(null)
        private set

    private var nextId: Long = 0L

    fun show(text: String, isError: Boolean = false) {
        nextId += 1L
        current = FloraToastMessage(id = nextId, text = text, isError = isError)
    }

    /** Dismisses the active message, or only [id] when provided. */
    fun dismiss(id: Long? = null) {
        val active = current ?: return
        if (id == null || active.id == id) {
            current = null
        }
    }
}

@Composable
fun rememberFloraToastHostState(): FloraToastHostState = remember { FloraToastHostState() }

/** Stateless toast pill; default styling uses the elevated surface or signal. */
@Composable
fun FloraToast(
    text: String,
    modifier: Modifier = Modifier,
    isError: Boolean = false,
    testTag: String = "flora_toast",
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(10).dp)
    Box(
        modifier = modifier
            .clip(shape)
            .background(if (isError) palette.signalSolid else palette.surfaceElevated)
            .border(1.dp, palette.grayDivider, shape)
            .padding(horizontal = sPx(16).dp, vertical = sPx(10).dp)
            .testTag(testTag),
        contentAlignment = Alignment.Center,
    ) {
        FloraText(
            text = text,
            style = FloraTextStyles.body(),
            color = if (isError) palette.bg else palette.textPrimary,
        )
    }
}

/** Overlay host: renders [FloraToastHostState.current] near the bottom and auto-dismisses it. */
@Composable
fun FloraToastHost(
    state: FloraToastHostState,
    modifier: Modifier = Modifier,
    durationMs: Long = FloraMotion.AUTH_TOAST_DURATION_MS.toLong(),
) {
    val message = state.current
    LaunchedEffect(message?.id) {
        if (message != null) {
            delay(durationMs)
            state.dismiss(message.id)
        }
    }
    if (message != null) {
        Box(
            modifier = modifier
                .fillMaxSize()
                .padding(sPx(12).dp),
            contentAlignment = Alignment.BottomCenter,
        ) {
            FloraToast(
                text = message.text,
                isError = message.isError,
            )
        }
    }
}

/**
 * Effective sheet progress while the sheet is dragged down by [dragOffsetPx]:
 * `progress - dragOffsetPx / windowHeightPx`, clamped to 0..1 so the sheet
 * stops at the fully hidden position.
 */
internal fun floraSheetDragProgress(
    progress: Float,
    dragOffsetPx: Float,
    windowHeightPx: Float,
): Float {
    if (windowHeightPx <= 0f) return progress.coerceIn(0f, 1f)
    return (progress - dragOffsetPx / windowHeightPx).coerceIn(0f, 1f)
}

/** Drag release decision: past the distance threshold or a fast downward fling. */
internal fun floraSheetDragDismiss(
    dragOffsetPx: Float,
    velocityPxPerSec: Float,
    dismissThresholdPx: Float,
    dismissVelocityPxPerSec: Float,
): Boolean = dragOffsetPx > dismissThresholdPx || velocityPxPerSec > dismissVelocityPxPerSec

/**
 * Drag settle duration port of RN `settleEnergetic(progress, target, 1,
 * windowHeight, velocity, OPEN_MS, Open)`: `null` means snap (remaining
 * distance below 0.5 px or invalid window height).
 */
internal fun floraSheetDragSettleMs(
    currentProgress: Float,
    targetProgress: Float,
    windowHeightPx: Float,
    velocityPxPerSec: Float,
): Int? = FloraSettle.durationMs(
    distance = abs(targetProgress - currentProgress),
    fullSpan = 1f,
    pxPerUnit = windowHeightPx,
    velocityPxPerSec = velocityPxPerSec,
    fullSpanMs = FloraMotion.OPEN_MS,
    minMs = FloraMotion.SETTLE_MIN_MS,
    maxMs = FloraMotion.SETTLE_MAX_MS,
    minVelocity = FloraMotion.SETTLE_MIN_VELOCITY_PX_PER_SEC,
)

private const val CONFIRM_SCRIM_ALPHA: Float = 0.55f
private const val DRAG_DISMISS_VELOCITY: Float = 800f
