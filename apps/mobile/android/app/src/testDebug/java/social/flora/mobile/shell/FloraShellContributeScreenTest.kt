package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `contribute` surface fixture and pure tab/pane mapping of
 * `apps/mobile/app/(tabs)/contribute.tsx`: the two source tabs in order, the
 * exact per-tab lead/note/action resources, the action pill icon/description
 * mapping, the inert source links and the box test tags.
 */
class FloraShellContributeScreenTest {

    @Test
    fun `contribute extra maps to the contribute screen`() {
        assertEquals(
            FloraShellScreen.Contribute,
            floraShellScreenFromExtra("contribute"),
        )
    }

    @Test
    fun `contribute extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Contribute"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("contributes"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("contribute-tab"))
        assertEquals(FloraShellScreen.Communities, floraShellScreenFromExtra("communities"))
    }

    @Test
    fun `contribute tabs keep the source order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_contribute_tab_development,
                R.string.flora_shell_contribute_tab_donations,
            ),
            FloraContributeTab.entries.map { it.labelRes },
        )
    }

    @Test
    fun `development pane keeps the source strings icon and description`() {
        assertEquals(
            FloraContributePane(
                leadRes = R.string.flora_shell_contribute_development_lead,
                noteRes = R.string.flora_shell_contribute_development_note,
                actionRes = R.string.flora_shell_contribute_development_action,
                actionDescriptionRes =
                    R.string.flora_shell_contribute_development_action_description,
                actionIcon = FloraContributeActionIcon.GitHub,
            ),
            contributePaneForTab(FloraContributeTab.Development),
        )
    }

    @Test
    fun `donations pane keeps the source strings icon and description`() {
        assertEquals(
            FloraContributePane(
                leadRes = R.string.flora_shell_contribute_donations_lead,
                noteRes = R.string.flora_shell_contribute_donations_note,
                actionRes = R.string.flora_shell_contribute_donations_action,
                actionDescriptionRes = R.string.flora_shell_contribute_donations_action,
                actionIcon = FloraContributeActionIcon.Heart,
            ),
            contributePaneForTab(FloraContributeTab.Donations),
        )
    }

    @Test
    fun `every tab resolves to its own pane resource set`() {
        val panes = FloraContributeTab.entries.map(::contributePaneForTab)

        assertEquals(2, panes.size)
        assertEquals(2, panes.map { it.leadRes }.distinct().size)
        assertEquals(2, panes.map { it.noteRes }.distinct().size)
        assertEquals(2, panes.map { it.actionRes }.distinct().size)
        assertEquals(2, panes.map { it.actionIcon }.distinct().size)
        assertTrue(panes.all { it.actionRes != 0 && it.actionDescriptionRes != 0 })
    }

    @Test
    fun `contribute source links stay declared and pane actions stay inert`() {
        assertEquals("https://github.com/effka11/Flora.Ecosystem", FLORA_CONTRIBUTE_GITHUB_URL)
        assertEquals("https://boosty.to/flora_studio/donate", FLORA_CONTRIBUTE_BOOSTY_URL)
        assertEquals(
            listOf(FloraContributeActionIcon.GitHub, FloraContributeActionIcon.Heart),
            FloraContributeTab.entries.map { contributePaneForTab(it).actionIcon },
        )
    }

    @Test
    fun `contribute boxes carry their layout ids as test tags`() {
        assertEquals("tabs", FloraShellContributeTags.TABS)
        assertEquals("lead", FloraShellContributeTags.LEAD)
        assertEquals("note", FloraShellContributeTags.NOTE)
        assertEquals("action", FloraShellContributeTags.ACTION)
    }
}
