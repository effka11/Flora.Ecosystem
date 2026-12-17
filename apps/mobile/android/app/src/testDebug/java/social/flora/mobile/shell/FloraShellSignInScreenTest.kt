package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellAuthFailure
import social.flora.mobile.shell.auth.ShellFieldError
import social.flora.mobile.shell.auth.validateCredentials
import social.flora.mobile.shell.chrome.FLORA_AUTH_LOGO_TEXT
import social.flora.mobile.shell.chrome.FloraAuthFieldIcon
import social.flora.mobile.shell.chrome.FloraAuthIcons
import social.flora.mobile.shell.chrome.FloraAuthSubmitSourceHeight
import social.flora.mobile.shell.chrome.floraAuthFieldIcon
import social.flora.mobile.shell.chrome.floraAuthFooterMutedAction
import social.flora.mobile.shell.chrome.floraAuthIconSizeDp

/**
 * Pins the `login` surface start state and the pure auth-chrome helpers: the
 * debug extra, the login box tags, the shared logo/field/submit constants and
 * the validation-to-error mapping of `components/auth/auth_flow.tsx`.
 */
class FloraShellSignInScreenTest {

    @Test
    fun `sign in extra maps to the sign in screen`() {
        assertEquals(FloraShellScreen.SignIn, floraShellScreenFromExtra("signin"))
    }

    @Test
    fun `sign in extra stays distinct from the other auth screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("SignIn"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("sign-in"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("login"))
        assertEquals(FloraShellScreen.Register, floraShellScreenFromExtra("register"))
        assertEquals(
            FloraShellScreen.CompleteProfile,
            floraShellScreenFromExtra("complete_profile"),
        )
    }

    @Test
    fun `sign in boxes carry their layout ids as test tags`() {
        assertEquals("logo", FloraShellSignInTags.LOGO)
        assertEquals("email_field", FloraShellSignInTags.EMAIL_FIELD)
        assertEquals("password_field", FloraShellSignInTags.PASSWORD_FIELD)
        assertEquals("submit_button", FloraShellSignInTags.SUBMIT_BUTTON)
        assertEquals("footer", FloraShellSignInTags.FOOTER)
        assertEquals("login_error", FloraShellSignInTags.LOGIN_ERROR)
    }

    @Test
    fun `logo keeps the source text and submit keeps the source height`() {
        assertEquals("FLORA ID", FLORA_AUTH_LOGO_TEXT)
        assertEquals(52.dp, FloraAuthSubmitSourceHeight)
        assertEquals(50.dp, FloraShellGrid.cells(FloraShellGrid.SignIn.SUBMIT_HEIGHT))
    }

    @Test
    fun `field icons map to the source glyphs with lock at 20 dp`() {
        assertEquals(FloraAuthIcons.Mail, floraAuthFieldIcon(FloraAuthFieldIcon.Mail))
        assertEquals(FloraAuthIcons.Lock, floraAuthFieldIcon(FloraAuthFieldIcon.Lock))
        assertEquals(FloraAuthIcons.User, floraAuthFieldIcon(FloraAuthFieldIcon.User))
        assertEquals(FloraAuthIcons.At, floraAuthFieldIcon(FloraAuthFieldIcon.At))

        assertEquals(20, floraAuthIconSizeDp(FloraAuthFieldIcon.Lock))
        assertEquals(18, floraAuthIconSizeDp(FloraAuthFieldIcon.Mail))
        assertEquals(18, floraAuthIconSizeDp(FloraAuthFieldIcon.User))
        assertEquals(18, floraAuthIconSizeDp(FloraAuthFieldIcon.At))
    }

    @Test
    fun `every auth glyph parses on the 24 viewport`() {
        val icons = listOf(
            FloraAuthIcons.Mail,
            FloraAuthIcons.Lock,
            FloraAuthIcons.User,
            FloraAuthIcons.At,
            FloraAuthIcons.Eye,
            FloraAuthIcons.EyeOff,
        )
        for (icon in icons) {
            assertTrue("${icon.name} has no size", icon.defaultWidth.value > 0f)
            assertEquals(24f, icon.viewportWidth)
            assertEquals(24f, icon.viewportHeight)
        }
    }

    @Test
    fun `first field error follows the source field order`() {
        assertEquals(
            ShellFieldError.EmailRequired,
            signInFieldError(validateCredentials(email = "", password = "")),
        )
        assertEquals(
            ShellFieldError.EmailRequired,
            signInFieldError(validateCredentials(email = "   ", password = "secret")),
        )
        assertEquals(
            ShellFieldError.EmailInvalid,
            signInFieldError(validateCredentials(email = "user.example.com", password = "")),
        )
        assertEquals(
            ShellFieldError.PasswordRequired,
            signInFieldError(validateCredentials(email = "user@example.com", password = "")),
        )
        assertNull(
            signInFieldError(validateCredentials(email = "user@example.com", password = "secret")),
        )
    }

    @Test
    fun `field and session errors resolve to the wave login strings`() {
        assertEquals(
            R.string.flora_shell_login_error_email_required,
            signInFieldErrorMessageRes(ShellFieldError.EmailRequired),
        )
        assertEquals(
            R.string.flora_shell_login_error_email_invalid,
            signInFieldErrorMessageRes(ShellFieldError.EmailInvalid),
        )
        assertEquals(
            R.string.flora_shell_login_error_password_required,
            signInFieldErrorMessageRes(ShellFieldError.PasswordRequired),
        )
        assertEquals(
            R.string.flora_shell_login_error_rejected,
            signInFailureMessageRes(ShellAuthFailure.Rejected),
        )
        assertEquals(
            R.string.flora_shell_login_error_unavailable,
            signInFailureMessageRes(ShellAuthFailure.Unavailable),
        )
    }

    @Test
    fun `local validation error wins over the session failure in the toast`() {
        assertEquals(
            R.string.flora_shell_login_error_email_required,
            signInErrorRes(
                localError = ShellFieldError.EmailRequired,
                failure = ShellAuthFailure.Unavailable,
            ),
        )
        assertEquals(
            R.string.flora_shell_login_error_rejected,
            signInErrorRes(localError = null, failure = ShellAuthFailure.Rejected),
        )
        assertNull(signInErrorRes(localError = null, failure = null))
    }

    @Test
    fun `footer muted link falls back to the accent action`() {
        val accent: () -> Unit = {}
        val muted: () -> Unit = {}
        assertSame(accent, floraAuthFooterMutedAction(onMutedClick = null, onAccentClick = accent))
        assertSame(muted, floraAuthFooterMutedAction(onMutedClick = muted, onAccentClick = accent))
    }
}
