package social.flora.ui

import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx

/** Thin ring spinner shared by inline loading states across the shell surfaces. */
@Composable
fun FloraCircularProgress(
    modifier: Modifier = Modifier,
    color: Color = LocalFloraPalette.current.greenLight,
    sizeDp: Int = 20,
    strokeWidthDp: Int = 2,
) {
    CircularProgressIndicator(
        color = color,
        strokeWidth = strokeWidthDp.dp,
        modifier = modifier.size(sPx(sizeDp).dp),
    )
}
