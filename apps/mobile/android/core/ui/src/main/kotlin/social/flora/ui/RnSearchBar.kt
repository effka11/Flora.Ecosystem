package social.flora.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx

/**
 * RN bordered search input used by Communities, Messages and Music headers:
 * search icon, inline placeholder, single-line field and the rotated clear
 * button. Callers keep their own focus requester to request focus on open.
 */
@Composable
fun RnSearchBar(
    value: String,
    placeholder: String,
    clearLabel: String,
    onValueChange: (String) -> Unit,
    onClose: () -> Unit,
    focusRequester: FocusRequester,
    modifier: Modifier = Modifier,
    iconLabel: String? = null,
    placeholderEllipsis: Boolean = false,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .heightIn(min = sPx(45).dp)
            .border(1.dp, palette.greenDark, RoundedCornerShape(sPx(12).dp))
            // RN border-box: border + 14 dp horizontal, 1 dp vertical inset.
            .padding(horizontal = sPx(14).dp + 1.dp, vertical = 1.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        if (iconLabel != null) {
            Box(modifier = Modifier.semantics { contentDescription = iconLabel }) {
                Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
            }
        } else {
            Ionicon("search-outline", size = sPx(20).sp, color = palette.gray)
        }
        Box(
            modifier = Modifier.weight(1f).padding(start = 4.dp),
            contentAlignment = Alignment.CenterStart,
        ) {
            if (value.isEmpty()) {
                Text(
                    text = placeholder,
                    style = rnRowSubtitleStyle(palette),
                    maxLines = 1,
                    overflow = if (placeholderEllipsis) TextOverflow.Ellipsis else TextOverflow.Clip,
                )
            }
            BasicTextField(
                value = value,
                onValueChange = onValueChange,
                singleLine = true,
                interactionSource = remember { MutableInteractionSource() },
                textStyle = rnRowTitleStyle(palette),
                cursorBrush = SolidColor(palette.greenLight),
                modifier = Modifier
                    .fillMaxWidth()
                    .focusRequester(focusRequester),
            )
        }
        Box(
            modifier = Modifier
                .size(sPx(28).dp)
                .floraClickable(
                    role = Role.Button,
                    onClick = onClose,
                )
                .semantics { contentDescription = clearLabel },
            contentAlignment = Alignment.Center,
        ) {
            Ionicon(
                name = "add",
                size = sPx(24).sp,
                color = palette.greenLight,
                modifier = Modifier.graphicsLayer { rotationZ = 45f },
            )
        }
    }
}
