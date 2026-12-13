package social.flora.mobile.shell.auth

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShellProfileValidationTest {

    @Test
    fun `empty name is required`() {
        val validation = validateProfile(displayName = "", username = "flora_user")

        assertEquals(ShellProfileError.NameRequired, validation.error)
        assertEquals("flora_user", validation.normalizedUsername)
        assertFalse(validation.isValid)
    }

    @Test
    fun `blank name is required after trimming`() {
        val validation = validateProfile(displayName = "   ", username = "flora_user")

        assertEquals(ShellProfileError.NameRequired, validation.error)
    }

    @Test
    fun `empty username is required`() {
        val validation = validateProfile(displayName = "Egor", username = "")

        assertEquals(ShellProfileError.UsernameRequired, validation.error)
        assertEquals("Egor", validation.normalizedName)
    }

    @Test
    fun `blank username is required after trimming`() {
        val validation = validateProfile(displayName = "Egor", username = "   ")

        assertEquals(ShellProfileError.UsernameRequired, validation.error)
    }

    @Test
    fun `username of only at signs is required`() {
        val validation = validateProfile(displayName = "Egor", username = "@@@")

        assertEquals(ShellProfileError.UsernameRequired, validation.error)
    }

    @Test
    fun `username shorter than three characters is invalid`() {
        val validation = validateProfile(displayName = "Egor", username = "ab")

        assertEquals(ShellProfileError.UsernameInvalid, validation.error)
    }

    @Test
    fun `username longer than fifty characters is invalid`() {
        val validation = validateProfile(displayName = "Egor", username = "a".repeat(51))

        assertEquals(ShellProfileError.UsernameInvalid, validation.error)
    }

    @Test
    fun `three characters are enough`() {
        val validation = validateProfile(displayName = "Egor", username = "abc")

        assertNull(validation.error)
        assertTrue(validation.isValid)
    }

    @Test
    fun `fifty characters are still allowed`() {
        val username = "a".repeat(50)
        val validation = validateProfile(displayName = "Egor", username = username)

        assertNull(validation.error)
        assertEquals(username, validation.normalizedUsername)
    }

    @Test
    fun `username rejects characters outside lowercase latin digits and underscore`() {
        for (username in listOf("flora-user", "flora.user", "flora user", "флора")) {
            val validation = validateProfile(displayName = "Egor", username = username)

            assertEquals(
                "username \"$username\" must be invalid",
                ShellProfileError.UsernameInvalid,
                validation.error,
            )
        }
    }

    @Test
    fun `username is stripped of leading at signs and lowercased`() {
        val validation = validateProfile(displayName = "Egor", username = "@@Flora_User")

        assertNull(validation.error)
        assertEquals("flora_user", validation.normalizedUsername)
    }

    @Test
    fun `name is trimmed and username is trimmed before normalization`() {
        val validation = validateProfile(
            displayName = "  Egor Flora  ",
            username = "  @@Flora_User  ",
        )

        assertNull(validation.error)
        assertEquals("Egor Flora", validation.normalizedName)
        assertEquals("flora_user", validation.normalizedUsername)
    }

    @Test
    fun `name check runs before the username check`() {
        val validation = validateProfile(displayName = "", username = "")

        assertEquals(ShellProfileError.NameRequired, validation.error)
    }

    @Test
    fun `submitting a valid profile reports the generic save failure`() {
        val validation = validateProfile(displayName = "Egor", username = "flora_user")

        assertEquals(ShellProfileError.SaveFailed, profileSubmitError(validation))
    }

    @Test
    fun `submitting an invalid profile keeps its validation error`() {
        val validation = validateProfile(displayName = "", username = "flora_user")

        assertEquals(ShellProfileError.NameRequired, profileSubmitError(validation))
    }
}
