package social.flora.mobile.feature.auth

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.Easing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars

import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextMotion
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import social.flora.design.FloraEasing
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.design.sPx
import social.flora.design.tracking
import social.flora.i18n.LocalFloraStrings
import social.flora.ui.Ionicon

/** Ionicons used by the RN auth fields. */
internal enum class AuthIcon(val ionName: String) {
    MAIL("mail-outline"),
    LOCK("lock-closed-outline"),
    USER("person-outline"),
    AT("at"),
}

internal const val AUTH_LOGO_TEXT: String = "FLORA ID"

/**
 * RN `ReactTextView` enables `Paint.SUBPIXEL_TEXT_FLAG` with font-hinted
 * metrics for any explicit fontWeight; Compose's `TextMotion.Static` has no
 * subpixel positioning and `TextMotion.Animated` switches to linear metrics.
 * Build the hinted+subpixel motion once (Linearity.FontHinting = 2).
 */
internal val RnSubpixelHintedMotion: TextMotion = runCatching {
    val ctor = TextMotion::class.java.getDeclaredConstructor(
        Int::class.javaPrimitiveType,
        Boolean::class.javaPrimitiveType,
    )
    ctor.isAccessible = true
    ctor.newInstance(2, true)
}.getOrDefault(TextMotion.Static)

/** RN text metrics used by auth screens: Roboto with font padding as on Android. */
@Composable
internal fun authTextStyle(
    fontSize: Int,
    weight: FontWeight,
    color: Color,
    letterSpacing: Double = 0.0,
    lineHeight: Int? = null,
    includeFontPadding: Boolean = true,
    textAlign: TextAlign = TextAlign.Start,
    fontFamily: FontFamily = FontFamily.SansSerif,
): TextStyle = TextStyle(
    color = color,
    fontSize = kegl(fontSize).sp,
    fontWeight = weight,
    fontFamily = fontFamily,
    letterSpacing = tracking(letterSpacing).sp,
    lineHeight = if (lineHeight != null) sPx(lineHeight).sp else TextUnit.Unspecified,
    textAlign = textAlign,
    platformStyle = PlatformTextStyle(includeFontPadding = includeFontPadding),
    textMotion = if (weight == FontWeight.Normal) TextMotion.Static else RnSubpixelHintedMotion,
)

/** RN auth panel: wordmark followed by the form stack and footer with no extra gap. */
@Composable
internal fun AuthFlowPanel(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(modifier = modifier.fillMaxWidth()) {
        AuthLogo()
        content()
    }
}

/** `FLORA ID` wordmark: one letter per Text, RN baseline geometry. */
@Composable
internal fun AuthLogo(modifier: Modifier = Modifier) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val scale = density.fontScale
    val liftPx = with(density) { (sPx(8) + 1f / 3f).dp.toPx() }
    val nudgeLeftPx = with(density) { (1f / 3f).dp.toPx() }
    val letterStyle = TextStyle(
        color = palette.greenLight,
        fontSize = sPx(40).sp,
        fontWeight = FontWeight.Light,
        lineHeight = sPx(30).sp,
        letterSpacing = tracking(3).sp,
        fontFamily = FontFamily.SansSerif,
        platformStyle = PlatformTextStyle(includeFontPadding = false),
        lineHeightStyle = LineHeightStyle(
            alignment = LineHeightStyle.Alignment.Center,
            trim = LineHeightStyle.Trim.Both,
        ),
        textMotion = RnSubpixelHintedMotion,
    )
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = sPx(24).dp, bottom = sPx(32).dp)
            .heightIn(min = sPx(66).dp)
            .graphicsLayer { translationX = -nudgeLeftPx }
            .semantics { heading() },
        horizontalArrangement = Arrangement.spacedBy(
            sPx(12).dp,
            Alignment.CenterHorizontally,
        ),
        verticalAlignment = Alignment.Top,
    ) {
        LOGO_LETTERS.forEach { letter ->
            val gapModifier = if (letter.idGap) {
                Modifier.padding(start = sPx(27).dp)
            } else {
                Modifier
            }
            Text(
                text = letter.ch,
                style = letterStyle,
                maxLines = 1,
                modifier = gapModifier
                    .width((letter.widthDp * scale).dp)
                    .height(sPx(30).dp)
                    .wrapContentHeight(Alignment.Top, unbounded = true)
                    .graphicsLayer { translationY = -liftPx },
            )
        }
    }
}

