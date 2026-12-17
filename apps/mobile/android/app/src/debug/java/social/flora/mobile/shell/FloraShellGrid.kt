package social.flora.mobile.shell

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import social.flora.tokens.FloraDesignTokens

/**
 * Client trellis geometry of the debug shell (ADR-28, `documents/design/client_trellis.md`).
 *
 * The fine-cell step is taken from the generated tokens, so the cell-to-dp multiplication exists
 * once. Cell constants mirror `design/layout/mobile/login.json`,
 * `not_found.json`, `upgrade_required.json`, `contribute.json` and
 * `complete_profile.json`; conformance measures these boxes frame-relative in
 * dp at `k = FINE_DP`.
 */
internal object FloraShellGrid {
    /** Fine-cell step in dp for the mobile template at `s = 1`. */
    const val FINE_DP: Int = FloraDesignTokens.GRID_FINE_PX

    /** Shell top bar shared by every surface of the debug shell (17 cells on SM-S931B). */
    const val TOP_BAR_TOP = 0
    const val TOP_BAR_HEIGHT = 17
    const val CONTENT_TOP = TOP_BAR_TOP + TOP_BAR_HEIGHT

    /** Length of [count] fine cells. */
    fun cells(count: Int): Dp = (count * FINE_DP).dp

    /** Far edge of the cell range that starts at the frame origin and ends before [cell]. */
    fun edge(cell: Int): Dp = cells(cell)

    /** Extent of the inclusive cell range [near]..[far]: `far - near + 1` cells. */
    fun span(near: Int, far: Int): Dp {
        require(far >= near) { "far cell $far precedes near cell $near" }
        return cells(far - near + 1)
    }

    /** Declared boxes of `design/layout/mobile/login.json`, in fine cells. */
    object SignIn {
        const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
        const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
        const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

        const val FIELD_LEFT = 4
        const val FIELD_RIGHT_INSET = 4
        const val FIELD_HEIGHT = 9

        const val LOGO_TOP = 38
        const val LOGO_HEIGHT = 13
        const val LOGO_GAP = LOGO_TOP - CONTENT_TOP

        const val EMAIL_TOP = 54
        const val EMAIL_GAP = EMAIL_TOP - (LOGO_TOP + LOGO_HEIGHT)

        const val PASSWORD_TOP = 66
        const val PASSWORD_GAP = PASSWORD_TOP - (EMAIL_TOP + FIELD_HEIGHT)

        const val PRE_SUBMIT_TOP = PASSWORD_TOP + FIELD_HEIGHT
        const val SUBMIT_TOP = 82
        const val SUBMIT_HEIGHT = 10
        const val SUBMIT_GAP = SUBMIT_TOP - PRE_SUBMIT_TOP
        const val PRE_SUBMIT_HEIGHT = SUBMIT_GAP

        const val FOOTER_TOP = 96
        const val FOOTER_HEIGHT = 7
        const val FOOTER_GAP = FOOTER_TOP - (SUBMIT_TOP + SUBMIT_HEIGHT)

        const val ERROR_TOP = 130
        const val ERROR_HEIGHT = 12
        const val ERROR_GAP = ERROR_TOP - (FOOTER_TOP + FOOTER_HEIGHT)
    }

    /** Declared boxes of `design/layout/mobile/not_found.json`, in fine cells. */
    object NotFound {
        const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
        const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
        const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

        const val INSET_LEFT = 4
        const val INSET_RIGHT = 4

        const val TITLE_TOP = 68
        const val TITLE_HEIGHT = 6
        const val TITLE_GAP = TITLE_TOP - CONTENT_TOP

        const val LINK_TOP = 78
        const val LINK_HEIGHT = 10
        const val LINK_GAP = LINK_TOP - (TITLE_TOP + TITLE_HEIGHT)
    }

    /** Declared boxes of `design/layout/mobile/upgrade_required.json`, in fine cells. */
    object UpgradeRequired {
        const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
        const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
        const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

        const val INSET_LEFT = 5
        const val INSET_RIGHT = 5

        const val TITLE_TOP = 57
        const val TITLE_HEIGHT = 6
        const val TITLE_GAP = TITLE_TOP - CONTENT_TOP

        const val TEXT_TOP = 66
        const val TEXT_HEIGHT = 20
        const val TEXT_GAP = TEXT_TOP - (TITLE_TOP + TITLE_HEIGHT)

        const val LINK_TOP = 89
        const val LINK_HEIGHT = 10
        const val LINK_GAP = LINK_TOP - (TEXT_TOP + TEXT_HEIGHT)
    }

    /** Declared boxes of `design/layout/mobile/contribute.json`, in fine cells. */
    object Contribute {
        const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
        const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
        const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

        const val INSET_LEFT = 3
        const val INSET_RIGHT = 3

        const val TABS_TOP = 22
        const val TABS_HEIGHT = 12
        const val TABS_GAP = TABS_TOP - CONTENT_TOP

        const val LEAD_TOP = 40
        const val LEAD_HEIGHT = 20
        const val LEAD_GAP = LEAD_TOP - (TABS_TOP + TABS_HEIGHT)

        const val NOTE_TOP = 63
        const val NOTE_HEIGHT = 24
        const val NOTE_GAP = NOTE_TOP - (LEAD_TOP + LEAD_HEIGHT)

        const val ACTION_TOP = 93
        const val ACTION_HEIGHT = 12
        const val ACTION_GAP = ACTION_TOP - (NOTE_TOP + NOTE_HEIGHT)
    }

    /** Declared boxes of `design/layout/mobile/complete_profile.json`, in fine cells. */
    object CompleteProfile {
        const val TOP_BAR_TOP = FloraShellGrid.TOP_BAR_TOP
        const val TOP_BAR_HEIGHT = FloraShellGrid.TOP_BAR_HEIGHT
        const val CONTENT_TOP = FloraShellGrid.CONTENT_TOP

        const val INSET_LEFT = 4
        const val INSET_RIGHT = 4

        const val LOGO_TOP = 38
        const val LOGO_HEIGHT = 13
        const val LOGO_GAP = LOGO_TOP - CONTENT_TOP

        const val FIELD_HEIGHT = 9

        const val NAME_TOP = 54
        const val NAME_GAP = NAME_TOP - (LOGO_TOP + LOGO_HEIGHT)

        const val USERNAME_TOP = 66
        const val USERNAME_GAP = USERNAME_TOP - (NAME_TOP + FIELD_HEIGHT)

        const val SUBMIT_TOP = 82
        const val SUBMIT_HEIGHT = 10
        const val SUBMIT_GAP = SUBMIT_TOP - (USERNAME_TOP + FIELD_HEIGHT)

        const val BACK_TOP = 96
        const val BACK_HEIGHT = 8
        const val BACK_GAP = BACK_TOP - (SUBMIT_TOP + SUBMIT_HEIGHT)

        const val ERROR_TOP = 130
        const val ERROR_HEIGHT = 12
        const val ERROR_GAP = ERROR_TOP - (BACK_TOP + BACK_HEIGHT)
    }
}
