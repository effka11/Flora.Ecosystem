package social.flora.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.dp
import social.flora.design.FloraPalette

/** Floating menu card: soft shadow, clipped surface and hairline border. */
fun Modifier.floraMenuSurface(palette: FloraPalette, shape: Shape): Modifier = this
    .shadow(
        elevation = 12.dp,
        shape = shape,
        clip = false,
        ambientColor = Color.Black,
        spotColor = Color.Black,
    )
    .clip(shape)
    .background(palette.bg)
    .border(1.dp, palette.overlay(0.06f), shape)
