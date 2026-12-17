package social.flora.mobile.shell.chrome

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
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
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Shared auth chrome of the debug shell, mirroring `components/auth`:
 * `auth_logo.tsx`, `auth_field.tsx`, `auth_submit_button.tsx`,
 * `auth_footer_links.tsx`, `auth_error_toast.tsx` and `styles.ts`.
 *
 * The API is shared by `login` (wave 189) and `register` /
 * `complete_profile` (wave 190). Sizes come from the caller's trellis box via
 * `modifier`; the composables only draw the source content inside it.
 */
internal enum class FloraAuthFieldIcon { Mail, Lock, User, At }

internal const val FLORA_AUTH_LOGO_TEXT: String = "FLORA ID"

/** Source `logoRow` minHeight (`sPx(66)`); a caller's fixed box height wins. */
internal val FloraAuthLogoMinHeight: Dp = 66.dp

/** Source `submit` height (`sPx(52)`); a caller's fixed box height wins. */
internal val FloraAuthSubmitSourceHeight: Dp = 52.dp

/** Source `grayLight`; both `grayLight` and `whiteTemplate` are #DDE2E8 in the dark palette. */
private val FloraAuthGrayLight = FloraChrome.Colors.WhiteTemplate

private const val FLORA_AUTH_PRESSED_ALPHA = 0.72f
private const val FLORA_AUTH_SUBMIT_PRESSED_ALPHA = 0.94f
private const val FLORA_AUTH_SUBMIT_PRESSED_SCALE = 0.988f
private const val FLORA_AUTH_SUBMIT_DISABLED_ALPHA = 0.45f
private const val FLORA_AUTH_FOCUS_MS = 180
private const val FLORA_AUTH_BUSY_MS = 700

internal fun floraAuthFieldIcon(icon: FloraAuthFieldIcon): ImageVector = when (icon) {
    FloraAuthFieldIcon.Mail -> FloraAuthIcons.Mail
    FloraAuthFieldIcon.Lock -> FloraAuthIcons.Lock
    FloraAuthFieldIcon.User -> FloraAuthIcons.User
    FloraAuthFieldIcon.At -> FloraAuthIcons.At
}

internal fun floraAuthIconSizeDp(icon: FloraAuthFieldIcon): Int =
    if (icon == FloraAuthFieldIcon.Lock) 20 else 18

internal fun floraAuthFooterMutedAction(
    onMutedClick: (() -> Unit)?,
    onAccentClick: () -> Unit,
): () -> Unit = onMutedClick ?: onAccentClick

/**
 * Source `AuthLogo`: the letters of `FLORA ID` in 40 sp Light with 3 sp
 * tracking and 30 sp line height, centered in a 66 dp row; the first `ID`
 * letter keeps the 27 dp source gap. The source row's 24/32 dp outer margins
 * belong to the auth screen layout, so trellis surfaces place the logo box
 * themselves and pass its size through [modifier].
 */
@Composable
internal fun FloraAuthLogo(modifier: Modifier = Modifier) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .defaultMinSize(minHeight = FloraAuthLogoMinHeight)
            .clearAndSetSemantics {
                heading()
                contentDescription = FLORA_AUTH_LOGO_TEXT
            },
        horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        "FLORA".forEach { letter ->
            AuthLogoLetter(letter)
        }
        AuthLogoLetter('I', startGap = 27.dp)
        AuthLogoLetter('D')
    }
}

@Composable
private fun AuthLogoLetter(letter: Char, startGap: Dp = 0.dp) {
    Text(
        text = letter.toString(),
        modifier = Modifier.padding(start = startGap),
        color = FloraChrome.Colors.WhiteTemplate,
        fontSize = 40.sp,
        fontWeight = FontWeight.Light,
        letterSpacing = 3.sp,
        lineHeight = 30.sp,
        maxLines = 1,
    )
}

/**
 * Source `AuthField`: 24 dp icon cell with an 18/20 dp glyph, a 15 sp Light
 * BasicTextField with 1.8 sp tracking, a 34 dp eye toggle inside the input
 * wrap and a 1 dp `gray` underline with an accent focus layer animated over
 * 180 ms. The caller provides the box size; no Material label is drawn.
 */
