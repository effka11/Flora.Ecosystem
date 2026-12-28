package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx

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
