package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.shell.auth.ShellFieldError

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
}
