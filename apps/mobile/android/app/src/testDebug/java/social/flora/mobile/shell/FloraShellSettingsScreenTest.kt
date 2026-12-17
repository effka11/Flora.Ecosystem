package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R

/**
 * Pins the `settings` hub start state, the source section list of
 * `apps/mobile/app/(tabs)/settings/index.tsx`, the account page fixture and
 * the pure header/dirty/save/discard helpers of `account_settings_tab.tsx`.
 */
class FloraShellSettingsScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_settings_empty_search to
            "Ничего не найдено. Измените запрос в поиске.",
    )

    @Test
    fun `settings extra maps to the settings screen`() {
        assertEquals(
            FloraShellScreen.Settings,
            floraShellScreenFromExtra("settings"),
        )
    }

    @Test
    fun `settings extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Settings"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("setting"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("settings/account"))
        assertEquals(
            FloraShellScreen.ProfileUsername,
            floraShellScreenFromExtra("profile_username"),
        )
        assertEquals(
            FloraShellScreen.Notifications,
            floraShellScreenFromExtra("notifications"),
        )
    }

    @Test
    fun `settings sections keep the source SETTINGS_SECTIONS order and labels`() {
        assertEquals(
            listOf(
                R.string.flora_shell_settings_account_label,
                R.string.flora_shell_settings_privacy_label,
                R.string.flora_shell_settings_security_label,
                R.string.flora_shell_settings_notifications_label,
                R.string.flora_shell_settings_updates_label,
                R.string.flora_shell_settings_feed_label,
                R.string.flora_shell_settings_customization_label,
            ),
            FloraSettingsSection.entries.map { it.labelRes },
        )
    }

    @Test
    fun `settings sections keep the source SETTINGS_SECTIONS descriptions`() {
        assertEquals(
            listOf(
                R.string.flora_shell_settings_account_description,
                R.string.flora_shell_settings_privacy_description,
                R.string.flora_shell_settings_security_description,
                R.string.flora_shell_settings_notifications_description,
                R.string.flora_shell_settings_updates_description,
                R.string.flora_shell_settings_feed_description,
                R.string.flora_shell_settings_customization_description,
            ),
            FloraSettingsSection.entries.map { it.descriptionRes },
        )
    }

    @Test
    fun `settings sections keep the source chip count`() {
        assertEquals(7, FloraSettingsSection.entries.size)
        assertEquals(
            FloraShellSettingsGrid.SECTION_COUNT,
            FloraSettingsSection.entries.size,
        )
    }

    @Test
    fun `settings boxes carry their layout ids as test tags`() {
        assertEquals("search", FloraShellSettingsTags.SEARCH)
        assertEquals("sections", FloraShellSettingsTags.SECTIONS)
    }

    @Test
    fun `settings account fixture starts clean and empty`() {
        val state = settingsInitialAccountState()

        assertEquals(settingsAccountInitialDraft, state.initial)
        assertEquals(settingsAccountInitialDraft, state.draft)
        assertEquals("", state.draft.displayName)
        assertEquals("", state.draft.username)
        assertFalse(state.dirty)
        assertFalse(state.saving)
    }

    @Test
    fun `editing account fields marks dirty and sanitizes username`() {
        val named = settingsEditDisplayName(settingsInitialAccountState(), "Аврора")
        assertEquals("Аврора", named.draft.displayName)
        assertTrue(named.dirty)
        assertFalse(named.saving)

        val username = settingsEditUsername(named, "@@Aurora")
        assertEquals("aurora", username.draft.username)
        assertTrue(username.dirty)

        val revertedName = settingsEditDisplayName(username, "")
        val reverted = settingsEditUsername(revertedName, "")
        assertEquals(settingsAccountInitialDraft, reverted.draft)
        assertFalse(reverted.dirty)
    }

    @Test
    fun `discard restores the initial account fixture and clears dirty`() {
        val edited = settingsEditUsername(settingsInitialAccountState(), "@mira")
        assertTrue(edited.dirty)

        val discarded = settingsDiscardAccount(edited)
        assertEquals(settingsAccountInitialDraft, discarded.draft)
        assertEquals(settingsAccountInitialDraft, discarded.initial)
        assertFalse(discarded.dirty)
        assertFalse(discarded.saving)
    }

    @Test
    fun `save request requires a dirty idle draft and raises busy`() {
        val clean = settingsInitialAccountState()
        assertEquals(clean, settingsRequestSave(clean))

        val dirty = settingsEditDisplayName(clean, "Лев")
        val saving = settingsRequestSave(dirty)
        assertEquals(dirty.draft, saving.draft)
        assertEquals(dirty.draft, saving.initial)
        assertFalse(saving.dirty)
        assertTrue(saving.saving)
        assertEquals(saving, settingsRequestSave(saving))

        val finished = settingsFinishSave(saving)
        assertFalse(finished.saving)
        assertFalse(finished.dirty)
        assertEquals(dirty.draft, finished.draft)
        assertEquals(dirty.draft, settingsDiscardAccount(finished).draft)
        assertTrue(settingsEditDisplayName(finished, "").dirty)
    }

    @Test
    fun `settings header actions enable only for dirty idle state`() {
        for (dirty in listOf(false, true)) {
            for (saving in listOf(false, true)) {
                val expected = dirty && !saving
                assertEquals(
                    "discard dirty=$dirty saving=$saving",
                    expected,
                    settingsHeaderDiscardEnabled(dirty, saving),
                )
                assertEquals(
                    "save dirty=$dirty saving=$saving",
                    expected,
                    settingsHeaderSaveEnabled(dirty, saving),
                )
            }
        }
        assertTrue(settingsHeaderSaveBusy(true))
        assertFalse(settingsHeaderSaveBusy(false))
    }

    @Test
    fun `settings empty search helper points at the source hint`() {
        val res = settingsEmptySearchMessageRes()
        assertEquals(R.string.flora_shell_settings_empty_search, res)
        assertEquals(
            "Ничего не найдено. Измените запрос в поиске.",
            fixtureTexts.getValue(res),
        )
    }

    @Test
    fun `settings files declare the frozen state and header contracts`() {
        val screenFile = File(
            "src/debug/java/social/flora/mobile/shell/FloraShellSettingsScreen.kt",
        )
        assertTrue("missing ${screenFile.absolutePath}", screenFile.isFile)
        val screenSource = screenFile.readText()
        assertTrue(screenSource.contains("@Stable"))
        assertTrue(screenSource.contains("internal class FloraSettingsScreenState"))
        assertTrue(screenSource.contains("var dirty: Boolean by mutableStateOf(false)"))
        assertTrue(screenSource.contains("var saving: Boolean by mutableStateOf(false)"))
        assertTrue(screenSource.contains("var onDiscard: (() -> Unit)? = null"))
        assertTrue(screenSource.contains("var onSave: (() -> Unit)? = null"))
        val screenSignature = Regex(
            """internal\s+fun\s+SettingsScreen\s*\(\s*""" +
                """modifier:\s*Modifier,\s*""" +
                """state:\s*FloraSettingsScreenState,?\s*\)""",
        ).find(screenSource)
        assertTrue(
            "SettingsScreen must keep (modifier: Modifier, state: FloraSettingsScreenState)",
            screenSignature != null,
        )

        val headerFile = File(
            "src/debug/java/social/flora/mobile/shell/chrome/FloraSettingsHeader.kt",
        )
        assertTrue("missing ${headerFile.absolutePath}", headerFile.isFile)
        val headerSource = headerFile.readText()
        assertTrue(headerSource.contains("package social.flora.mobile.shell.chrome"))
        val headerSignature = Regex(
            """internal\s+fun\s+FloraSettingsHeader\s*\(\s*""" +
                """state:\s*FloraSettingsScreenState,\s*""" +
                """onMenu:\s*\(\)\s*->\s*Unit,\s*""" +
                """modifier:\s*Modifier\s*=\s*Modifier,?\s*\)""",
        ).find(headerSource)
        assertTrue(
            "FloraSettingsHeader must keep (state, onMenu, modifier = Modifier)",
            headerSignature != null,
        )
        for (helper in listOf(
            "settingsHeaderDiscardEnabled(",
            "settingsHeaderSaveEnabled(",
            "settingsHeaderSaveBusy(",
        )) {
            assertTrue(
                "FloraSettingsHeader must use $helper",
                headerSource.contains(helper),
            )
        }
    }
}
