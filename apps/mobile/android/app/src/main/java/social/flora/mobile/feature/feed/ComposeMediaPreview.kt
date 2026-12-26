package social.flora.mobile.feature.feed

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraGrid
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN compose thumbnail overlay button colors. */
private val ComposeMediaRemoveScrim = Color.Black.copy(alpha = 0.65f)

/**
 * RN `ComposeMediaPreview`: 75 dp tiles in a horizontal scroll with a 10 dp
 * gap and 5 dp vertical padding. Photos are neutral surface placeholders
 * (real decoding belongs to the media pipeline, P4/P5-2); the single video
 * slot shows the videocam glyph and label. Both carry the 22 dp remove button.
 */
@Composable
internal fun ComposeMediaPreview(
    images: List<ComposeMediaItem>,
    video: ComposeMediaItem?,
    strings: FloraStrings,
    onRemoveImage: (Int) -> Unit,
    onRemoveVideo: () -> Unit,
) {
    if (images.isEmpty() && video == null) return
    val grid = LocalFloraGrid.current
    val thumbSize = grid.cells(15)
    val thumbShape = RoundedCornerShape(grid.kDp * 2)
    val removePhotoLabel = strings.get("mobile.compose.remove_photo")
    val removeVideoLabel = strings.get("mobile.compose.remove_video")
    val videoLabel = strings.get("mobile.common.video")
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(vertical = grid.kDp),
        horizontalArrangement = Arrangement.spacedBy(grid.kDp * 2),
    ) {
        images.forEachIndexed { index, image ->
            ComposeMediaThumb(
                size = thumbSize,
                shape = thumbShape,
                removeLabel = removePhotoLabel,
                onRemove = { onRemoveImage(index) },
            ) {
                Box(
                    modifier = Modifier
                        .size(thumbSize)
                        .clip(thumbShape)
                        .background(LocalFloraPalette.current.surface),
                )
            }
        }
        if (video != null) {
            ComposeMediaThumb(
                size = thumbSize,
                shape = thumbShape,
                removeLabel = removeVideoLabel,
                onRemove = onRemoveVideo,
            ) {
                Column(
                    modifier = Modifier
                        .size(thumbSize)
                        .clip(thumbShape)
                        .border(1.dp, LocalFloraPalette.current.overlay(0.08f), thumbShape),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center,
                ) {
                    Ionicon(
                        name = "videocam",
                        size = sPx(28).sp,
                        color = LocalFloraPalette.current.greenLight,
                    )
                    Spacer(Modifier.height(sPx(4).dp))
                    Text(
                        text = videoLabel,
                        modifier = Modifier.width(thumbSize - sPx(12).dp),
                        style = rnTextStyle(
                            fontSize = 11,
                            weight = FontWeight.Light,
                            color = LocalFloraPalette.current.gray,
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

@Composable
private fun ComposeMediaThumb(
    size: Dp,
    shape: RoundedCornerShape,
    removeLabel: String,
    onRemove: () -> Unit,
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Box(modifier = Modifier.size(size)) {
        content()
        val interaction = remember { MutableInteractionSource() }
        val pressed by interaction.collectIsPressedAsState()
        Box(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .padding(sPx(4).dp)
                .size(sPx(22).dp)
                .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
                .clip(RoundedCornerShape(sPx(11).dp))
                .background(ComposeMediaRemoveScrim)
                .clickable(
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClick = onRemove,
                )
                .semantics { contentDescription = removeLabel },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(name = "close", size = sPx(14).sp, color = palette.whiteTemplate)
        }
    }
}
