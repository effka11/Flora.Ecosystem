package social.flora.mobile.shell.chrome

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Static skeleton block (`overlay(0.08)`, 6 dp radius). The source has no
 * skeleton component — list loading is an `ActivityIndicator` — so this is a
 * shell-side primitive for the parity waves that replace Material placeholders.
 * The caller sizes the block.
 */
@Composable
internal fun FloraSkeleton(modifier: Modifier = Modifier) {
    Box(
        modifier = modifier.background(
            color = FloraChrome.Colors.overlay(0.08f),
            shape = RoundedCornerShape(6.dp),
        ),
    )
}

/** Centered 15 sp `gray` empty-state text of the source list surfaces. */
@Composable
internal fun FloraEmpty(text: String, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier.fillMaxWidth(),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            color = FloraChrome.Colors.Gray,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Light,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            textAlign = TextAlign.Center,
        )
    }
}
