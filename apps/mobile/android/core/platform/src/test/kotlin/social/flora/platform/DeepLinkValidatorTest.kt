package social.flora.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeepLinkValidatorTest {
    private val conversationUuid = "01900000-0000-7000-8000-0000000000aa"

    @Test
    fun `allowed targets match the RN allowlist`() {
        assertEquals(DeepLinkTarget.Messages, DeepLinkValidator.validate("flora://messages"))
        assertEquals(
            DeepLinkTarget.MessagesThread(conversationUuid),
            DeepLinkValidator.validate("flora://messages/${conversationUuid.uppercase()}"),
        )
        assertEquals(
            DeepLinkTarget.Notifications,
            DeepLinkValidator.validate("flora://notifications"),
        )
        assertEquals(listOf("flora", "flora-dev"), DeepLinkValidator.FLORA_DEEP_LINK_SCHEMES)
        assertEquals(
            DeepLinkTarget.MessagesThread(conversationUuid),
            DeepLinkValidator.validate("flora-dev://messages/$conversationUuid"),
        )
        assertEquals(
            DeepLinkTarget.MessagesThread(conversationUuid),
            DeepLinkValidator.validate("flora:///messages/$conversationUuid"),
        )
    }

    @Test
    fun `foreign schemes and non-lowercase schemes are rejected`() {
        assertNull(DeepLinkValidator.validate("https://flora.social/messages/$conversationUuid"))
        assertNull(DeepLinkValidator.validate("evil://messages/$conversationUuid"))
        assertNull(DeepLinkValidator.validate("flora:/messages/$conversationUuid"))
        assertNull(DeepLinkValidator.validate("Flora://messages"))
        assertNull(DeepLinkValidator.validate("FLORA://notifications"))
    }

    @Test
    fun `host userinfo and port injection are rejected`() {
        assertNull(DeepLinkValidator.validate("flora://evil.example/messages"))
        assertNull(DeepLinkValidator.validate("flora://messages.evil/$conversationUuid"))
        assertNull(DeepLinkValidator.validate("flora://user@messages/$conversationUuid"))
        assertNull(DeepLinkValidator.validate("flora://messages:8080/$conversationUuid"))
        assertNull(DeepLinkValidator.validate("flora://user:pass@notifications"))
    }

    @Test
    fun `path traversal encoding and noise are rejected`() {
        assertNull(DeepLinkValidator.validate("flora://messages/../notifications"))
        assertNull(DeepLinkValidator.validate("flora://messages/./notifications"))
        assertNull(DeepLinkValidator.validate("flora://messages/%2e%2e/notifications"))
        assertNull(DeepLinkValidator.validate("flora://messages%2F$conversationUuid"))
        assertNull(DeepLinkValidator.validate("flora://messages/${conversationUuid}%2Fextra"))
        assertNull(DeepLinkValidator.validate("flora://messages/${conversationUuid}%5C.."))
        assertNull(DeepLinkValidator.validate("flora://messages/$conversationUuid?senderUserUuid=x"))
        assertNull(DeepLinkValidator.validate("flora://messages/$conversationUuid#section"))
        assertNull(DeepLinkValidator.validate("flora://notifications?tab=all"))
        assertNull(DeepLinkValidator.validate("flora://messages\\notifications"))
        assertNull(DeepLinkValidator.validate("flora://messages/$conversationUuid/extra"))
        assertNull(DeepLinkValidator.validate("flora://messages/"))
        assertNull(DeepLinkValidator.validate("flora://notifications/"))
        assertNull(DeepLinkValidator.validate("flora://profile"))
        assertNull(DeepLinkValidator.validate("flora://notifications/$conversationUuid"))
    }

    @Test
    fun `overlong empty and malformed input is rejected`() {
        assertNull(DeepLinkValidator.validate("flora://messages/${"a".repeat(513)}"))
        assertNull(DeepLinkValidator.validate("flora://messages/not-a-uuid"))
        assertNull(DeepLinkValidator.validate("flora://messages/01900000-0000-7000"))
        assertNull(DeepLinkValidator.validate(""))
        assertNull(DeepLinkValidator.validate("not a url"))
        assertNull(DeepLinkValidator.validate(null))
        assertNull(DeepLinkValidator.normalizeUuid("not-a-uuid"))
        assertEquals(conversationUuid, DeepLinkValidator.normalizeUuid(conversationUuid.uppercase()))
    }

    @Test
    fun `external store and download urls are allowlisted`() {
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://play.google.com/store/apps/details?id=social.flora.mobile",
            ),
        )
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://play.google.com/store/apps/details?id=social.flora.mobile.dev",
            ),
        )
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl("https://apps.apple.com/app/id123456789"),
        )
        assertTrue(DeepLinkValidator.isAllowedExternalUrl("https://flora.social"))
        assertTrue(DeepLinkValidator.isAllowedExternalUrl("https://flora.social/"))
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl("https://social.flora-s.net/download"),
        )
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl("https://social.flora-s.net/apk/releases.json"),
        )
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://social.flora-s.net/apk/flora.social-android-update.json",
            ),
        )
        assertTrue(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://social.flora-s.net/apk/flora-v0.7.0-alpha.apk",
            ),
        )
        assertTrue(DeepLinkValidator.isAllowedExternalUrl("https://gov.flora-s.net"))
    }

    @Test
    fun `external allowlist rejects foreign hosts schemes and injections`() {
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("http://flora.social"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("https://evil.example/download"))
        assertFalse(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://play.google.com/store/apps/details?id=evil.package",
            ),
        )
        assertFalse(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://play.google.com/store/apps/details?id=social.flora.mobile&extra=1",
            ),
        )
        assertFalse(
            DeepLinkValidator.isAllowedExternalUrl("https://apps.apple.com.evil/app/id1"),
        )
        assertFalse(
            DeepLinkValidator.isAllowedExternalUrl(
                "https://social.flora-s.net/apk/flora-v../evil.apk",
            ),
        )
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("https://social.flora-s.net/apk/x"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("https://user@flora.social"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("https://flora.social:8080"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("https://flora.social/#frag"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("javascript:alert(1)"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl("https://flora.social/\n"))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl(""))
        assertFalse(DeepLinkValidator.isAllowedExternalUrl(null))
    }
}