@Composable
internal fun FloraAuthField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    icon: FloraAuthFieldIcon,
    modifier: Modifier = Modifier,
    whiteTheme: Boolean = false,
    password: Boolean = false,
    passwordVisible: Boolean = false,
    onTogglePassword: (() -> Unit)? = null,
    showPasswordContentDescription: String = "",
    hidePasswordContentDescription: String = "",
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
) {
    var focused by remember { mutableStateOf(false) }
    val focusProgress by animateFloatAsState(
        targetValue = if (focused) 1f else 0f,
        animationSpec = tween(durationMillis = FLORA_AUTH_FOCUS_MS),
        label = "floraAuthFieldFocus",
    )
    val iconColor = if (whiteTheme) FloraChrome.Colors.WhiteTemplate else FloraChrome.Colors.Gray
    val inputColor = if (whiteTheme) FloraChrome.Colors.WhiteTemplate else FloraAuthGrayLight
    val visualTransformation = if (password && !passwordVisible) {
        PasswordVisualTransformation()
    } else {
        VisualTransformation.None
    }
    val toggleInteraction = remember { MutableInteractionSource() }

    Box(modifier = modifier) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 42.dp)
                .align(Alignment.CenterStart),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(11.dp),
        ) {
            Box(
                modifier = Modifier.width(24.dp),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = floraAuthFieldIcon(icon),
                    contentDescription = null,
                    modifier = Modifier.size(floraAuthIconSizeDp(icon).dp),
                    tint = iconColor,
                )
            }
            Box(
                modifier = Modifier.weight(1f),
                contentAlignment = Alignment.CenterStart,
            ) {
                BasicTextField(
                    value = value,
                    onValueChange = onValueChange,
                    modifier = Modifier
                        .fillMaxWidth()
                        .onFocusChanged { focused = it.isFocused }
                        .padding(end = 34.dp, bottom = 2.dp),
                    textStyle = TextStyle(
                        color = inputColor,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.Light,
                        letterSpacing = 1.8.sp,
                    ),
                    singleLine = true,
                    visualTransformation = visualTransformation,
                    keyboardOptions = keyboardOptions,
                    keyboardActions = keyboardActions,
                    cursorBrush = SolidColor(inputColor),
                    decorationBox = { innerTextField ->
                        Box(contentAlignment = Alignment.CenterStart) {
                            if (value.isEmpty()) {
                                Text(
                                    text = placeholder,
                                    color = FloraChrome.Colors.Gray,
                                    fontSize = 15.sp,
                                    fontWeight = FontWeight.Light,
                                    letterSpacing = 1.8.sp,
                                    maxLines = 1,
                                )
                            }
                            innerTextField()
                        }
                    },
                )
                if (password && value.isNotEmpty() && onTogglePassword != null) {
                    Box(
                        modifier = Modifier
                            .align(Alignment.CenterEnd)
                            .offset(y = (-2).dp)
                            .size(34.dp)
                            .clickable(
                                interactionSource = toggleInteraction,
                                indication = null,
                                role = Role.Button,
                                onClick = onTogglePassword,
                            ),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = if (passwordVisible) {
                                FloraAuthIcons.Eye
                            } else {
                                FloraAuthIcons.EyeOff
                            },
                            contentDescription = if (passwordVisible) {
                                hidePasswordContentDescription
                            } else {
                                showPasswordContentDescription
                            },
                            modifier = Modifier.size(18.dp),
                            tint = FloraChrome.Colors.Gray,
                        )
                    }
                }
            }
        }
        Box(
            modifier = Modifier
                .align(Alignment.BottomCenter)
                .fillMaxWidth()
                .height(1.dp)
                .background(FloraChrome.Colors.Gray),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .graphicsLayer {
                        alpha = focusProgress
                        scaleX = 0.35f + 0.65f * focusProgress
                    }
                    .background(FloraChrome.Colors.WhiteTemplate),
            )
        }
    }
}

/**
 * Source `AuthSubmitButton`: a transparent 20 dp-radius pill with a 1 dp gray
 * border and 15 sp Light button tracking. Disabled opacity 0.45; pressed
 * opacity 0.94 with scale 0.988; loading swaps the label for a 32 dp accent
 * ring rotating linearly over 700 ms.
 */
