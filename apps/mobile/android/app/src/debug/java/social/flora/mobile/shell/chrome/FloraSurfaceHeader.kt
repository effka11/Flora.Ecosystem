package social.flora.mobile.shell.chrome

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R

/**
 * Source `TabScreenSearchHeader` (`components/tab_screen_search_header.tsx`):
 * a 45 dp chrome row with the menu slot, the 22/28 light title and the trailing
 * search/create slots, plus a search overlay that fades in over the same row.
 *
 * The overlay is a 45 dp box (`greenDark` 1 dp border, 12 dp radius) with the
 * idless 20 dp search glyph, a `BasicTextField` and the rotated plus clear
 * action. Opening focuses the field; the clear action empties the query and
 * closes the overlay. No Material search or app-bar components are used.
 */
@Composable
internal fun FloraSurfaceHeader(
    title: String,
    onMenu: () -> Unit,
    modifier: Modifier = Modifier,
    searchPlaceholder: String? = null,
    searchQuery: String = "",
    onSearchQueryChange: (String) -> Unit = {},
    onCreate: (() -> Unit)? = null,
    createContentDescription: String? = null,
) {
    var searchOpen by remember { mutableStateOf(false) }
    var searchMounted by remember { mutableStateOf(false) }
    val searchAlpha = remember { Animatable(0f) }
    val focusRequester = remember { FocusRequester() }
    val focusManager = LocalFocusManager.current

    LaunchedEffect(searchOpen) {
        if (searchOpen) {
            searchMounted = true
            searchAlpha.animateTo(
                targetValue = 1f,
                animationSpec = tween(
                    durationMillis = FloraChrome.Motion.SEARCH_MS,
                    easing = FloraChrome.EnergeticOpenEasing,
                ),
            )
        } else if (searchMounted) {
            focusManager.clearFocus()
            searchAlpha.animateTo(
                targetValue = 0f,
                animationSpec = tween(
                    durationMillis = FloraChrome.Motion.SEARCH_MS,
                    easing = FloraChrome.EnergeticOpenEasing,
                ),
            )
            searchMounted = false
        }
    }

    Box(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = FloraChrome.Metrics.TITLE_ROW_DP.dp)
                .padding(horizontal = 15.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FloraIconSlot(
                icon = FloraChromeIcons.Menu,
                contentDescription = stringResource(R.string.flora_shell_header_menu),
                onClick = onMenu,
            )
            Text(
                text = title,
                modifier = Modifier
                    .weight(1f)
                    .padding(start = 15.dp),
                color = FloraChrome.Colors.WhiteTemplate,
                fontSize = FloraChrome.Type.TITLE_SP.sp,
                fontWeight = FontWeight.Light,
                letterSpacing = FloraChrome.Type.TITLE_TRACKING_SP.sp,
                lineHeight = FloraChrome.Type.TITLE_LINE_SP.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (searchPlaceholder != null) {
                    HeaderIconAction(
                        icon = FloraChromeIcons.Search,
                        contentDescription = stringResource(R.string.flora_shell_header_search),
                        iconSize = 22.dp,
                        tint = FloraChrome.Colors.Gray,
                        onClick = { searchOpen = true },
                    )
                }
                if (onCreate != null) {
                    HeaderIconAction(
                        icon = FloraChromeIcons.Add,
                        contentDescription = createContentDescription.orEmpty(),
                        iconSize = 24.dp,
                        tint = FloraChrome.Colors.WhiteTemplate,
                        onClick = onCreate,
                    )
                }
            }
        }

        if (searchMounted) {
            Row(
                modifier = Modifier
                    .matchParentSize()
                    .graphicsLayer { alpha = searchAlpha.value }
                    .background(FloraChrome.Colors.Bg)
                    .padding(horizontal = 15.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(FloraChrome.Metrics.SEARCH_BOX_DP.dp)
                        .border(
                            width = 1.dp,
                            color = FloraChrome.Colors.GreenDark,
                            shape = RoundedCornerShape(FloraChrome.Metrics.SEARCH_BOX_RADIUS_DP.dp),
                        )
                        .padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(
                        imageVector = FloraChromeIcons.Search,
                        contentDescription = null,
                        modifier = Modifier.size(FloraChrome.Metrics.SEARCH_ICON_DP.dp),
                        tint = FloraChrome.Colors.Gray,
                    )
                    Spacer(modifier = Modifier.width(10.dp))
                    Box(modifier = Modifier.weight(1f)) {
                        searchPlaceholder?.let { placeholder ->
                            if (searchQuery.isEmpty()) {
                                Text(
                                    text = placeholder,
                                    color = FloraChrome.Colors.Gray,
                                    fontSize = FloraChrome.Type.BODY_SP.sp,
                                    fontWeight = FontWeight.Light,
                                    letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                                    maxLines = 1,
                                )
                            }
                        }
                        BasicTextField(
                            value = searchQuery,
                            onValueChange = onSearchQueryChange,
                            modifier = Modifier
                                .fillMaxWidth()
                                .focusRequester(focusRequester),
                            textStyle = TextStyle(
                                color = FloraChrome.Colors.WhiteTemplate,
                                fontSize = FloraChrome.Type.BODY_SP.sp,
                                fontWeight = FontWeight.Light,
                                letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
                            ),
                            cursorBrush = SolidColor(FloraChrome.Colors.WhiteTemplate),
                            singleLine = true,
                        )
                        LaunchedEffect(Unit) {
                            focusRequester.requestFocus()
                        }
                    }
                    Spacer(modifier = Modifier.width(10.dp))
                    SearchClearAction(
                        contentDescription = stringResource(R.string.flora_shell_header_search_clear),
                        onClick = {
                            onSearchQueryChange("")
                            searchOpen = false
                        },
                    )
                }
            }
        }
    }
}

@Composable
private fun HeaderIconAction(
    icon: ImageVector,
    contentDescription: String,
    iconSize: Dp,
    tint: Color,
    onClick: () -> Unit,
) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(FloraChrome.Metrics.ICON_SLOT_DP.dp)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            modifier = Modifier.size(iconSize),
            tint = tint,
        )
    }
}

@Composable
private fun SearchClearAction(contentDescription: String, onClick: () -> Unit) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(28.dp)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                onClick = onClick,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = FloraChromeIcons.Add,
            contentDescription = contentDescription,
            modifier = Modifier
                .size(FloraChrome.Metrics.ICON_DP.dp)
                .rotate(45f),
            tint = FloraChrome.Colors.WhiteTemplate,
        )
    }
}
