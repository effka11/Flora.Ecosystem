package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Initials avatar of the source `components/flora_avatar.tsx`: a 45 dp circle
 * filled with `surface`, initials at `size * 0.36` in `whiteTemplate`.
 * Photo loading, the blocked-account strike and the online dot are residual.
 */
@Composable
internal fun FloraAvatar(
    initials: String,
    modifier: Modifier = Modifier,
    size: Dp = FloraChrome.Metrics.AVATAR_DP.dp,
) {
    Box(
        modifier = modifier
            .size(size)
            .clip(CircleShape)
            .background(FloraChrome.Colors.Surface),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = initials,
            color = FloraChrome.Colors.WhiteTemplate,
            fontSize = (size.value * FloraChrome.Type.AVATAR_INITIALS_RATIO).sp,
            fontWeight = FontWeight.Light,
            letterSpacing = 0.48.sp,
            maxLines = 1,
        )
    }
}

/**
 * Initials of [displayName]: the first letters of up to two words, upper-cased
 * (`profileInitials` of `@flora/client-core/display`). Blank input yields `?`.
 */
internal fun floraAvatarInitials(displayName: String): String {
    val words = displayName.trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
    if (words.isEmpty()) return "?"
    return words
        .take(2)
        .joinToString(separator = "") { word -> word.first().uppercaseChar().toString() }
}
