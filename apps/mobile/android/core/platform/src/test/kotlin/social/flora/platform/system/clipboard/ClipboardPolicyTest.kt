package social.flora.platform.system.clipboard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ClipboardPolicyTest {
    @Test
    fun `prepare keeps the exact text and attaches kind label`() {
        val entry = ClipboardPolicy.prepare("  hello \n", ClipboardKind.POST)
        assertEquals("  hello \n", entry!!.text)
        assertEquals(ClipboardKind.POST.label, entry.label)
        assertFalse(entry.sensitive)
    }

    @Test
    fun `message kind is marked sensitive for android 13 clipboard previews`() {
        assertTrue(ClipboardPolicy.shouldMarkSensitive(ClipboardKind.MESSAGE))
        assertFalse(ClipboardPolicy.shouldMarkSensitive(ClipboardKind.POST))
        assertFalse(ClipboardPolicy.shouldMarkSensitive(ClipboardKind.LINK))
        assertFalse(ClipboardPolicy.shouldMarkSensitive(ClipboardKind.TEXT))
        val entry = ClipboardPolicy.prepare("secret", ClipboardKind.MESSAGE)!!
        assertTrue(entry.sensitive)
        assertEquals(ClipboardPolicy.EXTRA_IS_SENSITIVE, "android.content.extra.IS_SENSITIVE")
    }

    @Test
    fun `blank and oversized texts are rejected`() {
        assertNull(ClipboardPolicy.prepare(null, ClipboardKind.TEXT))
        assertNull(ClipboardPolicy.prepare("", ClipboardKind.TEXT))
        assertNull(
            ClipboardPolicy.prepare("x".repeat(ClipboardPolicy.MAX_TEXT_LENGTH + 1), ClipboardKind.TEXT),
        )
        assertFalse(ClipboardPolicy.isCopyable(""))
        assertFalse(ClipboardPolicy.isCopyable(null))
        assertFalse(ClipboardPolicy.isCopyable("x".repeat(ClipboardPolicy.MAX_TEXT_LENGTH + 1)))
        assertTrue(ClipboardPolicy.isCopyable("x".repeat(ClipboardPolicy.MAX_TEXT_LENGTH)))
    }

    @Test
    fun `every kind has a distinct non-empty label`() {
        val labels = ClipboardKind.entries.map { it.label }
        assertTrue(labels.all { it.isNotBlank() })
        assertEquals(labels.size, labels.distinct().size)
    }

    @Test
    fun `prepare at max length succeeds and one more fails`() {
        val max = "a".repeat(ClipboardPolicy.MAX_TEXT_LENGTH)
        assertEquals(max, ClipboardPolicy.prepare(max, ClipboardKind.LINK)!!.text)
        assertNull(ClipboardPolicy.prepare(max + "a", ClipboardKind.LINK))
    }

    @Test
    fun `sensitive and empty clips are not readable`() {
        assertTrue(ClipboardPolicy.allowRead(hasText = true, sensitive = false))
        assertFalse(ClipboardPolicy.allowRead(hasText = true, sensitive = true))
        assertFalse(ClipboardPolicy.allowRead(hasText = false, sensitive = false))
        assertFalse(ClipboardPolicy.allowRead(hasText = false, sensitive = true))
    }
}
