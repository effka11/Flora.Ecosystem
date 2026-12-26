package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Test

class FloraDpopTest {
    @Test
    fun `sha256Base64Url matches known vectors without padding`() {
        assertEquals(
            "LPJNul-wow4m6DsqxbninhsWHlwfp0JecwQzYpOLmCQ",
            FloraDpop.sha256Base64Url("hello"),
        )
        assertEquals(
            "hrOQHuo3oE6FR82RIiX1SNLgqSB4iHaCzoMaQzBy-dE",
            FloraDpop.sha256Base64Url("access_token"),
        )
    }

    @Test
    fun `accessTokenHash is sha256 base64url of the token`() {
        assertEquals(
            "hrOQHuo3oE6FR82RIiX1SNLgqSB4iHaCzoMaQzBy-dE",
            FloraDpop.accessTokenHash("access_token"),
        )
        assertEquals(FloraDpop.sha256Base64Url("token"), FloraDpop.accessTokenHash("token"))
    }

    @Test
    fun `empty inputs are rejected with invalid input code`() {
        assertInvalidInput { FloraDpop.sha256Base64Url("") }
        assertInvalidInput { FloraDpop.accessTokenHash("") }
        assertInvalidInput { FloraDpop.sign("") }
    }

    @Test
    fun `keystore paths report unavailable on jvm`() {
        assertFalse(FloraDpop.isAvailable())
        assertFalse(FloraDpop.deleteKey())
        assertEquals(
            FloraDpop.ERROR_UNAVAILABLE,
            assertThrows(DpopException::class.java) { FloraDpop.ensureKey() }.code,
        )
        assertEquals(
            FloraDpop.ERROR_UNAVAILABLE,
            assertThrows(DpopException::class.java) { FloraDpop.sign("header.payload") }.code,
        )
    }

    private fun assertInvalidInput(block: () -> Unit) {
        val error = assertThrows(DpopException::class.java) { block() }
        assertEquals(FloraDpop.ERROR_INVALID_INPUT, error.code)
    }
}
