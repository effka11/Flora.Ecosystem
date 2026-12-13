package social.flora.mobile.shell

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Pins the `feed_compose` surface start state and the pure composer logic of
 * `apps/mobile/app/(tabs)/feed/compose.tsx`: the debug extra, the source
 * `canPublish` gate without media, the content clamp and the honest
 * `Не удалось опубликовать` state before the DPoP token-binding gate.
 */
class FloraShellFeedComposeScreenTest {

    @Test
    fun `feed compose extra maps to the feed compose screen`() {
        assertEquals(
            FloraShellScreen.FeedCompose,
            floraShellScreenFromExtra("feed_compose"),
        )
    }

    @Test
    fun `feed compose extra stays distinct from the other screens`() {
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("feed-compose"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("Feed_Compose"))
        assertEquals(FloraShellScreen.Welcome, floraShellScreenFromExtra("compose"))
        assertEquals(
            FloraShellScreen.Notifications,
            floraShellScreenFromExtra("notifications"),
        )
    }

    @Test
    fun `empty and blank text keep publish disabled`() {
        assertFalse(feedComposeCanPublish(""))
        assertFalse(feedComposeCanPublish("   "))
        assertFalse(feedComposeCanPublish("\n\t "))
    }

    @Test
    fun `valid text enables publish`() {
        assertTrue(feedComposeCanPublish("Привет"))
        assertTrue(feedComposeCanPublish("  Привет  "))
    }

    @Test
    fun `publish is disabled at the content limit`() {
        assertEquals(5000, FEED_COMPOSE_MAX_CONTENT_LENGTH)
        assertTrue(feedComposeCanPublish("a".repeat(FEED_COMPOSE_MAX_CONTENT_LENGTH - 1)))
        assertFalse(feedComposeCanPublish("a".repeat(FEED_COMPOSE_MAX_CONTENT_LENGTH)))
        assertFalse(feedComposeCanPublish("a".repeat(FEED_COMPOSE_MAX_CONTENT_LENGTH + 1)))
    }

    @Test
    fun `publishing valid text reports the unavailable error`() {
        val published = feedComposePublish(FeedComposeDraft(text = "Привет"))

        assertTrue(published.publishUnavailable)
        assertEquals("Привет", published.text)
    }

    @Test
    fun `publishing empty text keeps the error hidden`() {
        assertFalse(feedComposePublish(FeedComposeDraft(text = "   ")).publishUnavailable)
        assertFalse(feedComposePublish(FeedComposeDraft()).publishUnavailable)
    }

    @Test
    fun `editing the body hides the error`() {
        val failed = feedComposePublish(FeedComposeDraft(text = "Привет"))

        assertFalse(feedComposeTextChanged(failed, "Привет!").publishUnavailable)
        assertFalse(feedComposeTextChanged(failed, "").publishUnavailable)
        assertEquals("", feedComposeTextChanged(failed, "").text)
    }

    @Test
    fun `editing the body clamps the text to the source limit`() {
        val clamped = feedComposeTextChanged(FeedComposeDraft(), "a".repeat(6000))

        assertEquals(FEED_COMPOSE_MAX_CONTENT_LENGTH, clamped.text.length)
    }

    @Test
    fun `body placeholder is the first source placeholder`() {
        assertEquals("За окном пошел дождь...", FEED_COMPOSE_BODY_PLACEHOLDER)
    }
}
