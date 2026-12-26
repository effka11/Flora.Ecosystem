package social.flora.mobile.feature.auth

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.PlatformTextStyle
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.kegl
import social.flora.i18n.LocalFloraStrings
import social.flora.ui.FloraIcons

/**
 * Native React Navigation stack header replica: `surface` background, 56 dp
 * toolbar under the status bar, 56 dp back hit area and 20 sp medium title at
 * x = 72 dp.
 */
@Composable
internal fun RnStackHeader(
    title: String,
    onBack: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val strings = LocalFloraStrings.current
    val density = LocalDensity.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val toolbarHeight = 56.dp
    val shadowPx = with(density) { (5f / 3f).dp.toPx() }
    val titleShiftPx = with(density) { (-1f / 3f).dp.toPx() }
    Box(
        modifier = modifier
            .fillMaxWidth()
            .height(statusTop + toolbarHeight)
            .background(palette.surface)
            // React Navigation header elevation: 5 px shadow strip below the bar.
            .drawWithContent {
                drawContent()
                drawRect(
                    color = Color.Black.copy(alpha = 0.1f),
                    topLeft = Offset(0f, size.height),
                    size = Size(size.width, shadowPx),
                )
            },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .height(toolbarHeight)
                .align(Alignment.BottomStart),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .fillMaxHeight()
                    .size(width = 56.dp, height = 56.dp)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        role = Role.Button,
                        onClick = onBack,
                    )
                    .semantics {
                        contentDescription = strings.get("mobile.common.back")
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = FloraIcons.arrowBack,
                    contentDescription = null,
                    tint = palette.textPrimary,
                    modifier = Modifier.size(24.dp),
                )
            }
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxHeight()
                    .padding(start = 16.dp, end = 16.dp),
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(
                    text = title,
                    modifier = Modifier.graphicsLayer { translationY = titleShiftPx },
                    style = TextStyle(
                        color = palette.textPrimary,
                        fontSize = kegl(20).sp,
                        fontWeight = FontWeight.Medium,
                        fontFamily = FontFamily.SansSerif,
                        letterSpacing = 0.sp,
                        platformStyle = PlatformTextStyle(includeFontPadding = true),
                    ),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
