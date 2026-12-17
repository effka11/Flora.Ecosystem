package social.flora.mobile.shell

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.mobile.R
import social.flora.mobile.shell.chrome.FLORA_COMPOSE_HEADER_BACK
import social.flora.mobile.shell.chrome.FLORA_COMPOSE_HEADER_MENU
import social.flora.mobile.shell.chrome.FLORA_COMPOSE_HEADER_TITLE

/**
 * Pins the `feed_compose` surface start state and the pure composer logic of
 * `apps/mobile/app/(tabs)/feed/compose.tsx`: the debug extra, the source
 * `canPublish`/`canSaveDraft` gates without media or drafts, the content clamp,
 * the clear action and the honest `Не удалось опубликовать` state before the
 * DPoP token-binding gate. Also pins the custom header contract and the
 * Material-free source controls of the reworked composer.
 */
class FloraShellFeedComposeScreenTest {

    private val fixtureTexts = mapOf(
        R.string.flora_shell_feed_compose_bar_title to "Новый пост",
        R.string.flora_shell_feed_compose_mode_profile to "Профиль",
        R.string.flora_shell_feed_compose_author to "Вы",
        R.string.flora_shell_feed_compose_fixture_handle to "@username",
        R.string.flora_shell_feed_compose_body_placeholder to "За окном пошел дождь...",
        R.string.flora_shell_feed_compose_attach to "Прикрепить",
        R.string.flora_shell_feed_compose_emoji to "Эмодзи",
        R.string.flora_shell_feed_compose_save_draft to "Сохранить черновик",
        R.string.flora_shell_feed_compose_clear to "Очистить",
        R.string.flora_shell_feed_compose_publish to "Опубликовать",
        R.string.flora_shell_feed_compose_error_unavailable to "Не удалось опубликовать",
        R.string.flora_shell_feed_compose_back to "Назад",
        R.string.flora_shell_feed_compose_menu to "Меню",
    )

    private val screenFile = File(
        "src/debug/java/social/flora/mobile/shell/FloraShellFeedComposeScreen.kt",
    )

    private val headerFile = File(
        "src/debug/java/social/flora/mobile/shell/chrome/FloraComposeHeader.kt",
    )

    private fun textOf(res: Int): String = fixtureTexts.getValue(res)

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

    @Test
    fun `feed compose boxes carry their layout ids as test tags`() {
        assertEquals("mode_tab", FloraShellFeedComposeTags.MODE_TAB)
        assertEquals("author", FloraShellFeedComposeTags.AUTHOR)
        assertEquals("body", FloraShellFeedComposeTags.BODY)
        assertEquals("error", FloraShellFeedComposeTags.ERROR)
        assertEquals("toolbar", FloraShellFeedComposeTags.TOOLBAR)
    }

    @Test
    fun `feed compose header and toolbar strings map to the source catalogs`() {
        assertEquals(R.string.flora_shell_feed_compose_back, FLORA_COMPOSE_HEADER_BACK)
        assertEquals(R.string.flora_shell_feed_compose_menu, FLORA_COMPOSE_HEADER_MENU)
        assertEquals(R.string.flora_shell_feed_compose_bar_title, FLORA_COMPOSE_HEADER_TITLE)
        assertEquals("Назад", textOf(FLORA_COMPOSE_HEADER_BACK))
        assertEquals("Меню", textOf(FLORA_COMPOSE_HEADER_MENU))
        assertEquals("Новый пост", textOf(FLORA_COMPOSE_HEADER_TITLE))

        assertEquals(R.string.flora_shell_feed_compose_back, FloraShellFeedComposeStrings.HEADER_BACK)
        assertEquals(R.string.flora_shell_feed_compose_menu, FloraShellFeedComposeStrings.HEADER_MENU)
        assertEquals(
            R.string.flora_shell_feed_compose_bar_title,
            FloraShellFeedComposeStrings.HEADER_TITLE,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_mode_profile,
            FloraShellFeedComposeStrings.MODE_PROFILE,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_author,
            FloraShellFeedComposeStrings.AUTHOR,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_fixture_handle,
            FloraShellFeedComposeStrings.FIXTURE_HANDLE,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_body_placeholder,
            FloraShellFeedComposeStrings.BODY_PLACEHOLDER,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_attach,
            FloraShellFeedComposeStrings.ATTACH,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_emoji,
            FloraShellFeedComposeStrings.EMOJI,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_save_draft,
            FloraShellFeedComposeStrings.SAVE_DRAFT,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_clear,
            FloraShellFeedComposeStrings.CLEAR,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_publish,
            FloraShellFeedComposeStrings.PUBLISH,
        )
        assertEquals(
            R.string.flora_shell_feed_compose_error_unavailable,
            FloraShellFeedComposeStrings.ERROR_UNAVAILABLE,
        )

        assertEquals("Профиль", textOf(FloraShellFeedComposeStrings.MODE_PROFILE))
        assertEquals("Вы", textOf(FloraShellFeedComposeStrings.AUTHOR))
        assertEquals("@username", textOf(FloraShellFeedComposeStrings.FIXTURE_HANDLE))
        assertEquals(
            "За окном пошел дождь...",
            textOf(FloraShellFeedComposeStrings.BODY_PLACEHOLDER),
        )
        assertEquals("Прикрепить", textOf(FloraShellFeedComposeStrings.ATTACH))
        assertEquals("Эмодзи", textOf(FloraShellFeedComposeStrings.EMOJI))
        assertEquals(
            "Сохранить черновик",
            textOf(FloraShellFeedComposeStrings.SAVE_DRAFT),
        )
        assertEquals("Очистить", textOf(FloraShellFeedComposeStrings.CLEAR))
        assertEquals("Опубликовать", textOf(FloraShellFeedComposeStrings.PUBLISH))
        assertEquals(
            "Не удалось опубликовать",
            textOf(FloraShellFeedComposeStrings.ERROR_UNAVAILABLE),
        )
    }

