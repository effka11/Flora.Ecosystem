package social.flora.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.exponentialDecay
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/**
 * RN `TabScreenHeader` replica: status inset + 15 dp, 45 dp chrome row with
 * the `menu-outline` button, 22/28 light title (tracking 0.88), trailing
 * actions, optional 5 dp gapped chip tabs and a 1 dp hairline bottom border.
 */
@Composable
fun RnTabScreenHeader(
    title: String,
    onMenu: (() -> Unit)?,
    modifier: Modifier = Modifier,
    trailing: @Composable RowScope.() -> Unit = {},
    tabs: (@Composable () -> Unit)? = null,
    showHairline: Boolean = true,
    bottomPadding: Dp = 0.dp,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val titleShiftPx = with(LocalDensity.current) { (-1).dp.toPx() }
    val iconShiftPx = with(LocalDensity.current) { (-1f / 3f).dp.toPx() }
    Column(modifier.fillMaxWidth().background(palette.bg)) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = statusTop + sPx(15).dp),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = sPx(45).dp)
                    .padding(horizontal = sPx(15).dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (onMenu != null) {
                    Box(
                        modifier = Modifier
                            .size(sPx(45).dp)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onMenu,
                            )
                            .semantics { contentDescription = strings.get("mobile.common.menu") },
                        contentAlignment = Alignment.Center,
                    ) {
                        Ionicon(
                            name = "menu-outline",
                            size = sPx(24).sp,
                            color = palette.gray,
                            modifier = Modifier.graphicsLayer {
                                translationX = iconShiftPx
                                translationY = iconShiftPx
                            },
                        )
                    }
                }
                Row(
                    modifier = Modifier
                        .padding(start = sPx(15).dp)
                        .weight(1f),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title,
                        modifier = Modifier.graphicsLayer { translationY = titleShiftPx },
                        style = rnTextStyle(
                            fontSize = 22,
                            weight = FontWeight.Light,
                            color = palette.whiteTemplate,
                            letterSpacing = 0.88,
                            lineHeight = 28,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Row(
                    modifier = Modifier.padding(start = sPx(5).dp),
                    verticalAlignment = Alignment.CenterVertically,
                    content = trailing,
                )
            }
            if (tabs != null) {
                Spacer(Modifier.height(sPx(5).dp))
                tabs()
            }
            if (bottomPadding > 0.dp) {
                Spacer(Modifier.height(bottomPadding))
            }
        }
        if (showHairline) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.hairline),
            )
        }
    }
}

/**
 * RN `FloraTabChipStrip` tabs: 35 dp pills (24 dp horizontal padding),
 * 15/15 light labels (tracking 0.45, no font padding) with gray/greenLight
 * cross state and a 2 dp active capsule at the bottom of the tab. The track
 * scrolls horizontally (15 dp side padding) and shows 15 dp edge fades while
 * content overflows, matching the RN chip strip.
 *
 * Without [pager] tap changes animate the fractional tab index with RN
 * `useTabPager` / `search_suggestion_tags` timing (`FloraSettle` clamped
 * 150..450 ms, `FloraEasing.Open`). With [pager] the progress comes from the
 * tab pager offset (labels/indicator follow the finger continuously), the
 * strip follows the pager through typical chip offsets and supports free
 * pan + decay (24 dp axis, 320 dp/s), mirroring `PagerChipStripFollow` and
 * `FloraTabChipStrip` in RN. RN chip strips do not gate these transitions on
 * `shouldSkipFloraMotion`; the system animator scale is still honoured by
 * Compose `tween`.
 */
