package social.flora.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings

/** Surface card with optional border and click handling; fills the available box. */
@Composable
fun FloraCard(
    modifier: Modifier = Modifier,
    containerColor: Color = LocalFloraPalette.current.surface,
    contentColor: Color = LocalFloraPalette.current.textPrimary,
    border: BorderStroke? = BorderStroke(1.dp, LocalFloraPalette.current.grayDivider),
    shape: Shape = RoundedCornerShape(sPx(12).dp),
    onClick: (() -> Unit)? = null,
    testTag: String? = null,
    content: @Composable BoxScope.() -> Unit,
) {
    val borderModifier = if (border != null) Modifier.border(border, shape) else Modifier
    val clickModifier = if (onClick != null) {
        Modifier.clickable(role = Role.Button, onClick = onClick)
    } else {
        Modifier
    }
    CompositionLocalProvider(LocalContentColor provides contentColor) {
        Box(
            modifier = modifier
                .fillMaxSize()
                .clip(shape)
                .background(containerColor)
                .then(borderModifier)
                .then(clickModifier)
                .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
            content = content,
        )
    }
}

/** Builds up to two uppercase initials from a display name. */
fun floraInitials(source: String?): String {
    val words = source?.trim()?.split(Regex("\\s+"))?.filter { it.isNotEmpty() }.orEmpty()
    if (words.isEmpty()) return ""
    return words.take(2).joinToString("") { it.first().uppercaseChar().toString() }
}

/**
 * Circular avatar: initials when available, otherwise the placeholder icon.
 * Network images are intentionally not loaded in core/ui; a `sizeDp` of null
 * fills the available box (TrellisBox content).
 */
@Composable
fun FloraAvatar(
    initials: String? = null,
    modifier: Modifier = Modifier,
    sizeDp: Dp? = null,
    icon: ImageVector = FloraIcons.person,
    background: Color = LocalFloraPalette.current.accentFillSubtle,
    contentColor: Color = LocalFloraPalette.current.textSecondary,
    testTag: String? = null,
) {
    val label = floraInitials(initials)
    val sizing = if (sizeDp != null) Modifier.size(sizeDp) else Modifier.fillMaxSize()
    Box(
        modifier = modifier
            .then(sizing)
            .clip(CircleShape)
            .background(background)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        if (label.isNotEmpty()) {
            FloraText(
                text = label,
                style = floraTextStyle(
                    n = 14,
                    lineHeightRatio = 1.2f,
                    weight = FontWeight.SemiBold,
                    color = contentColor,
                ),
                maxLines = 1,
                textAlign = TextAlign.Center,
            )
        } else {
            FloraIcon(
                icon = icon,
                contentDescription = null,
                tint = contentColor,
                size = sPx(20).dp,
            )
        }
    }
}

/**
 * Compact count/text badge. Renders nothing when both [text] is null and
 * [count] is null or non-positive; counts above 99 render as `99+`.
 */
@Composable
fun FloraBadge(
    modifier: Modifier = Modifier,
    text: String? = null,
    count: Int? = null,
    containerColor: Color = LocalFloraPalette.current.signalSolid,
    contentColor: Color = LocalFloraPalette.current.bg,
    testTag: String? = null,
) {
    val label = text ?: count?.let { value ->
        when {
            value <= 0 -> null
            value > 99 -> "99+"
            else -> value.toString()
        }
    } ?: return
    Box(
        modifier = modifier
            .defaultMinSize(minWidth = sPx(16).dp, minHeight = sPx(16).dp)
            .clip(RoundedCornerShape(50))
            .background(containerColor)
            .padding(horizontal = sPx(5).dp, vertical = sPx(1).dp)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        FloraText(
            text = label,
            style = floraTextStyle(
                n = 10,
                lineHeightRatio = 1.2f,
                weight = FontWeight.SemiBold,
                color = contentColor,
            ),
            maxLines = 1,
        )
    }
}

/** Hairline divider centered inside its box (horizontal by default). */
@Composable
fun FloraDivider(
    modifier: Modifier = Modifier,
    color: Color = LocalFloraPalette.current.grayDivider,
    thickness: Dp = 1.dp,
    vertical: Boolean = false,
    testTag: String? = null,
) {
    Box(
        modifier = modifier
            .fillMaxSize()
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = (if (vertical) {
                Modifier.fillMaxHeight().width(thickness)
            } else {
                Modifier.fillMaxWidth().height(thickness)
            }).background(color),
        )
    }
}

