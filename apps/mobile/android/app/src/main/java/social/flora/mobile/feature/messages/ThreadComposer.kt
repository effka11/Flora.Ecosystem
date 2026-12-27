package social.flora.mobile.feature.messages

import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.i18n.LocalFloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN cursor color of Android EditText in the light-teal palette (`#80cbc4`). */
private val ThreadCursorColor = Color(0xFF80CBC4)

/** RN `onMirrorTextLayout`: laid-out rows clamped to the composer line cap (min one). */
internal fun threadComposerRows(lineCount: Int): Int =
    lineCount.coerceIn(1, THREAD_COMPOSE_MAX_LINES)

/** RN `composeInputHeight(rows)` target of the animated input zone. */
internal fun threadComposerTargetHeightDp(lineCount: Int): Float =
    threadComposerInputHeightDp(threadComposerRows(lineCount))

/**
 * RN `ChatComposeField`: divider, bordered 45 dp pill with emoji, multiline
 * input, attach and mic/send chrome. `requestFocusOnStart` reproduces the
 * keyboard fixture state without summoning the system IME (`suppressIme`).
 */
@Composable
internal fun ThreadComposer(
    draft: String,
    onDraftChange: (String) -> Unit,
    onSend: () -> Unit,
    copy: ThreadCopy,
    suppressIme: Boolean,
    requestFocusOnStart: Boolean,
    modifier: Modifier = Modifier,
    disabled: Boolean = false,
    sending: Boolean = false,
    hasPendingImages: Boolean = false,
    imagesCount: Int = 0,
    voiceAvailable: Boolean = true,
    onEmojiClick: (() -> Unit)? = null,
    onAttachClick: (() -> Unit)? = null,
    onVoiceClick: (() -> Unit)? = null,
    images: List<ThreadDraftImage> = emptyList(),
    onRemoveImage: (Int) -> Unit = {},
    emojiActive: Boolean = false,
    voiceState: ThreadVoiceState = ThreadVoiceState(),
    onVoiceDiscard: () -> Unit = {},
    onVoiceStop: () -> Unit = {},
    onVoiceSend: () -> Unit = {},
    voiceSending: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val density = LocalDensity.current
    val voiceMode = voiceState.active
    val focusRequester = remember { FocusRequester() }
    val keyboardController = LocalSoftwareKeyboardController.current
    var focused by remember { mutableStateOf(false) }
    var inputRows by remember { mutableIntStateOf(1) }
    var inputContentHeightPx by remember { mutableIntStateOf(0) }
    val inputVerticalPaddingPx = with(density) {
        (THREAD_COMPOSE_INPUT_PADDING_V_DP * 2f).dp.roundToPx()
    }
    val targetInputHeightPx = maxOf(
        with(density) { threadComposerTargetHeightDp(inputRows).dp.roundToPx() },
        inputContentHeightPx,
    )
    val inputZoneHeight by animateDpAsState(
        targetValue = with(density) { targetInputHeightPx.toDp() },
        animationSpec = tween(
            durationMillis = FloraMotion.COMPOSE_GROW_MS,
            easing = FloraEasing.Open,
        ),
        label = "threadComposerInputZoneHeight",
    )
    val state = resolveThreadComposer(
        draft = draft,
        sending = sending,
        disabled = disabled,
        hasPendingImages = hasPendingImages,
        imagesCount = imagesCount,
        voiceMode = voiceMode,
        canStartVoiceAvailable = voiceAvailable,
    )
    LaunchedEffect(requestFocusOnStart, suppressIme) {
        if (requestFocusOnStart) {
            runCatching { focusRequester.requestFocus() }
            if (suppressIme) keyboardController?.hide()
        }
    }
    val placeholder = if (disabled) copy.sendUnavailable else copy.placeholder
    val inputStyle = rnTextStyle(
        fontSize = THREAD_BUBBLE_FONT_SIZE,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = THREAD_COMPOSE_INPUT_LINE_HEIGHT_DP.toInt(),
        includeFontPadding = false,
    )
    val placeholderStyle = rnTextStyle(
        fontSize = THREAD_BUBBLE_FONT_SIZE,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = THREAD_COMPOSE_INPUT_LINE_HEIGHT_DP.toInt(),
        includeFontPadding = false,
    )
    val placeholderShiftPx = with(density) { THREAD_PLACEHOLDER_SHIFT_DP.dp.toPx() }
    val shiftX = with(density) { THREAD_COMPOSER_ICON_SHIFT_X_DP.dp.toPx() }
    val emojiShiftPx = with(density) { THREAD_COMPOSER_EMOJI_SHIFT_Y_DP.dp.toPx() }
    val attachShiftPx = with(density) { THREAD_COMPOSER_ATTACH_SHIFT_Y_DP.dp.toPx() }
    val sendShiftPx = with(density) { THREAD_COMPOSER_SEND_SHIFT_Y_DP.dp.toPx() }
    val micShiftPx = with(density) { THREAD_COMPOSER_MIC_SHIFT_Y_DP.dp.toPx() }

    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.bg)
            .drawBehind {
                // RN 1 dp separator sits half a pixel above the shell edge on
                // this density: rows carry 0.5 / 1 / 1 / 0.5 coverage.
                drawRect(
                    color = palette.reservePopoverDivider,
                    topLeft = Offset(0f, -0.5f),
                    size = Size(size.width, 3f),
                )
            }
            .padding(horizontal = THREAD_COMPOSE_SHELL_PADDING_DP.dp)
            .padding(
                top = THREAD_COMPOSE_SHELL_PADDING_DP.dp + THREAD_COMPOSE_FIELD_BORDER_DP.dp,
                bottom = THREAD_COMPOSE_SHELL_PADDING_DP.dp,
            ),
    ) {
        if (images.isNotEmpty()) {
            ThreadComposeImageStrip(
                images = images,
                strings = strings,
                onRemove = onRemoveImage,
            )
        }
        Box(modifier = Modifier.fillMaxWidth()) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = THREAD_COMPOSE_FIELD_MIN_HEIGHT_DP.dp)
                    .then(
                        if (voiceMode) {
                            Modifier.graphicsLayer { alpha = 0f }
                        } else {
                            Modifier
                        },
                    )
                    .border(
                        width = THREAD_COMPOSE_FIELD_BORDER_DP.dp,
                        color = palette.greenDark,
                        shape = RoundedCornerShape(THREAD_COMPOSE_RADIUS_DP.dp),
                    ),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(
                            horizontal = THREAD_COMPOSE_FIELD_PADDING_H_DP.dp + THREAD_COMPOSE_FIELD_BORDER_DP.dp,
                            vertical = THREAD_COMPOSE_FIELD_BORDER_DP.dp,
                        ),
                    verticalAlignment = Alignment.Bottom,
                    horizontalArrangement = Arrangement.spacedBy(THREAD_COMPOSE_FIELD_GAP_DP.dp),
                ) {
                    ThreadComposerIconButton(
                        label = if (emojiActive) copy.keyboard else copy.stickers,
                        onClick = onEmojiClick,
                        enabled = !disabled,
                    ) {
                        Ionicon(
                            name = if (emojiActive) "keypad-outline" else "happy-outline",
                            size = THREAD_COMPOSE_ICON_EMOJI_SP.sp,
                            color = if (disabled) palette.gray else palette.greenLight,
                            modifier = Modifier.threadComposerIconShift(shiftX, emojiShiftPx),
                        )
                    }
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .height(inputZoneHeight)
                        .clipToBounds(),
                ) {
                    BasicTextField(
                        value = draft,
                        onValueChange = { onDraftChange(clampThreadDraft(it)) },
                        modifier = Modifier
                            .fillMaxWidth()
                            .wrapContentHeight(align = Alignment.Top, unbounded = true)
                            .padding(vertical = THREAD_COMPOSE_INPUT_PADDING_V_DP.dp)
                            .focusRequester(focusRequester)
                            .onFocusChanged { focused = it.isFocused },
                        enabled = !disabled,
                        readOnly = disabled,
                        textStyle = inputStyle,
                        singleLine = false,
                        maxLines = THREAD_COMPOSE_MAX_LINES,
                        cursorBrush = if (suppressIme) {
                            SolidColor(Color.Transparent)
                        } else {
                            SolidColor(palette.greenLight)
                        },
                        keyboardOptions = KeyboardOptions(showKeyboardOnFocus = !suppressIme),
                        onTextLayout = { result ->
                            val rows = threadComposerRows(result.lineCount)
                            if (rows != inputRows) inputRows = rows
                            val contentHeight = result.size.height + inputVerticalPaddingPx
                            if (contentHeight != inputContentHeightPx) {
                                inputContentHeightPx = contentHeight
                            }
                        },
                    )
                    if (draft.isEmpty()) {
                        Text(
                            text = placeholder,
                            modifier = Modifier
                                .padding(top = THREAD_COMPOSE_INPUT_PADDING_V_DP.dp)
                                .graphicsLayer { translationY = placeholderShiftPx },
                            style = placeholderStyle,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                    if (suppressIme && focused && draft.isEmpty()) {
                        Box(
                            modifier = Modifier
                                .offset(
                                    x = 0.dp,
                                    y = THREAD_CURSOR_OFFSET_Y_DP.dp,
                                )
                                .width(THREAD_CURSOR_WIDTH_DP.dp)
                                .height(THREAD_CURSOR_HEIGHT_DP.dp)
                                .background(ThreadCursorColor),
                        )
                    }
                }
                    ThreadComposerIconButton(
                        label = copy.attachPhoto,
                        onClick = onAttachClick,
                        enabled = !disabled,
                    ) {
                        Ionicon(
                            name = "add",
                            size = THREAD_COMPOSE_ICON_ATTACH_SP.sp,
                            color = palette.gray,
                            modifier = Modifier.threadComposerIconShift(shiftX, attachShiftPx),
                        )
                    }
                    if (state.showSendChrome) {
                        ThreadComposerIconButton(
                            label = copy.send,
                            onClick = onSend,
                            enabled = state.canSendText,
                        ) {
                            Ionicon(
                                name = "send",
                                size = THREAD_COMPOSE_ICON_SEND_SP.sp,
                                color = if (state.canSendText) palette.greenLight else palette.gray,
                                modifier = Modifier.threadComposerIconShift(shiftX, sendShiftPx),
                            )
                        }
                    } else {
                        ThreadComposerIconButton(
                            label = copy.voice,
                            onClick = onVoiceClick,
                            enabled = state.canStartVoice && onVoiceClick != null,
                        ) {
                            Ionicon(
                                name = "mic-outline",
                                size = THREAD_COMPOSE_ICON_MIC_SP.sp,
                                color = if (state.canStartVoice) palette.greenLight else palette.gray,
                                modifier = Modifier.threadComposerIconShift(shiftX, micShiftPx),
                            )
                        }
                    }
                }
            }
            if (voiceMode) {
                ThreadVoiceComposeBar(
                    state = voiceState,
                    strings = strings,
                    onDiscard = onVoiceDiscard,
                    onStop = onVoiceStop,
                    onSend = onVoiceSend,
                    sending = voiceSending,
                    modifier = Modifier.matchParentSize(),
                )
            }
        }
    }
}

private fun Modifier.threadComposerIconShift(shiftXPx: Float, shiftYPx: Float): Modifier = graphicsLayer {
    translationX = shiftXPx
    translationY = shiftYPx
}

@Composable
private fun ThreadComposerIconButton(
    label: String,
    onClick: (() -> Unit)?,
    enabled: Boolean,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val clickableModifier = if (onClick != null) {
        Modifier.clickable(
            enabled = enabled,
            interactionSource = interaction,
            indication = null,
            role = Role.Button,
            onClick = onClick,
        )
    } else {
        Modifier
    }
    Box(
        modifier = modifier
            .offset(y = (-threadComposerChromeInsetDp()).dp)
            .size(THREAD_COMPOSE_BTN_DP.dp)
            .then(clickableModifier)
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        content()
    }
}