@Composable
fun RnChipTabs(
    labels: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
    pager: FloraTabPagerState? = null,
) {
    val palette = LocalFloraPalette.current
    val scroll = rememberScrollState()
    val scope = rememberCoroutineScope()
    val targetIndex = selectedIndex.coerceIn(0, (labels.size - 1).coerceAtLeast(0))
    val progress = remember { Animatable(targetIndex.toFloat()) }
    LaunchedEffect(targetIndex, labels.size) {
        if (pager != null) return@LaunchedEffect
        val target = targetIndex.toFloat()
        if (progress.value == target) return@LaunchedEffect
        val duration = floraChipTabTransitionMs(distance = abs(target - progress.value))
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
    }
    val tabBounds = remember(labels.size) {
        mutableStateListOf<FloraChipTabBounds?>().apply {
            repeat(labels.size) { add(null) }
        }
    }
    val density = LocalDensity.current
    val densityScale = density.density
    val indicatorBaseWidthPx = with(density) { FLORA_CHIP_INDICATOR_BASE_W.dp.toPx() }
    val progressValue: () -> Float = if (pager != null) {
        { pager.progress }
    } else {
        { progress.value }
    }

    var viewportWidthPx by remember { mutableIntStateOf(0) }
    var contentWidthPx by remember { mutableIntStateOf(0) }
    var stripFree by remember(pager) { mutableStateOf(false) }
    var freeStripOffset by remember(pager) { mutableFloatStateOf(0f) }
    val decayJob = remember(pager) { arrayOfNulls<Job>(1) }
    val maxStripOffset = if (pager != null) {
        FloraTabPagerMotion.maxStripOffset(
            contentWidthPx = contentWidthPx.toFloat(),
            viewportWidthPx = viewportWidthPx.toFloat(),
        )
    } else {
        0f
    }
    val typicalOffsets: List<Float> = if (pager != null) {
        FloraTabPagerMotion.typicalStripOffsets(
            bounds = tabBounds.toList(),
            viewportWidth = viewportWidthPx.toFloat(),
            maxOffset = maxStripOffset,
            padX = 0f,
        ) ?: emptyList()
    } else {
        emptyList()
    }

    fun displayStripOffset(): Float {
        val activePager = pager ?: return 0f
        return if (stripFree) {
            freeStripOffset.coerceIn(0f, maxStripOffset)
        } else {
            FloraTabPagerMotion.followStripOffset(
                scrollXPx = activePager.offsetPx,
                pageWidthPx = activePager.pageWidthPx,
                typicalOffsets = typicalOffsets,
            ).coerceIn(0f, maxStripOffset)
        }
    }

    LaunchedEffect(pager) {
        val activePager = pager ?: return@LaunchedEffect
        snapshotFlow { activePager.offsetPx }.collect {
            if (stripFree) {
                decayJob[0]?.cancel()
                decayJob[0] = null
                stripFree = false
                activePager.reportStripMotion(false)
            }
        }
    }

    val stripPanModifier = if (pager != null) {
        Modifier.pointerInput(pager, densityScale, maxStripOffset, typicalOffsets) {
            val activePager = pager
            val axisPx = FloraTabPagerMotion.dpToPx(
                FloraTabPagerMotion.CHIP_PAN_AXIS_DP,
                densityScale,
            )
            awaitEachGesture {
                val down = awaitFirstDown(
                    requireUnconsumed = false,
                    pass = PointerEventPass.Initial,
                )
                activePager.touchBegin()
                val tracker = VelocityTracker()
                tracker.addPosition(down.uptimeMillis, down.position)
                var decision = FloraTabPagerMotion.PanDecision.PENDING
                var dragStart = 0f
                try {
                    while (true) {
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val change = event.changes.firstOrNull { it.id == down.id } ?: break
                        if (!change.pressed) break
                        tracker.addPosition(change.uptimeMillis, change.position)
                        val dx = change.position.x - down.position.x
                        val dy = change.position.y - down.position.y
                        if (decision == FloraTabPagerMotion.PanDecision.PENDING) {
                            when (
                                FloraTabPagerMotion.panDecision(
                                    translationX = dx,
                                    translationY = dy,
                                    activeOffsetPx = axisPx,
                                    failOffsetPx = axisPx,
                                )
                            ) {
                                FloraTabPagerMotion.PanDecision.ACTIVE -> {
                                    decision = FloraTabPagerMotion.PanDecision.ACTIVE
                                    decayJob[0]?.cancel()
                                    decayJob[0] = null
                                    dragStart = displayStripOffset()
                                    stripFree = true
                                    activePager.reportStripMotion(true)
                                }

                                FloraTabPagerMotion.PanDecision.FAILED -> break
                                FloraTabPagerMotion.PanDecision.PENDING -> Unit
                            }
                        }
                        if (decision == FloraTabPagerMotion.PanDecision.ACTIVE) {
                            freeStripOffset = FloraTabPagerMotion.dragOffset(
                                dragStartOffset = dragStart,
                                fingerTranslationX = dx,
                                maxOffset = maxStripOffset,
                            )
                            change.consume()
                        }
                    }
                    if (decision == FloraTabPagerMotion.PanDecision.ACTIVE) {
                        val velocityX = tracker.calculateVelocity().x
                        if (FloraTabPagerMotion.shouldDecayStrip(velocityX, densityScale)) {
                            val start = freeStripOffset
                            decayJob[0] = scope.launch {
                                val animatable = Animatable(start)
                                animatable.updateBounds(0f, maxOf(maxStripOffset, 0f))
                                animatable.animateDecay(
                                    initialVelocity = -velocityX,
                                    animationSpec = exponentialDecay<Float>(),
                                ) {
                                    freeStripOffset = value.coerceIn(0f, maxStripOffset)
                                }
                                decayJob[0] = null
                                activePager.reportStripMotion(false)
                            }
                        } else {
                            activePager.reportStripMotion(false)
                        }
                    }
                } finally {
                    activePager.touchFinalize()
                }
            }
        }
    } else {
        Modifier
    }

    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(35).dp)
            .clipToBounds()
            .onSizeChanged { viewportWidthPx = it.width }
            .then(stripPanModifier),
    ) {
        val chipItems: @Composable () -> Unit = {
            RnChipTabItems(
                labels = labels,
                selectedIndex = selectedIndex,
                onSelect = onSelect,
                tabBounds = tabBounds,
                progressValue = progressValue,
            )
        }
        if (pager == null) {
            Row(
                modifier = Modifier
                    .horizontalScroll(scroll)
                    .height(sPx(35).dp)
                    .selectableGroup(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Spacer(Modifier.width(sPx(15).dp))
                chipItems()
                Spacer(Modifier.width(sPx(15).dp))
            }
        } else {
            Layout(
                modifier = Modifier
                    .graphicsLayer { translationX = -displayStripOffset() }
                    .onSizeChanged { contentWidthPx = it.width },
                content = {
                    Row(
                        modifier = Modifier
                            .height(sPx(35).dp)
                            .selectableGroup(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Spacer(Modifier.width(sPx(15).dp))
                        chipItems()
                        Spacer(Modifier.width(sPx(15).dp))
                    }
                },
            ) { measurables, constraints ->
                val unbounded = Constraints(
                    minWidth = 0,
                    maxWidth = Constraints.Infinity,
                    minHeight = 0,
                    maxHeight = constraints.maxHeight,
                )
                val placeables = measurables.map { measurable ->
                    measurable.measure(unbounded)
                }
                val width = placeables.maxOfOrNull { placeable -> placeable.width } ?: 0
                val height = placeables.maxOfOrNull { placeable -> placeable.height } ?: 0
                layout(width, height) {
                    placeables.forEach { placeable -> placeable.placeRelative(0, 0) }
                }
            }
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomStart)
                .width(FLORA_CHIP_INDICATOR_BASE_W.dp)
                .height(sPx(2).dp)
                .graphicsLayer {
                    val rect = floraChipIndicatorRect(progressValue(), tabBounds)
                    if (rect == null) {
                        alpha = 0f
                        scaleX = 0f
                    } else {
                        alpha = 1f
                        val transform = floraChipIndicatorTransform(
                            left = rect.left,
                            width = rect.width,
                            baseWidth = indicatorBaseWidthPx,
                        )
                        translationX = transform.translationX -
                            (if (pager != null) displayStripOffset() else scroll.value.toFloat())
                        scaleX = transform.scaleX
                    }
                }
                .clip(RoundedCornerShape(999.dp))
                .background(palette.greenLight),
        )
        if (pager == null) {
            val contentOverflow = scroll.maxValue > 1
            if (contentOverflow && scroll.value > 1) {
                Box(
                    modifier = Modifier
                        .align(Alignment.CenterStart)
                        .width(sPx(15).dp)
                        .fillMaxHeight()
                        .background(
                            Brush.horizontalGradient(
                                colors = listOf(palette.bg, palette.bg.copy(alpha = 0f)),
                            ),
                        ),
                )
            }
            if (contentOverflow && scroll.value < scroll.maxValue - 1) {
                Box(
                    modifier = Modifier
                        .align(Alignment.CenterEnd)
                        .width(sPx(15).dp)
                        .fillMaxHeight()
                        .background(
                            Brush.horizontalGradient(
                                colors = listOf(palette.bg.copy(alpha = 0f), palette.bg),
                            ),
                        ),
                )
            }
        } else {
            Box(
                modifier = Modifier
                    .align(Alignment.CenterStart)
                    .width(sPx(15).dp)
                    .fillMaxHeight()
                    .graphicsLayer {
                        alpha = if (displayStripOffset() > 1f) 1f else 0f
                    }
                    .background(
                        Brush.horizontalGradient(
                            colors = listOf(palette.bg, palette.bg.copy(alpha = 0f)),
                        ),
                    ),
            )
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .width(sPx(15).dp)
                    .fillMaxHeight()
                    .graphicsLayer {
                        val offset = displayStripOffset()
                        alpha = if (maxStripOffset > 1f && offset < maxStripOffset - 1f) {
                            1f
                        } else {
                            0f
                        }
                    }
                    .background(
                        Brush.horizontalGradient(
                            colors = listOf(palette.bg.copy(alpha = 0f), palette.bg),
                        ),
                    ),
            )
        }
    }
}