/** Static skeleton placeholder block; fills the available box by default. */
@Composable
fun FloraSkeleton(
    modifier: Modifier = Modifier,
    shape: Shape = RoundedCornerShape(sPx(8).dp),
    color: Color = LocalFloraPalette.current.accentFillSubtle,
    testTag: String? = null,
) {
    Box(
        modifier = modifier
            .fillMaxSize()
            .clip(shape)
            .background(color)
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
    )
}

/** Centered progress spinner with a fixed diameter inside the available box. */
@Composable
fun FloraSpinner(
    modifier: Modifier = Modifier,
    color: Color = LocalFloraPalette.current.accent,
    trackColor: Color = LocalFloraPalette.current.grayDivider,
    strokeWidth: Dp = sPx(3).dp,
    size: Dp = sPx(24).dp,
    testTag: String? = null,
) {
    Box(
        modifier = modifier
            .fillMaxSize()
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier),
        contentAlignment = Alignment.Center,
    ) {
        CircularProgressIndicator(
            modifier = Modifier.size(size),
            color = color,
            trackColor = trackColor,
            strokeWidth = strokeWidth,
        )
    }
}

/** Centered empty state with icon, title, optional message and action. */
@Composable
fun FloraEmptyState(
    title: String,
    modifier: Modifier = Modifier,
    message: String? = null,
    icon: ImageVector = FloraIcons.info,
    action: (@Composable () -> Unit)? = null,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxSize()
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier)
            .padding(sPx(8).dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(4).dp),
        ) {
            FloraIcon(
                icon = icon,
                contentDescription = null,
                tint = palette.textMuted,
                size = sPx(32).dp,
            )
            FloraText(
                text = title,
                style = FloraTextStyles.sectionTitle(),
                textAlign = TextAlign.Center,
            )
            if (!message.isNullOrEmpty()) {
                FloraText(
                    text = message,
                    style = FloraTextStyles.caption(),
                    textAlign = TextAlign.Center,
                )
            }
            if (action != null) {
                Spacer(Modifier.height(sPx(4).dp))
                action()
            }
        }
    }
}

/** Centered error state with optional retry action. */
@Composable
fun FloraErrorState(
    message: String,
    modifier: Modifier = Modifier,
    onRetry: (() -> Unit)? = null,
    title: String = LocalFloraStrings.current.get("mobile.common.error"),
    retryLabel: String = LocalFloraStrings.current.get("mobile.common.retry"),
    icon: ImageVector = FloraIcons.warning,
    testTag: String? = null,
) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = modifier
            .fillMaxSize()
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier)
            .padding(sPx(8).dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(4).dp),
        ) {
            FloraIcon(
                icon = icon,
                contentDescription = null,
                tint = palette.signal,
                size = sPx(32).dp,
            )
            FloraText(
                text = title,
                style = FloraTextStyles.sectionTitle(),
                textAlign = TextAlign.Center,
            )
            FloraText(
                text = message,
                style = FloraTextStyles.caption(),
                textAlign = TextAlign.Center,
            )
            if (onRetry != null) {
                Spacer(Modifier.height(sPx(4).dp))
                Box(
                    modifier = Modifier
                        .width(sPx(140).dp)
                        .height(sPx(40).dp),
                ) {
                    FloraSecondaryButton(
                        text = retryLabel,
                        onClick = onRetry,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
            }
        }
    }
}

/** Section heading with an optional trailing action slot. */
@Composable
fun FloraSectionTitle(
    title: String,
    modifier: Modifier = Modifier,
    action: (@Composable () -> Unit)? = null,
    testTag: String? = null,
) {
    Row(
        modifier = modifier
            .fillMaxSize()
            .then(if (testTag != null) Modifier.testTag(testTag) else Modifier)
            .padding(horizontal = sPx(4).dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FloraText(
            text = title,
            style = FloraTextStyles.sectionTitle(),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (action != null) {
            action()
        }
    }
}
