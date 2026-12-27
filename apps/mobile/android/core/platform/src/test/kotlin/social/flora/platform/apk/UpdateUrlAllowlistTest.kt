package social.flora.platform.apk

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateUrlAllowlistTest {
    @Test
    fun `allows channel manifest catalog and versioned apk urls`() {
        assertTrue(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora.social-android-update.json"))
        assertTrue(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/releases.json"))
        assertTrue(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertTrue(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v0.16.0-alpha.apk"))
        assertTrue(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora.social-v0.16.0-android.apk"))
        assertTrue(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora.social-v0.16.0-android-abcdef12.apk"))
    }

    @Test
    fun `is case insensitive for host and path`() {
        assertTrue(UpdateUrlAllowlist.isAllowed("HTTPS://SOCIAL.FLORA-S.NET/APK/FLORA-V1.2.3.APK"))
        assertTrue(UpdateUrlAllowlist.isAllowed("https://Social.Flora-S.net/apk/Flora.Social-Android-Update.JSON"))
    }

    @Test
    fun `rejects non https foreign host credentials port query and fragment`() {
        assertFalse(UpdateUrlAllowlist.isAllowed("http://social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://evil.example/apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://cdn.social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://user:pass@social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net:8443/apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v1.2.3.apk?x=1"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v1.2.3.apk#frag"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora.social-android-update.json?cache=0"))
    }

    @Test
    fun `rejects paths outside the channel allowlist`() {
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/other.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v1.2.3.zip"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/sub/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/../apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora.social-v1.2.3-android-xyz.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora-v1.2.3.apk/"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/download"))
    }

    @Test
    fun `rejects malformed and blank urls`() {
        assertFalse(UpdateUrlAllowlist.isAllowed(""))
        assertFalse(UpdateUrlAllowlist.isAllowed("   "))
        assertFalse(UpdateUrlAllowlist.isAllowed("not a url"))
        assertFalse(UpdateUrlAllowlist.isAllowed("social.flora-s.net/apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("file:///apk/flora-v1.2.3.apk"))
        assertFalse(UpdateUrlAllowlist.isAllowed("https://social.flora-s.net/apk/flora v1.2.3.apk"))
    }

    @Test
    fun `trims surrounding whitespace`() {
        assertTrue(UpdateUrlAllowlist.isAllowed("  https://social.flora-s.net/apk/flora-v1.2.3.apk  \n"))
        assertFalse(UpdateUrlAllowlist.isAllowed("\nhttp://social.flora-s.net/apk/flora-v1.2.3.apk "))
    }

    @Test
    fun `redirect targets must stay on the canonical https channel`() {
        val current = "https://social.flora-s.net/apk/flora.social-android-update.json"
        assertEquals(
            "https://social.flora-s.net/apk/releases.json",
            UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net/apk/releases.json"),
        )
        assertEquals(
            "https://social.flora-s.net/apk/flora-v1.2.3.apk?v=1",
            UpdateUrlAllowlist.resolveAllowedRedirect(current, "/apk/flora-v1.2.3.apk?v=1"),
        )
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, null))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, ""))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "http://social.flora-s.net/apk/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://evil.example/apk/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "//evil.example/apk/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net:8443/apk/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://user@social.flora-s.net/apk/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net/other/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net/apk/../admin/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net/apk/%2e%2e/admin/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "/apk/../admin/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "/apk/..%2fadmin/releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net/apk/./releases.json"))
        assertNull(UpdateUrlAllowlist.resolveAllowedRedirect(current, "https://social.flora-s.net/apk/releases.json#frag"))
        assertNull(
            UpdateUrlAllowlist.resolveAllowedRedirect(
                current,
                "https://social.flora-s.net/apk/releases.json?" + "a".repeat(600),
            ),
        )
    }
}