@Composable
private fun RnChipTabItems(
    labels: List<String>,
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    tabBounds: MutableList<FloraChipTabBounds?>,
    progressValue: () -> Float,
) {
    val palette = LocalFloraPalette.current
    labels.forEachIndexed { index, label ->
        val selected = index == selectedIndex
        Box(
            modifier = Modifier
                .height(sPx(35).dp)
                .onGloballyPositioned { coordinates ->
                    if (index < tabBounds.size) {
                        val next = FloraChipTabBounds(
                            left = coordinates.positionInParent().x,
                            width = coordinates.size.width.toFloat(),
                        )
                        if (tabBounds[index] != next) {
                            tabBounds[index] = next
                        }
                    }
                }
                .selectable(
                    selected = selected,
                    onClick = { onSelect(index) },
                    role = Role.Tab,
                )
                .semantics { contentDescription = label },
        ) {
            Box(
                modifier = Modifier
                    .align(Alignment.Center)
                    .padding(horizontal = sPx(24).dp),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .height(sPx(15).dp)
                        .clipToBounds(),
                    contentAlignment = Alignment.Center,
                ) {
                    val labelModifier = Modifier
                        .wrapContentHeight(
                            unbounded = true,
                            align = Alignment.CenterVertically,
                        )
                        .rnTrimTrailingTrackingPx()
                    Text(
                        text = label,
                        modifier = labelModifier,
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.45,
                            lineHeight = 15,
                            includeFontPadding = false,
                        ),
                        maxLines = 1,
                    )
                    Text(
                        text = label,
                        modifier = labelModifier.graphicsLayer {
                            alpha = floraChipLabelActiveAlpha(progressValue(), index)
                        },
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.greenLight,
                            letterSpacing = 0.45,
                            lineHeight = 15,
                            includeFontPadding = false,
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
