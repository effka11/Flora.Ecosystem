package social.flora.mobile.shell

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FloraChipStrip
import social.flora.mobile.shell.chrome.FloraChrome
import social.flora.mobile.shell.chrome.FloraChromeIcons
import social.flora.mobile.shell.chrome.FloraContributeIcons

/**
 * Source link of the development pane (`contribute.tsx`). The debug shell action
 * is inert, so the constant stays as the declared source target only.
 */
internal const val FLORA_CONTRIBUTE_GITHUB_URL = "https://github.com/effka11/Flora.Ecosystem"

/**
 * Source link of the donations pane (`contribute.tsx`). The debug shell action
 * is inert, so the constant stays as the declared source target only.
 */
internal const val FLORA_CONTRIBUTE_BOOSTY_URL = "https://boosty.to/flora_studio/donate"

/** Tabs of the `contribute` surface, in `CONTRIBUTE_TABS` order. */
internal enum class FloraContributeTab(val labelRes: Int) {
    Development(R.string.flora_shell_contribute_tab_development),
    Donations(R.string.flora_shell_contribute_tab_donations),
}

/** Glyph of the pane action pill (`logo-github` / `heart`). */
internal enum class FloraContributeActionIcon {
    GitHub,
    Heart,
}

/** Texts, accessibility label and icon of one pane; both panes share the box geometry. */
internal data class FloraContributePane(
    val leadRes: Int,
    val noteRes: Int,
    val actionRes: Int,
    val actionDescriptionRes: Int,
    val actionIcon: FloraContributeActionIcon,
)

/** Development pane fixture, verbatim from `apps/mobile/app/(tabs)/contribute.tsx`. */
internal val contributeDevelopmentPane = FloraContributePane(
    leadRes = R.string.flora_shell_contribute_development_lead,
    noteRes = R.string.flora_shell_contribute_development_note,
    actionRes = R.string.flora_shell_contribute_development_action,
    actionDescriptionRes = R.string.flora_shell_contribute_development_action_description,
    actionIcon = FloraContributeActionIcon.GitHub,
)

/** Donations pane fixture, verbatim from `apps/mobile/app/(tabs)/contribute.tsx`. */
internal val contributeDonationsPane = FloraContributePane(
    leadRes = R.string.flora_shell_contribute_donations_lead,
    noteRes = R.string.flora_shell_contribute_donations_note,
    actionRes = R.string.flora_shell_contribute_donations_action,
    actionDescriptionRes = R.string.flora_shell_contribute_donations_action,
    actionIcon = FloraContributeActionIcon.Heart,
)

/** Pane of [tab]; the source `contributeTabIndex` maps Development to 0, Donations to 1. */
internal fun contributePaneForTab(tab: FloraContributeTab): FloraContributePane = when (tab) {
    FloraContributeTab.Development -> contributeDevelopmentPane
    FloraContributeTab.Donations -> contributeDonationsPane
}

/** Declared boxes of `design/layout/mobile/contribute.json`, in fine cells. */
internal object FloraShellContributeGrid {
    const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
    const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
    const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

    const val TABS_TOP = 18
    const val TABS_HEIGHT = 7
    const val TABS_GAP = TABS_TOP - CONTENT_TOP

    const val LEAD_TOP = 30
    const val LEAD_HEIGHT = 11
    const val LEAD_GAP = LEAD_TOP - (TABS_TOP + TABS_HEIGHT)

    const val NOTE_TOP = 47
    const val NOTE_HEIGHT = 11
    const val NOTE_GAP = NOTE_TOP - (LEAD_TOP + LEAD_HEIGHT)

    const val ACTION_TOP = 64
    const val ACTION_HEIGHT = 9
    const val ACTION_GAP = ACTION_TOP - (NOTE_TOP + NOTE_HEIGHT)
}

/** Box ids of `design/layout/mobile/contribute.json` exposed as Compose test tags. */
internal object FloraShellContributeTags {
    const val TABS = "tabs"
    const val LEAD = "lead"
    const val NOTE = "note"
    const val ACTION = "action"
}

private val ContributeHorizontalPadding = 15.dp
private val ContributeBodyLine = 22.sp
private val ContributeActionRadius = 12.dp
private val ContributeActionGap = 10.dp
private val ContributeActionIconSize = 20.dp
private val ContributeActionLabelLine = 20.sp

