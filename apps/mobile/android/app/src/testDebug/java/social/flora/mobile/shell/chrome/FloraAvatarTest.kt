package social.flora.mobile.shell.chrome

import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * `floraAvatarInitials` mirrors `profileInitials` of
 * `@flora/client-core/display` as used by `components/flora_avatar.tsx`:
 * the first letters of up to two words, upper-cased; blank input becomes `?`.
 */
class FloraAvatarTest {

    @Test
    fun `two words give two initials`() {
        assertEquals("EF", floraAvatarInitials("Egor Flora"))
        assertEquals("AB", floraAvatarInitials("Alice Bob Carol"))
    }

    @Test
    fun `single word gives one initial`() {
        assertEquals("E", floraAvatarInitials("Egor"))
    }

    @Test
    fun `blank input falls back to the question mark`() {
        assertEquals("?", floraAvatarInitials(""))
        assertEquals("?", floraAvatarInitials("   "))
    }

    @Test
    fun `extra whitespace is ignored`() {
        assertEquals("AB", floraAvatarInitials("  Alice   Bob  "))
    }

    @Test
    fun `cyrillic names keep their upper case`() {
        assertEquals("ЕФ", floraAvatarInitials("егор флора"))
        assertEquals("П", floraAvatarInitials("профиль"))
    }
}
