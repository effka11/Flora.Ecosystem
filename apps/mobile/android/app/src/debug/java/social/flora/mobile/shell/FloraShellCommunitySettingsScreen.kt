package social.flora.mobile.shell

import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChrome

/** Target of the «Назад» action: the shell Welcome, mirroring `router.back()`. */
internal val COMMUNITY_SETTINGS_BACK_TARGET: FloraShellScreen = FloraShellScreen.Welcome

/** Declared boxes of `design/layout/mobile/community_settings.json`, in fine cells. */
internal object FloraShellCommunitySettingsGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val INSET_LEFT = 4
    const val INSET_RIGHT = 4

    const val MESSAGE_TOP = 64
    const val MESSAGE_HEIGHT = 12
    const val MESSAGE_GAP = MESSAGE_TOP - CONTENT_TOP

    const val BACK_TOP = 80
    const val BACK_HEIGHT = 12
    const val BACK_GAP = BACK_TOP - (MESSAGE_TOP + MESSAGE_HEIGHT)
}

/** Box ids of `design/layout/mobile/community_settings.json` exposed as Compose test tags. */
internal object FloraShellCommunitySettingsTags {
    const val MESSAGE = "message"
    const val BACK = "back"
}

/** Source access-denied styles of `apps/mobile/app/community-settings/[slug].tsx`. */
internal object FloraShellCommunitySettingsStyle {
    /** Source `styles.errorText`: `signal`, centered, 15 sp body line. */
    val ErrorColor: Color = FloraChrome.Colors.Signal
    val ErrorFontSize: TextUnit = 15.sp
    val ErrorLineHeight: TextUnit = 20.sp

    /** Source `styles.backBtn`: padding 30/15, 1 dp `border` (#1e1e1f), radius 8. */
    val BackBorderWidth: Dp = 1.dp
    val BackBorderColor: Color = FloraChrome.Colors.Border
    val BackRadius: Dp = 8.dp
    val BackPaddingHorizontal: Dp = 30.dp
    val BackPaddingVertical: Dp = 15.dp

    /** Source `styles.backBtnText`: `text` (`whiteTemplate`). */
    val BackTextColor: Color = FloraChrome.Colors.WhiteTemplate
    val BackFontSize: TextUnit = 15.sp
    val BackLineHeight: TextUnit = 20.sp

    /** Shell PRESS motion opacity (0.72). */
    val BackPressedAlpha: Float = FloraChrome.Motion.PRESSED_ALPHA
}

/**
 * Debug `community_settings` surface (source:
 * `apps/mobile/app/community-settings/[slug].tsx`).
 *
 * The debug shell has no community session, so the source access-denied state
 * of a viewer that is not the Owner is the honest content: the `signal` message
 * and the bordered «Назад» action. The settings form, avatar upload, save and
 * delete are residual. The action returns to the shell Welcome through [onBack].
 *
 * Geometry is the declared trellis surface
 * `design/layout/mobile/community_settings.json`: the frozen `message` and
 * `back` boxes keep their whole fine-cell positions and box ids as test tags,
 * which are exposed to UIAutomator as the resource ids. The message and the
 * button stay centered inside their declared boxes.
 */
@Composable
internal fun CommunitySettingsScreen(modifier: Modifier, onBack: () -> Unit) {
    val boxes = FloraShellCommunitySettingsGrid
    Column(
        modifier = modifier.padding(
            start = FloraShellGrid.cells(boxes.INSET_LEFT),
            end = FloraShellGrid.cells(boxes.INSET_RIGHT),
        ),
    ) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.MESSAGE_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.MESSAGE_HEIGHT))
                .testTag(FloraShellCommunitySettingsTags.MESSAGE),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = stringResource(R.string.flora_shell_community_settings_access_denied),
                modifier = Modifier.fillMaxWidth(),
                color = FloraShellCommunitySettingsStyle.ErrorColor,
                fontSize = FloraShellCommunitySettingsStyle.ErrorFontSize,
                lineHeight = FloraShellCommunitySettingsStyle.ErrorLineHeight,
                textAlign = TextAlign.Center,
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.BACK_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.BACK_HEIGHT))
                .testTag(FloraShellCommunitySettingsTags.BACK),
            contentAlignment = Alignment.Center,
        ) {
            CommunitySettingsBackButton(onBack = onBack)
        }
    }
}

/** Source `Pressable` of «Назад»: bordered `r8` box, press opacity 0.72, no ripple. */
@Composable
private fun CommunitySettingsBackButton(onBack: () -> Unit) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val shape = RoundedCornerShape(FloraShellCommunitySettingsStyle.BackRadius)
    Box(
        modifier = Modifier
            .clip(shape)
            .border(
                width = FloraShellCommunitySettingsStyle.BackBorderWidth,
                color = FloraShellCommunitySettingsStyle.BackBorderColor,
                shape = shape,
            )
            .graphicsLayer {
                alpha = if (pressed) {
                    FloraShellCommunitySettingsStyle.BackPressedAlpha
                } else {
                    1f
                }
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = onBack,
            )
            .padding(
                horizontal = FloraShellCommunitySettingsStyle.BackPaddingHorizontal,
                vertical = FloraShellCommunitySettingsStyle.BackPaddingVertical,
            ),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = stringResource(R.string.flora_shell_community_settings_back),
            color = FloraShellCommunitySettingsStyle.BackTextColor,
            fontSize = FloraShellCommunitySettingsStyle.BackFontSize,
            lineHeight = FloraShellCommunitySettingsStyle.BackLineHeight,
        )
    }
}
