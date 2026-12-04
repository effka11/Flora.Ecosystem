package social.flora.mobile.shell.auth

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShellValidationTest {

    @Test
    fun `empty email is required`() {
        val validation = validateCredentials(email = "", password = "secret")

        assertEquals(ShellFieldError.EmailRequired, validation.emailError)
        assertNull(validation.passwordError)
        assertTrue(validation.hasErrors)
    }

    @Test
    fun `blank email is required after trimming`() {
        val validation = validateCredentials(email = "   ", password = "secret")

        assertEquals(ShellFieldError.EmailRequired, validation.emailError)
    }

    @Test
    fun `email without at sign is invalid`() {
        val validation = validateCredentials(email = "user.example.com", password = "secret")

        assertEquals(ShellFieldError.EmailInvalid, validation.emailError)
    }

    @Test
    fun `email without domain dot is invalid`() {
        val validation = validateCredentials(email = "user@example", password = "secret")

        assertEquals(ShellFieldError.EmailInvalid, validation.emailError)
    }

    @Test
    fun `email with inner whitespace is invalid`() {
        val validation = validateCredentials(email = "user name@example.com", password = "secret")

        assertEquals(ShellFieldError.EmailInvalid, validation.emailError)
    }

    @Test
    fun `email with trailing dot is invalid`() {
        val validation = validateCredentials(email = "user@example.", password = "secret")

        assertEquals(ShellFieldError.EmailInvalid, validation.emailError)
    }

    @Test
    fun `empty password is required`() {
        val validation = validateCredentials(email = "user@example.com", password = "")

        assertNull(validation.emailError)
        assertEquals(ShellFieldError.PasswordRequired, validation.passwordError)
        assertTrue(validation.hasErrors)
    }

    @Test
    fun `both fields report an error at once`() {
        val validation = validateCredentials(email = "", password = "")

        assertEquals(ShellFieldError.EmailRequired, validation.emailError)
        assertEquals(ShellFieldError.PasswordRequired, validation.passwordError)
    }

    @Test
    fun `valid credentials have no errors`() {
        val validation = validateCredentials(email = "user@example.com", password = "secret")

        assertNull(validation.emailError)
        assertNull(validation.passwordError)
        assertFalse(validation.hasErrors)
    }

    @Test
    fun `surrounding whitespace is trimmed before validation`() {
        val validation = validateCredentials(email = "  user@example.com  ", password = "secret")

        assertNull(validation.emailError)
        assertFalse(validation.hasErrors)
    }
}
