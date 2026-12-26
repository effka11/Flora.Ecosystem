package social.flora.mobile.feature.profile

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle

/** RN `rgba(0, 0, 0, 0.65)` modal backdrop of the profile details / avatar dialogs. */
internal val ProfileModalBackdrop = Color.Black.copy(alpha = 0.65f)

/** RN `rgba(250, 250, 250, 0.12)` dialog border shared by details and avatar modals. */
internal val ProfileModalBorder = Color(0xFFFAFAFA).copy(alpha = 0.12f)

/**
 * RN dialog frame (`modalDialog` / avatar editor `dialog`): `surface` fill with
 * `overflow: hidden` and a 1 dp border. RN paints the border 0.125 dp inside
 * the bounds and 0.125 dp thinner, so the outer subpixel edge blends with the
 * backdrop; reproduced here for baseline parity.
 */
internal fun Modifier.profileDialogFrame(
    radiusDp: androidx.compose.ui.unit.Dp,
    surface: Color,
    border: Color,
): Modifier = this
    .clip(RoundedCornerShape(radiusDp))
    .drawWithCache {
        val inset = 0.125.dp.toPx()
        val stroke = 0.875.dp.toPx()
        val outerRadius = radiusDp.toPx() - inset
        val fillPath = Path().apply {
            addRoundRect(
                RoundRect(
                    Rect(inset, inset, size.width - inset, size.height - inset),
                    CornerRadius(outerRadius),
                ),
            )
        }
        val strokePath = Path().apply {
            val pathInset = inset + stroke / 2f
            addRoundRect(
                RoundRect(
                    Rect(pathInset, pathInset, size.width - pathInset, size.height - pathInset),
                    CornerRadius(outerRadius - stroke / 2f),
                ),
            )
        }
        onDrawBehind {
            drawPath(fillPath, surface)
            drawPath(strokePath, border, style = Stroke(stroke))
        }
    }

/**
 * RN `ProfileCardHeader` details modal (`components/profile/profile_card_header.tsx`):
 * 0.65 black backdrop, centered 300 dp dialog (max 560 dp), header with title
 * and close glyph, label/value rows and the own-profile edit button. Clicking
 * the backdrop, the close button or Back closes it.
 */
@Composable
internal fun ProfileDetailsModal(
    profile: PublicProfile,
    strings: FloraStrings,
    showEdit: Boolean,
    onEditProfile: () -> Unit,
    onDismiss: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val grid = sPx(15).dp
    val gridFine = sPx(5).dp
    val title = strings.get("mobile.profile.details_title")
    val rows = remember(profile) { profileDetailsRows(profile) }
    val summary = remember(profile, title) {
        profileDetailsSummary(title, rows) { key -> strings.get(key) }
    }
    val closeLabel = strings.get("mobile.common.close")

    BackHandler(onBack = onDismiss)
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(ProfileModalBackdrop)
            .clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = onDismiss,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            modifier = Modifier
                .padding(horizontal = grid * 2)
                .fillMaxWidth()
                .widthIn(max = sPx(560).dp)
                .profileDialogFrame(grid, palette.surface, palette.overlay(0.12f))
                .padding(1.dp)
                .pointerInput(Unit) { detectTapGestures { } }
                .semantics { contentDescription = summary },
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = grid, vertical = grid),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = title,
                    style = rnTextStyle(
                        fontSize = 18,
                        weight = FontWeight.Light,
                        color = palette.whiteTemplate,
                    ),
                    maxLines = 1,
                )
                Box(
                    modifier = Modifier
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onDismiss,
                        )
                        .semantics { contentDescription = closeLabel },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = "close",
                        size = sPx(22).sp,
                        color = palette.gray,
                    )
                }
            }
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(1.dp)
                    .background(palette.overlay(0.08f)),
            )
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = grid, vertical = grid),
                verticalArrangement = Arrangement.spacedBy(gridFine * 2),
            ) {
                rows.forEach { row ->
                    Column(verticalArrangement = Arrangement.spacedBy(gridFine)) {
                        Text(
                            text = strings.get(row.labelKey),
                            modifier = Modifier.fillMaxWidth(),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = FontWeight.Light,
                                color = palette.gray,
                            ),
                        )
                        Text(
                            text = row.value,
                            modifier = Modifier.fillMaxWidth(),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = FontWeight.Light,
                                color = palette.whiteTemplate,
                            ),
                        )
                    }
                }
            }
            if (showEdit) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = grid)
                        .padding(bottom = grid)
                        .clip(RoundedCornerShape(sPx(10).dp))
                        .border(1.dp, palette.overlay(0.4f), RoundedCornerShape(sPx(10).dp))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onEditProfile,
                        )
                        .semantics { contentDescription = strings.get("mobile.profile.edit") }
                        .padding(vertical = sPx(12).dp + 1.dp),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        text = strings.get("mobile.profile.edit"),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Light,
                            color = palette.greenLight,
                            letterSpacing = 0.45,
                        ),
                        maxLines = 1,
                    )
                }
            }
        }
    }
}