private data class LogoLetter(
    val ch: String,
    val widthDp: Float,
    val idGap: Boolean = false,
)

// RN letter Text slot widths at font scale 1.0 (SM-S931B 360 dp).
private val LOGO_LETTERS = listOf(
    LogoLetter("F", 22.6667f),
    LogoLetter("L", 21f),
    LogoLetter("O", 27f),
    LogoLetter("R", 25.3333f),
    LogoLetter("A", 25f),
    LogoLetter("I", 10.6667f, idGap = true),
    LogoLetter("D", 26.3333f),
)

/** RN AuthField: icon cell, underline input, optional eye toggle. */
@Composable
internal fun AuthField(
    icon: AuthIcon,
    placeholder: String,
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
    whiteTheme: Boolean = false,
    editable: Boolean = true,
    isPassword: Boolean = false,
    showPasswordToggle: Boolean = false,
    secureVisible: Boolean = false,
    onToggleSecure: (() -> Unit)? = null,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    imeAction: ImeAction? = null,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val focusAnim = remember { Animatable(0f) }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(focused) {
        focusAnim.animateTo(
            targetValue = if (focused) 1f else 0f,
            animationSpec = tween(
                durationMillis = FloraMotion.AUTH_FIELD_FOCUS_MS,
                easing = FloraEasing.AnimatedDefault,
            ),
        )
    }

    val iconColor = if (whiteTheme) palette.whiteTemplate else palette.gray
    val inputStyle = authTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 1.8,
    )
    val effectiveKeyboardOptions = if (imeAction != null) {
        keyboardOptions.copy(imeAction = imeAction)
    } else {
        keyboardOptions
    }
    val transformation: VisualTransformation =
        if (isPassword && !secureVisible) PasswordVisualTransformation() else VisualTransformation.None
    val shape = RoundedCornerShape(sPx(6).dp)

    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(sPx(4).dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = sPx(42).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(11).dp),
        ) {
            Box(
                modifier = Modifier.width(sPx(24).dp),
                contentAlignment = Alignment.Center,
            ) {
                Ionicon(
                    name = icon.ionName,
                    size = (if (icon == AuthIcon.LOCK) sPx(20) else sPx(18)).sp,
                    color = iconColor,
                )
            }
            Box(
                modifier = Modifier
                    .weight(1f)
                    .heightIn(min = sPx(19).dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                BasicTextField(
                    value = value,
                    onValueChange = onValueChange,
                    modifier = Modifier
                        .fillMaxWidth()
                        .onFocusChanged { state ->
                            focused = state.isFocused
                        }
                        .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
                    enabled = editable,
                    textStyle = inputStyle,
                    singleLine = true,
                    visualTransformation = transformation,
                    keyboardOptions = effectiveKeyboardOptions,
                    keyboardActions = keyboardActions,
                    cursorBrush = SolidColor(palette.greenLight),
                    decorationBox = { innerTextField ->
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(
                                    start = sPx(4).dp,
                                    end = sPx(34).dp,
                                    bottom = sPx(2).dp,
                                ),
                            contentAlignment = Alignment.TopStart,
                        ) {
                            if (value.isEmpty()) {
                                Text(
                                    text = placeholder,
                                    style = inputStyle.copy(color = palette.gray),
                                    maxLines = 1,
                                )
                            }
                            innerTextField()
                        }
                    },
                )
                if (showPasswordToggle && value.isNotEmpty()) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .offset(y = (-sPx(2)).dp)
                            .size(sPx(34).dp)
                            .clip(shape)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                enabled = editable,
                                onClick = { onToggleSecure?.invoke() },
                            )
                            .semantics {
                                contentDescription = strings.get(
                                    if (secureVisible) {
                                        "mobile.auth.action.hide_password"
                                    } else {
                                        "mobile.auth.action.show_password"
                                    },
                                )
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        Ionicon(
                            name = if (secureVisible) "eye-outline" else "eye-off-outline",
                            size = sPx(18).sp,
                            color = palette.gray,
                        )
                    }
                }
            }
        }
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(1.dp)
                .background(palette.gray),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .graphicsLayer {
                        alpha = focusAnim.value
                        scaleX = 0.35f + 0.65f * focusAnim.value
                        transformOrigin = TransformOrigin.Center
                    }
                    .background(palette.greenLight),
            )
        }
    }
}