    @Test
    fun `save draft gate follows the non-blank source rule`() {
        assertFalse(feedComposeCanSaveDraft(""))
        assertFalse(feedComposeCanSaveDraft("   "))
        assertFalse(feedComposeCanSaveDraft("\n\t "))
        assertTrue(feedComposeCanSaveDraft("Привет"))
        assertTrue(feedComposeCanSaveDraft("  Привет  "))
        assertTrue(feedComposeCanSaveDraft("a".repeat(FEED_COMPOSE_MAX_CONTENT_LENGTH)))
    }

    @Test
    fun `clearing the composer empties the body and hides the error`() {
        val failed = feedComposePublish(FeedComposeDraft(text = "Привет"))
        assertTrue(failed.publishUnavailable)

        val cleared = feedComposeClear()

        assertEquals("", cleared.text)
        assertFalse(cleared.publishUnavailable)
        assertEquals(FeedComposeDraft(), cleared)
    }

    @Test
    fun `feed compose header declares the frozen chrome contract`() {
        assertTrue(
            "missing ${headerFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            headerFile.isFile,
        )
        val source = headerFile.readText()

        assertTrue(
            "FloraComposeHeader must live in the chrome package",
            source.contains("package social.flora.mobile.shell.chrome"),
        )
        val signature = Regex(
            """internal\s+fun\s+FloraComposeHeader\s*\(\s*""" +
                """onBack:\s*\(\)\s*->\s*Unit,\s*""" +
                """onMenu:\s*\(\)\s*->\s*Unit,\s*""" +
                """modifier:\s*Modifier\s*=\s*Modifier,?\s*\)""",
        ).find(source)
        assertTrue(
            "FloraComposeHeader must keep (onBack, onMenu, modifier = Modifier)",
            signature != null,
        )
        for (key in listOf(
            "flora_shell_feed_compose_bar_title",
            "flora_shell_feed_compose_back",
            "flora_shell_feed_compose_menu",
        )) {
            assertTrue(
                "FloraComposeHeader must reference R.string.$key",
                source.contains("R.string.$key"),
            )
        }
        assertTrue("back slot is the 45 dp icon slot", source.contains("ICON_SLOT_DP.dp"))
        assertTrue(
            "chrome row is 45 dp high",
            source.contains("TITLE_ROW_DP.dp"),
        )
        assertTrue("title is 22/28 light", source.contains("TITLE_SP") && source.contains("TITLE_LINE_SP"))
        assertTrue("title tracking is 0.88 sp", source.contains("TITLE_TRACKING_SP"))
        assertTrue("title uses the white template", source.contains("WhiteTemplate"))
        assertTrue("glyphs use the gray token", source.contains("FloraChrome.Colors.Gray"))
        assertTrue(
            "header closes with the 1 dp overlay(0.08) hairline",
            source.contains("overlay(0.08f)"),
        )
        assertTrue("slots use the pressed interaction source", source.contains("MutableInteractionSource()"))
        assertTrue("slots observe the pressed state", source.contains("collectIsPressedAsState()"))
        assertTrue("pressed slots use the 0.72 alpha token", source.contains("PRESSED_ALPHA"))
        assertTrue("slots suppress the Material ripple", source.contains("indication = null"))
        assertFalse("header must not use Material TopAppBar", source.contains("TopAppBar"))
        assertFalse("header must not use Material IconButton", source.contains("IconButton"))
        assertTrue("back glyph is the source chevron", source.contains("FloraComposeIcons.Back"))
        assertTrue("menu glyph is the vertical ellipsis", source.contains("FloraComposeIcons.More"))
    }

    @Test
    fun `feed compose screen uses source controls without Material widgets`() {
        assertTrue(
            "missing ${screenFile.absolutePath} (user.dir=${System.getProperty("user.dir")})",
            screenFile.isFile,
        )
        val source = screenFile.readText()

        for (snippet in listOf(
            "BasicTextField(",
            "FloraChipStrip(",
            "FloraAvatar(",
            "FloraComposeIcons.Attach",
            "FloraComposeIcons.Emoji",
            "FloraComposeIcons.Save",
            "FloraComposeIcons.Clear",
            "feedComposeCanSaveDraft(",
            "feedComposeTextChanged(",
            "feedComposePublish(",
            "feedComposeClear(",
            "FloraShellFeedComposeTags.MODE_TAB",
            "FloraShellFeedComposeTags.AUTHOR",
            "FloraShellFeedComposeTags.BODY",
            "FloraShellFeedComposeTags.ERROR",
            "FloraShellFeedComposeTags.TOOLBAR",
            "FloraShellFeedComposeStrings.ATTACH",
            "FloraShellFeedComposeStrings.EMOJI",
            "FloraShellFeedComposeStrings.SAVE_DRAFT",
            "FloraShellFeedComposeStrings.CLEAR",
            "FloraShellFeedComposeStrings.PUBLISH",
            "LiveRegionMode.Polite",
            "FloraChrome.Colors.Signal",
            "overlay(0.14f)",
            "indication = null",
        )) {
            assertTrue("feed compose screen must contain $snippet", source.contains(snippet))
        }
        for (forbidden in listOf(
            "OutlinedTextField",
            "TopAppBar",
            "IconButton",
            "Button(",
            "MaterialTheme",
        )) {
            assertFalse("feed compose screen must not use $forbidden", source.contains(forbidden))
        }
    }
}
