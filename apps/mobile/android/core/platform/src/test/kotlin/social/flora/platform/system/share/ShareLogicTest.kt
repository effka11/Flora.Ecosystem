package social.flora.platform.system.share

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShareLogicTest {
    private val postUuid = "01900000-0000-7000-8000-0000000000aa"

    @Test
    fun `post and profile links mirror the deep link allowlist`() {
        assertEquals("https://flora.social/post/$postUuid", ShareLogic.postLink(postUuid.uppercase()))
        assertNull(ShareLogic.postLink("not-a-uuid"))
        assertEquals("https://flora.social/profile/alice", ShareLogic.profileLink(" @Alice "))
        assertNull(ShareLogic.profileLink("ab"))
        assertNull(ShareLogic.profileLink("../alice"))
    }

    @Test
    fun `post payload carries author text and public link`() {
        val payload = ShareLogic.postPayload(postUuid, "  Hello\r\nworld  ", "@effka")
        assertNotNull(payload)
        assertEquals("@effka", payload!!.title)
        assertEquals("@effka\nHello\nworld\n\nhttps://flora.social/post/$postUuid", payload.text)

        val withoutAuthor = ShareLogic.postPayload(postUuid, "Hello", null)
        assertEquals("Hello\n\nhttps://flora.social/post/$postUuid", withoutAuthor!!.text)

        val linkOnly = ShareLogic.postPayload(postUuid, "   ", "")
        assertEquals("https://flora.social/post/$postUuid", linkOnly!!.text)
        assertNull(ShareLogic.postPayload("bad", "text"))
    }

    @Test
    fun `profile payload prefers display name with handle fallback`() {
        val named = ShareLogic.profilePayload("Alice", "Alice Floyd")
        assertEquals("Alice Floyd", named!!.title)
        assertEquals("Alice Floyd\nhttps://flora.social/profile/alice", named.text)

        val anonymous = ShareLogic.profilePayload("@alice", " ")
        assertEquals("@alice", anonymous!!.title)
        assertEquals("https://flora.social/profile/alice", anonymous.text)
        assertNull(ShareLogic.profilePayload("", "Alice"))
    }

    @Test
    fun `link payload accepts only allowed flora and external urls`() {
        val post = ShareLogic.linkPayload("https://flora.social/post/$postUuid", " Post ")
        assertEquals("Post\nhttps://flora.social/post/$postUuid", post!!.text)

        val site = ShareLogic.linkPayload("https://flora.social", null)
        assertEquals("https://flora.social", site!!.text)

        assertNull(ShareLogic.linkPayload("https://evil.example/phish", "x"))
        assertNull(ShareLogic.linkPayload("http://flora.social/post/$postUuid", null))
        assertNull(ShareLogic.linkPayload("", null))
        assertNull(ShareLogic.linkPayload("https://flora.social/" + "a".repeat(600), null))
    }

    @Test
    fun `text payload trims and rejects blank or oversized input`() {
        val payload = ShareLogic.textPayload("  hello  ", "Title\nwith break")
        assertEquals("Title with break", payload!!.title)
        assertEquals("hello", payload.text)
        assertNull(ShareLogic.textPayload("   ", "x"))
        assertNull(ShareLogic.textPayload("a".repeat(ShareLogic.MAX_TEXT_LENGTH + 1)))
    }

    @Test
    fun `intent spec chooses send for text and single file and multiplex for many files`() {
        val textSpec = ShareLogic.buildIntentSpec(SharePayload(text = "hi"))
        assertEquals(ShareAction.SEND, textSpec!!.action)
        assertEquals(ShareLogic.ACTION_SEND, textSpec.action.androidAction)
        assertEquals(ShareLogic.MIME_TEXT, textSpec.mimeType)
        assertEquals(emptyList<String>(), textSpec.streamUris)

        val one = ShareFile("content://share/1", "image/png", "a.png")
        val single = ShareLogic.buildIntentSpec(SharePayload(text = "caption", files = listOf(one)))
        assertEquals(ShareAction.SEND, single!!.action)
        assertEquals("image/png", single.mimeType)
        assertEquals(listOf("content://share/1"), single.streamUris)

        val two = ShareLogic.buildIntentSpec(
            SharePayload(
                files = listOf(
                    one,
                    ShareFile("content://share/2", "image/jpeg", "b.jpg"),
                ),
            ),
        )
        assertEquals(ShareAction.SEND_MULTIPLEX, two!!.action)
        assertEquals(ShareLogic.ACTION_SEND_MULTIPLEX, two.action.androidAction)
        assertEquals(ShareLogic.MIME_ANY, two.mimeType)
        assertEquals(2, two.streamUris.size)
    }

    @Test
    fun `empty or invalid payloads produce no intent spec`() {
        assertNull(ShareLogic.buildIntentSpec(SharePayload()))
        assertNull(ShareLogic.buildIntentSpec(SharePayload(text = "  ")))
        assertNull(
            ShareLogic.buildIntentSpec(
                SharePayload(files = listOf(ShareFile("", "image/png"))),
            ),
        )
        assertNull(ShareLogic.filePayload(emptyList()))
        assertEquals(
            "image/png",
            ShareLogic.filePayload(listOf(ShareFile("content://share/1", "image/png")))!!.mimeType,
        )
    }

    @Test
    fun `incoming send and multiplex intents are parsed and validated`() {
        val send = ShareLogic.parseIncoming(
            action = ShareLogic.ACTION_SEND,
            type = "text/plain; charset=utf-8",
            text = "  hello\u200B  ",
            subject = "Title\r\nline",
            streamUris = emptyList(),
        )
        assertEquals("Title line", send!!.title)
        assertEquals("hello", send.text)
        assertEquals("text/plain", send.mimeType)
        assertTrue(send.streamUris.isEmpty())

        val multiplex = ShareLogic.parseIncoming(
            action = ShareLogic.ACTION_SEND_MULTIPLEX,
            type = "image/*",
            text = null,
            subject = null,
            streamUris = listOf(" content://a ", "", "content://b"),
        )
        assertEquals(listOf("content://a", "content://b"), multiplex!!.streamUris)
        assertNull(multiplex.text)

        val titleOnly = ShareLogic.parseIncoming(
            action = ShareLogic.ACTION_SEND,
            type = null,
            text = null,
            subject = null,
            streamUris = emptyList(),
            title = "Only title",
        )
        assertEquals("Only title", titleOnly!!.title)

        assertNull(
            ShareLogic.parseIncoming(
                action = "android.intent.action.VIEW",
                type = "text/plain",
                text = "hello",
                subject = null,
                streamUris = emptyList(),
            ),
        )
        assertNull(
            ShareLogic.parseIncoming(
                action = ShareLogic.ACTION_SEND,
                type = "text/plain",
                text = "   ",
                subject = " ",
                streamUris = emptyList(),
            ),
        )
    }

    @Test
    fun `payload text is bounded and control noise is stripped`() {
        val noisy = ShareLogic.postPayload(postUuid, "a\u0000b\u0007c", "user")
        assertEquals("@user\nabc\n\nhttps://flora.social/post/$postUuid", noisy!!.text)
        assertFalse(noisy.text!!.contains('\u0000'))
        val tooLong = "x".repeat(ShareLogic.MAX_TEXT_LENGTH)
        assertNull(ShareLogic.postPayload(postUuid, tooLong, null))
    }
}