/** RN AuthSubmitButton: outlined 52 dp pill with 20 dp radius. */
@Composable
internal fun AuthSubmitButton(
    label: String,
    loading: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    disabled: Boolean = false,
    whiteTheme: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val isDisabled = disabled || loading
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val shape = RoundedCornerShape(sPx(20).dp)
    val labelColor = if (whiteTheme) palette.whiteTemplate else palette.grayLight
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(sPx(52).dp)
            .graphicsLayer {
                alpha = when {
                    isDisabled -> 0.45f
                    pressed -> 0.94f
                    else -> 1f
                }
                val scale = if (pressed && !isDisabled) 0.988f else 1f
                scaleX = scale
                scaleY = scale
            }
            .clip(shape)
            .border(1.dp, palette.gray, shape)
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                enabled = !isDisabled,
                onClick = onClick,
            )
            .testTag("submit_button_button"),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(bottom = sPx(3).dp),
            contentAlignment = Alignment.Center,
        ) {
            if (loading) {
                CircularProgressIndicator(
                    modifier = Modifier
                        .size(sPx(20).dp)
                        .semantics {
                            contentDescription = strings.get("mobile.common.loading")
                        },
                    color = labelColor,
                    strokeWidth = sPx(2).dp,
                )
            } else {
                Text(
                    text = label,
                    style = authTextStyle(
                        fontSize = 15,
                        weight = FontWeight.Light,
                        color = labelColor,
                        letterSpacing = 1.6,
                        textAlign = TextAlign.Center,
                    ),
                    maxLines = 1,
                    modifier = Modifier.offset(x = (-1f / 3f).dp),
                )
            }
        }
    }
}

/** RN auth footer link variants. */
internal enum class AuthFooterVariant {
    LOGIN,
    REGISTER,
    VERIFY,
    PROFILE,
    RESET_EMAIL,
    RESET_CODE,
    RESET_PASSWORD,
    RESET_SUCCESS,
}

