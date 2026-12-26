package social.flora.mobile.feature.messages

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.ui.rnTextStyle

/** RN list banner shell (`styles.banner`): amber wash panel above the conversation list. */
@Composable
internal fun MessagesFscpBanner(
    banner: FscpBannerUi,
    strings: FloraStrings,
    onAction: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(8).dp)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp, vertical = sPx(5).dp)
            .clip(shape)
            .background(Color(0x1FFFB43C))
            .padding(sPx(12).dp),
        verticalArrangement = Arrangement.spacedBy(sPx(8).dp),
    ) {
        Text(
            text = strings.get(banner.textKey),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Normal,
                color = palette.text,
                lineHeight = 18,
            ),
        )
        val action = banner.action
        if (action != null) {
            Text(
                text = strings.get(action.labelKey),
                modifier = Modifier.clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onAction,
                ),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.SemiBold,
                    color = palette.greenLight,
                ),
            )
        }
    }
}

/** RN `v2_identity_warning_banner`: up to two D54 sender-identity warnings of one DM. */
@Composable
internal fun ThreadIdentityWarningBanner(
    warnings: List<FscpIdentityWarning>,
    peerDisplayName: String,
    strings: FloraStrings,
    onVerify: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val shown = fscpVisibleIdentityWarnings(warnings)
    if (shown.isEmpty()) return
    val palette = LocalFloraPalette.current
    val fallbackName = strings.get("mobile.chat.safety.peer_fallback")
    val name = fscpIdentityWarningName(peerDisplayName, fallbackName)
    Column(
        modifier = modifier
            .fillMaxWidth()
            .background(palette.surface)
            .border(0.dp, Color.Transparent)
            .padding(horizontal = sPx(15).dp, vertical = sPx(10).dp),
        verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        shown.forEach { warning ->
            Column(verticalArrangement = Arrangement.spacedBy(sPx(5).dp)) {
                Text(
                    text = strings.format(
                        fscpIdentityWarningTextKey(warning.kind),
                        "name" to name,
                    ),
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Normal,
                        color = palette.text,
                        lineHeight = 18,
                    ),
                )
                val chipShape = RoundedCornerShape(sPx(4).dp)
                Text(
                    text = strings.get("mobile.chat.safety.verify_code"),
                    modifier = Modifier
                        .clip(chipShape)
                        .background(palette.text.copy(alpha = 0.08f))
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            role = Role.Button,
                            onClick = onVerify,
                        )
                        .padding(horizontal = sPx(10).dp, vertical = sPx(5).dp),
                    style = rnTextStyle(
                        fontSize = 13,
                        weight = FontWeight.Medium,
                        color = palette.accent,
                    ),
                )
            }
        }
        Text(
            text = strings.get("mobile.chat.safety.hide_warning"),
            modifier = Modifier
                .clip(RoundedCornerShape(sPx(4).dp))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .padding(horizontal = sPx(10).dp, vertical = sPx(5).dp),
            style = rnTextStyle(
                fontSize = 12,
                weight = FontWeight.Normal,
                color = palette.textSecondary,
            ),
        )
    }
}

/** RN thread blocked/decrypt-fail banner (`styles.blockedBanner`). */
@Composable
internal fun ThreadFscpNoticeBanner(
    text: String,
    onClick: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(8).dp)
    val clickModifier = if (onClick != null) {
        Modifier.clickable(
            interactionSource = remember { MutableInteractionSource() },
            indication = null,
            role = Role.Button,
            onClick = onClick,
        )
    } else {
        Modifier
    }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp, vertical = sPx(4).dp)
            .clip(shape)
            .background(Color(0x1FFFB43C))
            .then(clickModifier)
            .padding(horizontal = sPx(15).dp, vertical = sPx(15).dp),
    ) {
        Text(
            text = text,
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Normal,
                color = palette.text,
                lineHeight = 18,
            ),
        )
    }
}

/** Retry row for one failed outgoing message (`mobile.chat.send.retry_*`). */
@Composable
internal fun ThreadSendRetryBar(
    text: String,
    actionLabel: String,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = sPx(15).dp, vertical = sPx(5).dp),
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(10).dp),
    ) {
        Text(
            text = text,
            modifier = Modifier.weight(1f),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Normal,
                color = palette.signal,
            ),
        )
        Text(
            text = actionLabel,
            modifier = Modifier
                .clip(RoundedCornerShape(sPx(8).dp))
                .background(palette.surfaceElevated)
                .border(1.dp, palette.border, RoundedCornerShape(sPx(8).dp))
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onRetry,
                )
                .padding(horizontal = sPx(12).dp, vertical = sPx(7).dp),
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Medium,
                color = palette.greenLight,
            ),
        )
    }
}
