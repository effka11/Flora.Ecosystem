package social.flora.platform.apk

import org.junit.Assert.assertFalse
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
}