/** RN AuthFooterLinks: centered wrapped row with 15 dp gaps. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AuthFooterLinks(
    variant: AuthFooterVariant,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onCreate: () -> Unit = {},
    onLogin: () -> Unit = {},
    onWrongEmail: () -> Unit = {},
    onBack: () -> Unit = {},
    onResend: () -> Unit = {},
    onChangeEmail: () -> Unit = {},
    onRestart: () -> Unit = {},
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val mutedColor = palette.gray
    val accentColor = palette.greenLight
    val linkStyle = authTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = mutedColor,
        letterSpacing = 1.8,
    )
    val accentStyle = linkStyle.copy(color = accentColor)
    val backStyle = authTextStyle(
        fontSize = 14,
        weight = FontWeight.Light,
        color = mutedColor,
        letterSpacing = 1.55,
        textAlign = TextAlign.Center,
    )

    if (variant == AuthFooterVariant.PROFILE) {
        Row(
            modifier = modifier
                .fillMaxWidth()
                .padding(top = sPx(15).dp),
            horizontalArrangement = Arrangement.Center,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            AuthFooterText(
                text = strings.get("mobile.auth.footer.back_to_auth"),
                style = backStyle,
                modifier = Modifier.clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    enabled = enabled,
                    onClick = onBack,
                ),
            )
        }
        return
    }

    FlowRow(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = sPx(15).dp),
        horizontalArrangement = Arrangement.spacedBy(
            sPx(15).dp,
            Alignment.CenterHorizontally,
        ),
        verticalArrangement = Arrangement.Center,
    ) {
        when (variant) {
            AuthFooterVariant.LOGIN -> {
                FooterPressable(
                    text = strings.get("mobile.auth.footer.no_account"),
                    style = linkStyle,
                    enabled = enabled,
                    onClick = onCreate,
                    textOffsetX = (2f / 3f).dp,
                )
                FooterArrow("→", linkStyle)
                FooterPressable(
                    text = strings.get("mobile.auth.footer.create"),
                    style = accentStyle,
                    enabled = enabled,
                    onClick = onCreate,
                )
            }

            AuthFooterVariant.REGISTER -> {
                FooterPressable(
                    text = strings.get("mobile.auth.footer.have_account"),
                    style = linkStyle,
                    enabled = enabled,
                    onClick = onLogin,
                    textOffsetX = (1f / 3f).dp,
                )
                FooterArrow("→", linkStyle)
                FooterPressable(
                    text = strings.get("mobile.auth.login.submit"),
                    style = accentStyle,
                    enabled = enabled,
                    onClick = onLogin,
                    textOffsetX = (-1f / 3f).dp,
                )
            }

            AuthFooterVariant.VERIFY -> {
                FooterPressable(
                    text = strings.get("mobile.auth.footer.wrong_email"),
                    style = linkStyle,
                    enabled = enabled,
                    onClick = onWrongEmail,
                    textOffsetX = (2f / 3f).dp,
                )
                FooterArrow("→", linkStyle)
                FooterPressable(
                    text = strings.get("mobile.auth.footer.to_login"),
                    style = accentStyle,
                    enabled = enabled,
                    onClick = onLogin,
                )
            }

            AuthFooterVariant.RESET_EMAIL -> {
                FooterPressable(
                    text = strings.get("mobile.auth.footer.back_to_login"),
                    style = linkStyle,
                    enabled = enabled,
                    onClick = onLogin,
                )
            }

            AuthFooterVariant.RESET_CODE -> {
                FooterPressable(
                    text = strings.get("mobile.auth.action.resend_code"),
                    style = linkStyle,
                    enabled = enabled,
                    onClick = onResend,
                    textOffsetX = (2f / 3f).dp,
                )
                FooterArrow("·", linkStyle)
                FooterPressable(
                    text = strings.get("mobile.auth.footer.change_email"),
                    style = accentStyle,
                    enabled = enabled,
                    onClick = onChangeEmail,
                )
            }

            AuthFooterVariant.RESET_PASSWORD -> {
                FooterPressable(
                    text = strings.get("mobile.auth.action.restart"),
                    style = linkStyle,
                    enabled = enabled,
                    onClick = onRestart,
                )
            }

            AuthFooterVariant.RESET_SUCCESS -> {
                FooterPressable(
                    text = strings.get("mobile.auth.footer.to_login"),
                    style = accentStyle,
                    enabled = enabled,
                    onClick = onLogin,
                )
            }

            AuthFooterVariant.PROFILE -> Unit
        }
    }
}

@Composable
private fun FooterPressable(
    text: String,
    style: TextStyle,
    enabled: Boolean,
    onClick: () -> Unit,
    textOffsetX: Dp = 0.dp,
) {
    AuthFooterText(
        text = text,
        style = style,
        modifier = Modifier
            .offset(x = textOffsetX)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                role = Role.Button,
                enabled = enabled,
                onClick = onClick,
            ),
    )
}

@Composable
private fun AuthFooterText(
    text: String,
    style: TextStyle,
    modifier: Modifier = Modifier,
) {
    Text(
        text = text,
        style = style,
        maxLines = 1,
        modifier = modifier,
    )
}

@Composable
private fun FooterArrow(symbol: String, style: TextStyle) {
    Text(
        text = symbol,
        style = style,
        maxLines = 1,
        modifier = Modifier.clearAndSetSemantics {},
    )
}

/** RN AuthPanelTransition wrapper: token exit/enter motion, 26/22 dp slide. */
internal enum class AuthPanelAnim { NONE, EXIT_LEFT, ENTER_LEFT, EXIT_RIGHT, ENTER_RIGHT }

