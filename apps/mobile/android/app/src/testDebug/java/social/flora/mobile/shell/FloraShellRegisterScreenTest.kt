package social.flora.mobile.shell

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.auth.ShellFieldError
import social.flora.mobile.shell.chrome.FLORA_AUTH_LOGO_TEXT
import social.flora.mobile.shell.chrome.FloraAuthFieldIcon
import social.flora.mobile.shell.chrome.FloraAuthIcons
import social.flora.mobile.shell.chrome.FloraAuthSubmitSourceHeight
import social.flora.mobile.shell.chrome.floraAuthFieldIcon
import social.flora.mobile.shell.chrome.floraAuthIconSizeDp

/**
 * Pins the `register` surface start state and the pure form logic: the debug
 * extra, the shared credential validation, the source confirm-password check,
 * the honest unavailable submit outcome and the footer destination.
 */
class FloraShellRegisterScreenTest {

    @Test
    fun `register extra maps to the register screen`() {
        assertEquals(FloraShellScreen.Register, floraShellScreenFromExtra("register"))
    }

    @Test
    fun `register is not confused with the sign in extra`() {
        assertEquals(FloraShellScreen.SignIn, floraShellScreenFromExtra("signin"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Register"))
    }

    @Test
    fun `footer link opens the existing sign in screen`() {
        assertEquals(FloraShellScreen.SignIn, REGISTER_FOOTER_TARGET)
    }

    @Test
    fun `valid form has no field errors and matching passwords`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "secret",
            confirmPassword = "secret",
        )

        assertNull(validation.emailError)
        assertNull(validation.passwordError)
        assertFalse(validation.passwordMismatch)
        assertFalse(validation.hasErrors)
    }

    @Test
    fun `empty email is required`() {
        val validation = validateRegistration(
            email = "",
            password = "secret",
            confirmPassword = "secret",
        )

        assertEquals(ShellFieldError.EmailRequired, validation.emailError)
        assertTrue(validation.hasErrors)
    }

    @Test
    fun `blank email is required after trimming`() {
        val validation = validateRegistration(
            email = "   ",
            password = "secret",
            confirmPassword = "secret",
        )

        assertEquals(ShellFieldError.EmailRequired, validation.emailError)
    }

    @Test
    fun `email without at sign is invalid`() {
        val validation = validateRegistration(
            email = "user.example.com",
            password = "secret",
            confirmPassword = "secret",
        )

        assertEquals(ShellFieldError.EmailInvalid, validation.emailError)
    }

