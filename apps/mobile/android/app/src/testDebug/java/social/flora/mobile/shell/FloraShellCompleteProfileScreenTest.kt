package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellProfileError
import social.flora.mobile.shell.auth.normalizeProfileUsername
import social.flora.mobile.shell.auth.profileSubmitError
import social.flora.mobile.shell.auth.validateProfile
import social.flora.mobile.shell.chrome.FLORA_AUTH_LOGO_TEXT
import social.flora.mobile.shell.chrome.FloraAuthFieldIcon
import social.flora.mobile.shell.chrome.FloraAuthIcons
import social.flora.mobile.shell.chrome.floraAuthFieldIcon

/**
 * Pins the `complete_profile` surface start state and its pure contracts:
 * the debug extra, the frozen auth-chrome reuse of the screen, the shared
 * logo constant, the field glyph mapping, the back-link target, the error
 * resource mapping and the username normalization of
 * `apps/mobile/app/(auth)/complete-profile.tsx`.
 */
class FloraShellCompleteProfileScreenTest {

    private val screenFile = File(
        "src/debug/java/social/flora/mobile/shell/FloraShellCompleteProfileScreen.kt",
    )

    @Test
    fun `complete profile extra maps to the complete profile screen`() {
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
    }

    @Test
    fun `complete profile extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Complete_Profile"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("complete-profile"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("completeprofiles"))
        assertEquals(FloraShellScreen.SignIn, floraShellScreenFromExtra("signin"))
        assertEquals(FloraShellScreen.Register, floraShellScreenFromExtra("register"))
        assertEquals(FloraShellScreen.Profile, floraShellScreenFromExtra("profile"))
    }

    @Test
    fun `complete profile back link target is the sign in screen`() {
        assertEquals(FloraShellScreen.SignIn, COMPLETE_PROFILE_BACK_TARGET)
    }

    @Test
    fun `complete profile logo keeps the source text`() {
        assertEquals("FLORA ID", FLORA_AUTH_LOGO_TEXT)
    }

    @Test
    fun `complete profile fields map to the user and at glyphs`() {
        assertEquals(FloraAuthIcons.User, floraAuthFieldIcon(FloraAuthFieldIcon.User))
        assertEquals(FloraAuthIcons.At, floraAuthFieldIcon(FloraAuthFieldIcon.At))
        assertNotEquals(
            floraAuthFieldIcon(FloraAuthFieldIcon.User),
            floraAuthFieldIcon(FloraAuthFieldIcon.At),
        )
    }

    @Test
    fun `complete profile error mapping covers every ShellProfileError case`() {
        val expected = mapOf(
            ShellProfileError.NameRequired to
                R.string.flora_shell_complete_profile_error_name_required,
            ShellProfileError.UsernameRequired to
                R.string.flora_shell_complete_profile_error_username_required,
            ShellProfileError.UsernameInvalid to
                R.string.flora_shell_complete_profile_error_username_invalid,
            ShellProfileError.SaveFailed to R.string.flora_shell_complete_profile_error_save,
        )

        assertEquals(ShellProfileError.entries.toSet(), expected.keys)
        for ((error, res) in expected) {
            assertEquals(res, profileErrorMessageRes(error))
            assertTrue("${error.name} maps to a missing resource", res != 0)
        }
        assertEquals(4, expected.values.toSet().size)
    }

    @Test
    fun `complete profile submit keeps validation order and save fallback`() {
        val cases = listOf(
            validateProfile(displayName = "", username = "") to ShellProfileError.NameRequired,
            validateProfile(displayName = "Имя", username = "") to
                ShellProfileError.UsernameRequired,
            validateProfile(displayName = "Имя", username = "@ab") to
                ShellProfileError.UsernameInvalid,
            validateProfile(displayName = "Имя", username = "@@Flora_User") to
                ShellProfileError.SaveFailed,
        )

        for ((validation, expected) in cases) {
            val error = profileSubmitError(validation)
            assertEquals(expected, error)
            assertEquals(profileErrorMessageRes(expected), profileErrorMessageRes(error))
        }
    }

    @Test
    fun `complete profile username input strips leading at signs and lowercases`() {
        assertEquals("flora_user", normalizeProfileUsername("@@Flora_User"))
        assertEquals("nickname", normalizeProfileUsername("@NICKNAME"))
        assertEquals("user@flora", normalizeProfileUsername("user@flora"))
        assertEquals("", normalizeProfileUsername("@@@"))

        assertTrue(
            "the username field must normalize input with normalizeProfileUsername",
            Regex(
                """onValueChange\s*=\s*\{[^}]*normalizeProfileUsername\(""",
                RegexOption.DOT_MATCHES_ALL,
            ).containsMatchIn(screenSource()),
        )
    }

    @Test
    fun `complete profile screen keeps the frozen signature and auth chrome reuse`() {
        val source = screenSource()

        val signature = Regex(
            """internal\s+fun\s+CompleteProfileScreen\s*\(\s*""" +
                """modifier:\s*Modifier,\s*onBack:\s*\(\)\s*->\s*Unit\s*\)""",
        ).find(source)
        assertTrue("CompleteProfileScreen must keep (modifier, onBack)", signature != null)

        for (chrome in listOf(
            "FloraAuthLogo(",
            "FloraAuthField(",
            "FloraAuthSubmitButton(",
            "FloraAuthBackLink(",
            "FloraAuthErrorToast(",
        )) {
            assertTrue("the screen must reuse $chrome", source.contains(chrome))
        }
        assertFalse(
            "the screen must not use OutlinedTextField",
            source.contains("OutlinedTextField"),
        )
        assertFalse("the screen must not use TopAppBar", source.contains("TopAppBar"))
        assertFalse("the screen must not import Material 3", source.contains("material3"))
        assertFalse(
            "the screen must not duplicate the back link clickable",
            source.contains(".clickable"),
        )

        assertTrue(source.contains("FloraAuthFieldIcon.User"))
        assertTrue(source.contains("FloraAuthFieldIcon.At"))
        assertTrue(Regex("""whiteTheme\s*=\s*true""").containsMatchIn(source))
        assertTrue(source.contains("onClick = onBack"))
        assertTrue(source.contains("profileSubmitError(validateProfile("))
        assertTrue(source.contains("R.string.flora_shell_complete_profile_name_placeholder"))
        assertTrue(source.contains("R.string.flora_shell_complete_profile_username_placeholder"))
        assertTrue(source.contains("R.string.flora_shell_complete_profile_submit"))
        assertTrue(source.contains("R.string.flora_shell_complete_profile_back"))
        assertTrue(source.contains("testTag(FloraShellCompleteProfileTags.LOGO)"))
        assertTrue(source.contains("testTag(FloraShellCompleteProfileTags.NAME_FIELD)"))
        assertTrue(source.contains("testTag(FloraShellCompleteProfileTags.USERNAME_FIELD)"))
        assertTrue(source.contains("testTag(FloraShellCompleteProfileTags.SUBMIT)"))
        assertTrue(source.contains("testTag(FloraShellCompleteProfileTags.BACK_LINK)"))
        assertTrue(source.contains("testTag(FloraShellCompleteProfileTags.ERROR)"))
    }

    private fun screenSource(): String {
        assertTrue(
            "missing ${screenFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            screenFile.isFile,
        )
        return screenFile.readText()
    }
}