private suspend fun animatePanel(
    translateX: Animatable<Float, AnimationVector1D>,
    opacity: Animatable<Float, AnimationVector1D>,
    targetX: Float,
    targetOpacity: Float,
    durationMs: Int,
    easing: Easing,
) {
    coroutineScope {
        launch {
            translateX.animateTo(
                targetValue = targetX,
                animationSpec = tween(durationMillis = durationMs, easing = easing),
            )
        }
        launch {
            opacity.animateTo(
                targetValue = targetOpacity,
                animationSpec = tween(durationMillis = durationMs, easing = easing),
            )
        }
    }
}

@Composable
internal fun AuthPanelTransition(
    anim: AuthPanelAnim,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    val translateX = remember { Animatable(0f) }
    val opacity = remember { Animatable(1f) }
    val slideOut = sPx(26).toFloat()
    val slideIn = sPx(22).toFloat()
    val density = LocalDensity.current
    LaunchedEffect(anim) {
        when (anim) {
            AuthPanelAnim.NONE -> Unit
            AuthPanelAnim.EXIT_LEFT -> {
                translateX.snapTo(0f)
                opacity.snapTo(1f)
                animatePanel(
                    translateX = translateX,
                    opacity = opacity,
                    targetX = -slideOut,
                    targetOpacity = 0f,
                    durationMs = FloraMotion.AUTH_EXIT_MS,
                    easing = FloraEasing.AuthExit,
                )
            }

            AuthPanelAnim.EXIT_RIGHT -> {
                translateX.snapTo(0f)
                opacity.snapTo(1f)
                animatePanel(
                    translateX = translateX,
                    opacity = opacity,
                    targetX = slideOut,
                    targetOpacity = 0f,
                    durationMs = FloraMotion.AUTH_EXIT_MS,
                    easing = FloraEasing.AuthExit,
                )
            }

            AuthPanelAnim.ENTER_LEFT -> {
                translateX.snapTo(slideIn)
                opacity.snapTo(0f)
                animatePanel(
                    translateX = translateX,
                    opacity = opacity,
                    targetX = 0f,
                    targetOpacity = 1f,
                    durationMs = FloraMotion.AUTH_ENTER_MS,
                    easing = FloraEasing.AuthEnter,
                )
            }

            AuthPanelAnim.ENTER_RIGHT -> {
                translateX.snapTo(-slideIn)
                opacity.snapTo(0f)
                animatePanel(
                    translateX = translateX,
                    opacity = opacity,
                    targetX = 0f,
                    targetOpacity = 1f,
                    durationMs = FloraMotion.AUTH_ENTER_MS,
                    easing = FloraEasing.AuthEnter,
                )
            }
        }
    }
    Box(
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer {
                translationX = with(density) { translateX.value.dp.toPx() }
                alpha = opacity.value
            },
    ) {
        content()
    }
}