/**
 * Debug `contribute` surface (source: `apps/mobile/app/(tabs)/contribute.tsx`).
 *
 * The source surface header (`Помощь проекту`, menu, no search) lives in the
 * chrome host; the screen renders the two-tab chip strip and the selected pane
 * copy, action pill and icon. Both tabs share the box geometry declared in
 * `design/layout/mobile/contribute.json`: every box spans the full frame width
 * and carries 15 dp horizontal padding inside its test tag, which is exposed to
 * UIAutomator as the resource id. The action opens its source link through
 * `Linking.openURL` in the reference; the shell has no data plane, so the pill
 * is inert and the pager is residual.
 */
@Composable
internal fun ContributeScreen(modifier: Modifier) {
    val boxes = FloraShellContributeGrid
    var selectedIndex by rememberSaveable { mutableIntStateOf(0) }
    val selected = FloraContributeTab.entries[selectedIndex]
    val pane = contributePaneForTab(selected)

    Column(modifier = modifier) {
        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.TABS_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.TABS_HEIGHT))
                .testTag(FloraShellContributeTags.TABS)
                .padding(horizontal = ContributeHorizontalPadding),
        ) {
            FloraChipStrip(
                chips = FloraContributeTab.entries.map { stringResource(it.labelRes) },
                selectedIndex = selectedIndex,
                onSelect = { selectedIndex = it },
            )
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.LEAD_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.LEAD_HEIGHT))
                .testTag(FloraShellContributeTags.LEAD)
                .padding(horizontal = ContributeHorizontalPadding),
            contentAlignment = Alignment.TopStart,
        ) {
            ContributeBodyText(pane.leadRes)
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.NOTE_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.NOTE_HEIGHT))
                .testTag(FloraShellContributeTags.NOTE)
                .padding(horizontal = ContributeHorizontalPadding),
            contentAlignment = Alignment.TopStart,
        ) {
            ContributeBodyText(pane.noteRes)
        }

        Spacer(modifier = Modifier.height(FloraShellGrid.cells(boxes.ACTION_GAP)))

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .height(FloraShellGrid.cells(boxes.ACTION_HEIGHT))
                .testTag(FloraShellContributeTags.ACTION)
                .padding(horizontal = ContributeHorizontalPadding),
        ) {
            ContributeActionPill(pane)
        }
    }
}

/** Source `styles.description`: 15/300/0.45, line 22, `gray`. */
@Composable
private fun ContributeBodyText(textRes: Int) {
    Text(
        text = stringResource(textRes),
        color = FloraChrome.Colors.Gray,
        fontSize = FloraChrome.Type.BODY_SP.sp,
        fontWeight = FontWeight.Light,
        letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
        lineHeight = ContributeBodyLine,
    )
}

/** Source `styles.primaryBtn`: accent pill, 20 dp `bg` glyph and `bg` label, press 0.72. */
@Composable
private fun ContributeActionPill(pane: FloraContributePane) {
    val interactionSource = remember { MutableInteractionSource() }
    val pressed by interactionSource.collectIsPressedAsState()
    val actionDescription = stringResource(pane.actionDescriptionRes)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = FloraShellGrid.cells(FloraShellContributeGrid.ACTION_HEIGHT))
            .clip(RoundedCornerShape(ContributeActionRadius))
            .background(FloraChrome.Colors.WhiteTemplate)
            .graphicsLayer {
                alpha = if (pressed) FloraChrome.Motion.PRESSED_ALPHA else 1f
            }
            .clickable(
                interactionSource = interactionSource,
                indication = null,
                role = Role.Button,
                onClick = {},
            )
            .semantics { contentDescription = actionDescription }
            .padding(horizontal = ContributeHorizontalPadding),
        horizontalArrangement = Arrangement.spacedBy(
            ContributeActionGap,
            Alignment.CenterHorizontally,
        ),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = contributeActionIcon(pane.actionIcon),
            contentDescription = null,
            modifier = Modifier.size(ContributeActionIconSize),
            tint = FloraChrome.Colors.Bg,
        )
        Text(
            text = stringResource(pane.actionRes),
            color = FloraChrome.Colors.Bg,
            fontSize = FloraChrome.Type.BODY_SP.sp,
            fontWeight = FontWeight.Normal,
            letterSpacing = FloraChrome.Type.BODY_TRACKING_SP.sp,
            lineHeight = ContributeActionLabelLine,
        )
    }
}

private fun contributeActionIcon(icon: FloraContributeActionIcon): ImageVector = when (icon) {
    FloraContributeActionIcon.GitHub -> FloraContributeIcons.GitHub
    FloraContributeActionIcon.Heart -> FloraChromeIcons.Heart
}