@Composable
internal fun FloraAuthSubmitButton(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    loading: Boolean = false,
    enabled: Boolean = true,
    whiteTheme: Boolean = false,
) {
    val isDisabled = !enabled || loading
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val shape = RoundedCornerShape(20.dp)
    val contentColor = if (whiteTheme) FloraChrome.Colors.WhiteTemplate else FloraAuthGrayLight

    Box(
        modifier = modifier
            .defaultMinSize(minHeight = FloraAuthSubmitSourceHeight)
            .graphicsLayer {
                alpha = when {
                    isDisabled -> FLORA_AUTH_SUBMIT_DISABLED_ALPHA
                    pressed -> FLORA_AUTH_SUBMIT_PRESSED_ALPHA
                    else -> 1f
                }
                val scale = if (pressed && !isDisabled) FLORA_AUTH_SUBMIT_PRESSED_SCALE else 1f
                scaleX = scale
                scaleY = scale
            }
            .border(width = 1.dp, color = FloraChrome.Colors.Gray, shape = shape)
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                enabled = !isDisabled,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(bottom = 3.dp),
        contentAlignment = Alignment.Center,
    ) {
        if (loading) {
            val transition = rememberInfiniteTransition(label = "floraAuthBusy")
            val angle by transition.animateFloat(
                initialValue = 0f,
                targetValue = 360f,
                animationSpec = infiniteRepeatable(
                    animation = tween(durationMillis = FLORA_AUTH_BUSY_MS, easing = LinearEasing),
                    repeatMode = RepeatMode.Restart,
                ),
                label = "floraAuthBusyRotation",
            )
            Canvas(
                modifier = Modifier
                    .size(32.dp)
                    .graphicsLayer { rotationZ = angle },
            ) {
                drawArc(
                    color = contentColor,
                    startAngle = 0f,
                    sweepAngle = 270f,
                    useCenter = false,
                    style = Stroke(width = 2.dp.toPx()),
                )
            }
        } else {
            Text(
                text = label,
                color = contentColor,
                fontSize = 15.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = 1.6.sp,
                textAlign = TextAlign.Center,
            )
        }
    }
}

/**
 * Source `AuthFooterLinks`: centered row with a 15 dp gap between the muted
 * link, the hidden arrow and the accent link. Both labels are pressable with
 * opacity 0.72; the muted label falls back to the accent action.
 */
@Composable
internal fun FloraAuthFooterLinks(
    mutedText: String,
    accentText: String,
    onAccentClick: () -> Unit,
    modifier: Modifier = Modifier,
    onMutedClick: (() -> Unit)? = null,
) {
    val mutedAction = floraAuthFooterMutedAction(onMutedClick, onAccentClick)
    Row(
        modifier = modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(15.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FooterLinkText(
            text = mutedText,
            color = FloraChrome.Colors.Gray,
            onClick = mutedAction,
        )
        Text(
            text = "\u2192",
            modifier = Modifier.clearAndSetSemantics {},
            color = FloraChrome.Colors.Gray,
            fontSize = 15.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 1.8.sp,
        )
        FooterLinkText(
            text = accentText,
            color = FloraChrome.Colors.WhiteTemplate,
            onClick = onAccentClick,
        )
    }
}

@Composable
private fun FooterLinkText(
    text: String,
    color: Color,
    onClick: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Text(
        text = text,
        modifier = Modifier
            .graphicsLayer { alpha = if (pressed) FLORA_AUTH_PRESSED_ALPHA else 1f }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            ),
        color = color,
        fontSize = 15.sp,
        fontWeight = FontWeight.Light,
        letterSpacing = 1.8.sp,
    )
}

/** Source `backLink`: centered 14 sp Light gray text with 1.55 sp tracking. */
@Composable
internal fun FloraAuthBackLink(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (pressed) FLORA_AUTH_PRESSED_ALPHA else 1f }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            color = FloraChrome.Colors.Gray,
            fontSize = 14.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 1.55.sp,
            textAlign = TextAlign.Center,
        )
    }
}

/**
 * Source `AuthErrorToast`: centered bottom toast with a 16 dp radius, the
 * `rgba(151, 154, 158, 0.45)` border and `rgba(20, 20, 20, 0.96)` fill and
 * a 380 dp max width. The host box provides the horizontal screen inset. A null
 * message renders nothing; live-region politeness announces the text.
 */
@Composable
internal fun FloraAuthErrorToast(
    message: String?,
    modifier: Modifier = Modifier,
) {
    if (message != null) {
        Box(
            modifier = modifier.fillMaxWidth(),
            contentAlignment = Alignment.Center,
        ) {
            val shape = RoundedCornerShape(16.dp)
            Box(
                modifier = Modifier
                    .widthIn(max = 380.dp)
                    .fillMaxWidth()
                    .background(color = Color(0xF5141414), shape = shape)
                    .border(width = 1.dp, color = Color(0x73979A9E), shape = shape)
                    .padding(horizontal = 16.dp, vertical = 12.dp)
                    .semantics(mergeDescendants = true) {
                        liveRegion = LiveRegionMode.Polite
                    },
            ) {
                Text(
                    text = message,
                    modifier = Modifier.fillMaxWidth(),
                    color = FloraAuthGrayLight,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Light,
                    letterSpacing = 0.4.sp,
                    lineHeight = 18.sp,
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}