/** RN AuthScreenLayout: centered max-380 stack, toast, busy overlay. */
@Composable
internal fun AuthScreenLayout(
    loading: Boolean,
    error: String?,
    onErrorDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    val palette = LocalFloraPalette.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    BoxWithConstraints(
        modifier = modifier
            .fillMaxSize()
            .background(palette.bg),
    ) {
        val viewportHeight = maxHeight
        val padTop = maxOf(statusTop, sPx(16).dp)
        val padBottom = maxOf(navBottom, sPx(28).dp)
        Box(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(rememberScrollState()),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = viewportHeight)
                    .padding(
                        start = sPx(20).dp,
                        end = sPx(20).dp,
                        top = padTop,
                        bottom = padBottom,
                    ),
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    modifier = Modifier
                        .widthIn(max = sPx(380).dp)
                        .fillMaxWidth(),
                    contentAlignment = Alignment.TopCenter,
                ) {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(14).dp),
                        content = content,
                    )
                }
            }
        }
        if (loading) {
            AuthBusyOverlay()
        }
        AuthErrorToast(
            message = error,
            onDismiss = onErrorDismiss,
        )
    }
}

/** RN busy scrim: rgba(12,12,12,0.35) with a 32 dp rotating border. */
@Composable
internal fun AuthBusyOverlay() {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val strokePx = with(density) { sPx(2).dp.toPx() }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(Color(12, 12, 12).copy(alpha = 0.35f)),
        contentAlignment = Alignment.Center,
    ) {
        val transition = rememberInfiniteTransition(label = "auth_busy")
        val rotation by transition.animateFloat(
            initialValue = 0f,
            targetValue = 360f,
            animationSpec = infiniteRepeatable(
                animation = tween(durationMillis = FloraMotion.AUTH_LAYOUT_MS, easing = FloraEasing.Linear),
                repeatMode = RepeatMode.Restart,
            ),
            label = "auth_busy_rotation",
        )
        Canvas(
            modifier = Modifier
                .size(sPx(32).dp)
                .graphicsLayer { rotationZ = rotation },
        ) {
            val inset = strokePx / 2f
            drawArc(
                color = palette.greenLight,
                startAngle = -45f,
                sweepAngle = 270f,
                useCenter = false,
                topLeft = Offset(inset, inset),
                size = Size(size.width - strokePx, size.height - strokePx),
                style = Stroke(width = strokePx),
            )
        }
    }
}