    @Test
    fun `empty password is required`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "",
            confirmPassword = "",
        )

        assertNull(validation.emailError)
        assertEquals(ShellFieldError.PasswordRequired, validation.passwordError)
        assertFalse(validation.passwordMismatch)
    }

    @Test
    fun `different passwords are a mismatch`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "secret",
            confirmPassword = "secret2",
        )

        assertFalse(validation.hasErrors)
        assertTrue(validation.passwordMismatch)
    }

    @Test
    fun `matching passwords are not a mismatch`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "secret",
            confirmPassword = "secret",
        )

        assertFalse(validation.passwordMismatch)
    }

    @Test
    fun `valid form submits into the honest unavailable state`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "secret",
            confirmPassword = "secret",
        )

        assertEquals(ShellRegisterError.Unavailable, registerSubmitError(validation))
    }

    @Test
    fun `password mismatch is reported instead of the unavailable state`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "secret",
            confirmPassword = "other",
        )

        assertEquals(ShellRegisterError.PasswordMismatch, registerSubmitError(validation))
    }

    @Test
    fun `field errors suppress the submit error`() {
        val validation = validateRegistration(
            email = "",
            password = "",
            confirmPassword = "",
        )

        assertEquals(ShellFieldError.EmailRequired, validation.emailError)
        assertEquals(ShellFieldError.PasswordRequired, validation.passwordError)
        assertNull(registerSubmitError(validation))
    }

    @Test
    fun `missing credentials keep the mismatch behind the field errors`() {
        val validation = validateRegistration(
            email = "user@example.com",
            password = "",
            confirmPassword = "secret",
        )

        assertTrue(validation.passwordMismatch)
        assertTrue(validation.hasErrors)
        assertNull(registerSubmitError(validation))
    }

    @Test
    fun `first field error follows the register form order`() {
        assertEquals(
            ShellFieldError.EmailRequired,
            registerFieldError(
                validateRegistration(email = "", password = "", confirmPassword = ""),
            ),
        )
        assertEquals(
            ShellFieldError.EmailInvalid,
            registerFieldError(
                validateRegistration(
                    email = "user.example.com",
                    password = "",
                    confirmPassword = "",
                ),
            ),
        )
        assertEquals(
            ShellFieldError.PasswordRequired,
            registerFieldError(
                validateRegistration(
                    email = "user@example.com",
                    password = "",
                    confirmPassword = "",
                ),
            ),
        )
        assertNull(
            registerFieldError(
                validateRegistration(
                    email = "user@example.com",
                    password = "secret",
                    confirmPassword = "secret",
                ),
            ),
        )
    }

    @Test
    fun `field and submit errors resolve to the register string keys`() {
        assertEquals(
            R.string.flora_shell_register_error_email_required,
            registerFieldErrorMessageRes(ShellFieldError.EmailRequired),
        )
        assertEquals(
            R.string.flora_shell_register_error_email_invalid,
            registerFieldErrorMessageRes(ShellFieldError.EmailInvalid),
        )
        assertEquals(
            R.string.flora_shell_register_error_password_required,
            registerFieldErrorMessageRes(ShellFieldError.PasswordRequired),
        )
        assertEquals(
            R.string.flora_shell_register_error_password_mismatch,
            registerErrorMessageRes(ShellRegisterError.PasswordMismatch),
        )
        assertEquals(
            R.string.flora_shell_register_error_unavailable,
            registerErrorMessageRes(ShellRegisterError.Unavailable),
        )
    }

    @Test
    fun `local field error wins over the submit result in the error toast`() {
        assertEquals(
            R.string.flora_shell_register_error_email_required,
            registerErrorRes(
                fieldError = ShellFieldError.EmailRequired,
                submitError = ShellRegisterError.Unavailable,
            ),
        )
        assertEquals(
            R.string.flora_shell_register_error_password_mismatch,
            registerErrorRes(
                fieldError = null,
                submitError = ShellRegisterError.PasswordMismatch,
            ),
        )
        assertNull(registerErrorRes(fieldError = null, submitError = null))
    }

    @Test
    fun `register fields reuse the source auth field icons`() {
        assertEquals(FloraAuthFieldIcon.Mail, REGISTER_EMAIL_ICON)
        assertEquals(FloraAuthFieldIcon.Lock, REGISTER_PASSWORD_ICON)
        assertEquals(FloraAuthFieldIcon.Lock, REGISTER_CONFIRM_PASSWORD_ICON)

        assertEquals(FloraAuthIcons.Mail, floraAuthFieldIcon(REGISTER_EMAIL_ICON))
        assertEquals(FloraAuthIcons.Lock, floraAuthFieldIcon(REGISTER_PASSWORD_ICON))
        assertEquals(FloraAuthIcons.Lock, floraAuthFieldIcon(REGISTER_CONFIRM_PASSWORD_ICON))
        assertEquals(18, floraAuthIconSizeDp(REGISTER_EMAIL_ICON))
        assertEquals(20, floraAuthIconSizeDp(REGISTER_PASSWORD_ICON))
        assertEquals(20, floraAuthIconSizeDp(REGISTER_CONFIRM_PASSWORD_ICON))
    }

    @Test
    fun `register reuses the shared auth logo and submit constants`() {
        assertEquals("FLORA ID", FLORA_AUTH_LOGO_TEXT)
        assertEquals(52.dp, FloraAuthSubmitSourceHeight)
        assertEquals(65.dp, FloraShellGrid.cells(FloraShellRegisterGrid.LOGO_HEIGHT))
        assertEquals(50.dp, FloraShellGrid.cells(FloraShellRegisterGrid.SUBMIT_HEIGHT))
    }
}