/** RN AuthErrorToast: bottom floating card with token motion and interruptible auto-dismiss. */
@Composable
internal fun AuthErrorToast(
    message: String?,
    onDismiss: (() -> Unit)?,
) {
    val palette = LocalFloraPalette.current
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val machine = remember { AuthToastMachine() }
    var toastState by remember { mutableStateOf(machine.state) }
    val progress = remember { Animatable(0f) }
    val events = remember { Channel<AuthToastEvent>(Channel.UNLIMITED) }
    val currentOnDismiss by rememberUpdatedState(onDismiss)

    LaunchedEffect(Unit) {
        var animationJob: Job? = null
        var timerJob: Job? = null
        for (event in events) {
            val effects = machine.reduce(event)
            toastState = machine.state
            for (effect in effects) {
                when (effect) {
                    is AuthToastEffect.StartEnter -> {
                        animationJob?.cancel()
                        animationJob = launch {
                            progress.snapTo(0f)
                            progress.animateTo(
                                targetValue = 1f,
                                animationSpec = tween(
                                    durationMillis = FloraMotion.AUTH_TOAST_ENTER_MS,
                                    easing = FloraEasing.CubicOut,
                                ),
                            )
                            events.trySend(AuthToastEvent.EnterFinished(effect.generation))
                        }
                    }

                    is AuthToastEffect.StartExit -> {
                        animationJob?.cancel()
                        animationJob = launch {
                            progress.animateTo(
                                targetValue = 0f,
                                animationSpec = tween(
                                    durationMillis = FloraMotion.AUTH_TOAST_EXIT_MS,
                                    easing = FloraEasing.CubicIn,
                                ),
                            )
                            events.trySend(AuthToastEvent.ExitFinished(effect.generation))
                        }
                    }

                    is AuthToastEffect.StartDismissTimer -> {
                        timerJob?.cancel()
                        timerJob = launch {
                            delay(effect.delayMs.toLong())
                            events.trySend(AuthToastEvent.TimerFired(effect.generation))
                        }
                    }

                    AuthToastEffect.CancelDismissTimer -> {
                        timerJob?.cancel()
                        timerJob = null
                    }

                    AuthToastEffect.Hide -> Unit
                    AuthToastEffect.NotifyDismiss -> currentOnDismiss?.invoke()
                }
            }
        }
    }

    LaunchedEffect(message) {
        events.trySend(AuthToastEvent.MessageChanged(message))
    }

    val shown = toastState.visibleMessage ?: return
    val density = LocalDensity.current
    val slidePx = with(density) { sPx(28).dp.toPx() }
    val shape = RoundedCornerShape(sPx(16).dp)
    Box(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = sPx(20).dp)
            .padding(bottom = maxOf(navBottom, sPx(16).dp)),
        contentAlignment = Alignment.BottomCenter,
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .widthIn(max = sPx(380).dp)
                .graphicsLayer {
                    alpha = progress.value
                    translationY = slidePx * (1f - progress.value)
                }
                .clip(shape)
                .background(Color(20, 20, 20).copy(alpha = 0.96f))
                .border(1.dp, Color(151, 154, 158).copy(alpha = 0.45f), shape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                ) {
                    events.trySend(AuthToastEvent.Tapped)
                }
                .padding(horizontal = sPx(17).dp, vertical = sPx(13).dp)
                .semantics {
                    liveRegion = LiveRegionMode.Polite
                },
        ) {
            Text(
                text = shown,
                style = authTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.4,
                    lineHeight = 18,
                    textAlign = TextAlign.Center,
                ),
                textAlign = TextAlign.Center,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

/** RN devHint / reset-success copy style, with an optional emphasized fragment (dev code). */
@Composable
internal fun AuthDevHint(
    text: String,
    modifier: Modifier = Modifier,
    strongText: String? = null,
) {
    val palette = LocalFloraPalette.current
    val strong = strongText?.takeIf { it.isNotEmpty() && text.contains(it) }
    val body = if (strong == null) {
        AnnotatedString(text)
    } else {
        buildAnnotatedString {
            val start = text.indexOf(strong)
            append(text.substring(0, start))
            withStyle(
                SpanStyle(
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = tracking(0.8).sp,
                ),
            ) {
                append(strong)
            }
            append(text.substring(start + strong.length))
        }
    }
    Text(
        text = body,
        style = authTextStyle(
            fontSize = 12,
            weight = FontWeight.Light,
            color = palette.gray,
            lineHeight = 17,
            textAlign = TextAlign.Center,
        ),
        textAlign = TextAlign.Center,
        modifier = modifier
            .fillMaxWidth()
            .padding(bottom = sPx(8).dp),
    )
}

/** Forgot-password link inside the 34 dp pre-submit slot. */
@Composable
internal fun AuthForgotPasswordLink(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    Box(
        modifier = modifier
            .padding(top = sPx(2).dp)
            .height(sPx(34).dp)
            .fillMaxWidth(),
    ) {
        Text(
            text = text,
            style = authTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.gray,
                letterSpacing = 0.4,
                lineHeight = 18,
            ),
            maxLines = 1,
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset(x = (1f / 3f).dp, y = (-2f / 3f).dp)
                .padding(end = sPx(2).dp)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    enabled = enabled,
                    onClick = onClick,
                )
                .semantics {
                    contentDescription = strings.get("mobile.auth.action.forgot_password_label")
                }
                .testTag("forgot_password_link_button"),
        )
    }
}

/** Empty reserved slot matching RN `preSubmitSlot` (34 dp + 2 dp top margin). */
@Composable
internal fun AuthPreSubmitSlot(
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit = {},
) {
    Box(
        modifier = modifier
            .padding(top = sPx(2).dp)
            .height(sPx(34).dp)
            .fillMaxWidth(),
    ) {
        content()
    }
}

/** Unused spacer helper for exact blank heights. */
@Composable
private fun AuthGap(height: Dp) {
    Spacer(Modifier.height(height))
}
