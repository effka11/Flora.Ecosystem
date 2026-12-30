package social.flora.mobile.feature.feed

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.i18n.FloraI18nKeys

class ComposeDraftsTest {

    private val photo = ComposeMediaItem(
        id = "i1",
        uri = "content://photo1",
        mimeType = "image/jpeg",
        fileName = "photo.jpg",
        isVideo = false,
    )
    private val photo2 = photo.copy(id = "i2", uri = "content://photo2")
    private val videoItem = ComposeMediaItem(
        id = "v1",
        uri = "content://video1",
        mimeType = "video/mp4",
        fileName = "video.mp4",
        isVideo = true,
    )

    @Test
    fun `draft title follows active label with untitled and new post fallback`() {
        assertEquals("Новый пост", composeDraftTitle(null, "", "Без названия", "Новый пост"))
        assertEquals("Новый пост", composeDraftTitle(null, "label", "Без названия", "Новый пост"))
        assertEquals("Без названия", composeDraftTitle("d1", "", "Без названия", "Новый пост"))
        assertEquals("Без названия", composeDraftTitle("d1", "   ", "Без названия", "Новый пост"))
        assertEquals(
            "Мой черновик",
            composeDraftTitle("d1", "  Мой черновик ", "Без названия", "Новый пост"),
        )
    }

    @Test
    fun `can save draft allows an active draft or typed text`() {
        assertFalse(canSaveComposeDraft("", null))
        assertFalse(canSaveComposeDraft("  \n", null))
        assertTrue(canSaveComposeDraft("hi", null))
        assertTrue(canSaveComposeDraft("", "d1"))
        assertTrue(canSaveComposeDraft("  \n", "d1"))
    }

    @Test
    fun `draft search filters label and content case-insensitively`() {
        val drafts = listOf(
            PostDraft("d1", "Поездка", "План на лето", null),
            PostDraft("d2", "Notes", "  HELLO world  ", "c1"),
            PostDraft("d3", "", "", null),
        )
        assertEquals(drafts, filterComposeDrafts(drafts, "   "))
        assertEquals(listOf(drafts[0]), filterComposeDrafts(drafts, " поезд "))
        assertEquals(listOf(drafts[1]), filterComposeDrafts(drafts, "hello"))
        assertEquals(listOf(drafts[1]), filterComposeDrafts(drafts, "NOTES"))
        assertTrue(filterComposeDrafts(drafts, "zzz").isEmpty())
        assertTrue(filterComposeDrafts(emptyList(), "x").isEmpty())
    }

    @Test
    fun `draft empty state and fallback labels follow RN rules`() {
        assertEquals(
            "mobile.compose.draft_search_empty",
            draftListEmptyKey(scopeIsProfile = true, searching = true),
        )
        assertEquals(
            "mobile.compose.draft_search_empty",
            draftListEmptyKey(scopeIsProfile = false, searching = true),
        )
        assertEquals(
            "mobile.compose.draft_empty_profile",
            draftListEmptyKey(scopeIsProfile = true, searching = false),
        )
        assertEquals(
            "mobile.compose.draft_empty_community",
            draftListEmptyKey(scopeIsProfile = false, searching = false),
        )
        assertEquals("Без названия", composeDraftRowLabel("", "Без названия"))
        assertEquals("Label", composeDraftRowLabel("Label", "Без названия"))
        assertEquals("Черновик", composeDraftAlertLabel("", "Черновик"))
        assertEquals("Draft", composeDraftAlertLabel("Draft", "Черновик"))
        assertEquals("Пустой черновик", formatDraftPreview(" \n ", "Пустой черновик"))
        assertEquals("Текст", formatDraftPreview("  Текст \n", "Пустой черновик"))
    }

    @Test
    fun `rename validation trims and caps the label at 50 chars`() {
        assertNull(composeDraftRenameLabel(""))
        assertNull(composeDraftRenameLabel("   \n"))
        assertEquals("Новое имя", composeDraftRenameLabel("  Новое имя  "))
        assertEquals(50, MAX_COMPOSE_DRAFT_LABEL_LENGTH)
        val long = "a".repeat(60)
        assertEquals("a".repeat(50), clampComposeDraftLabel(long))
        assertEquals("a".repeat(50), composeDraftRenameLabel(long))
        assertEquals("a".repeat(50), composeDraftRenameLabel("  $long  "))
    }

    @Test
    fun `fixture draft store keeps per-scope drafts and newest first`() {
        val store = ComposeDraftStore()
        assertTrue(store.list(null).isEmpty())
        assertTrue(store.list("c1").isEmpty())

        val first = store.create("hello", null, "Черновик")
        assertEquals("fixture-draft-1", first.draftUuid)
        assertEquals("Черновик", first.label)
        assertEquals("hello", first.content)
        assertNull(first.communityId)
        assertEquals(listOf(first), store.list(null))
        assertTrue(store.list("c1").isEmpty())

        val community = store.create("world", "c1", "Draft")
        assertEquals("c1", community.communityId)
        assertEquals(listOf(community), store.list("c1"))
        assertEquals(listOf(first), store.list(null))

        val second = store.create("two", null, "Черновик")
        assertEquals(listOf(second, first), store.list(null))

        val updatedContent = store.update(first.draftUuid, content = "changed")
        assertNotNull(updatedContent)
        assertEquals("changed", updatedContent!!.content)
        assertEquals("Черновик", updatedContent.label)
        val updatedLabel = store.update(first.draftUuid, label = "Переименован")
        assertEquals("Переименован", updatedLabel!!.label)
        assertEquals("changed", updatedLabel.content)
        assertNull(store.update("missing", label = "x"))

        assertTrue(store.delete(community.draftUuid))
        assertFalse(store.delete(community.draftUuid))
        assertTrue(store.list("c1").isEmpty())
        assertTrue(store.delete(first.draftUuid))
        assertEquals(listOf(second), store.list(null))
    }

    @Test
    fun `compose state binds selects creates renames saves and deletes drafts`() {
        val draft = PostDraft("d1", "Мой", "content", null)
        val initial = ComposeUiState(
            text = "old",
            error = "err",
            emojiOpen = true,
            images = listOf(photo),
            video = videoItem,
        )

        val selected = initial.afterSelectDraft(draft, COMPOSE_PROFILE_MODE_ID)
        assertEquals("d1", selected.activeDraftUuid)
        assertEquals("Мой", selected.activeDraftLabel)
        assertEquals("content", selected.text)
        assertTrue(selected.images.isEmpty())
        assertNull(selected.video)
        assertFalse(selected.draftsOpen)
        assertNull(selected.error)
        assertEquals(COMPOSE_PROFILE_MODE_ID, selected.modeId)

        val longDraft = PostDraft("d2", "Long", "a".repeat(6000), null)
        assertEquals(
            MAX_POST_CONTENT_LENGTH,
            initial.afterSelectDraft(longDraft, COMPOSE_PROFILE_MODE_ID).text.length,
        )

        val communitySelected = initial.afterSelectDraft(draft, "community:c1")
        assertEquals("community:c1", communitySelected.modeId)
        assertEquals("c1", communitySelected.communityId)

        val sameScope = initial.afterDraftCreated(
            COMPOSE_PROFILE_MODE_ID,
            PostDraft("new", "Черновик", "old", null),
        )
        assertEquals("old", sameScope.text)
        assertEquals("new", sameScope.activeDraftUuid)
        assertEquals("Черновик", sameScope.activeDraftLabel)
        assertEquals("primary", sameScope.modeId)
        assertNull(sameScope.error)

        val otherScope = initial.afterDraftCreated(
            "community:c1",
            PostDraft("new2", "Черновик", "", "c1"),
        )
        assertEquals("community:c1", otherScope.modeId)
        assertEquals("", otherScope.text)
        assertTrue(otherScope.images.isEmpty())
        assertNull(otherScope.video)
        assertEquals("new2", otherScope.activeDraftUuid)
        assertEquals("Черновик", otherScope.activeDraftLabel)
        assertNull(otherScope.error)

        val saved = initial
            .copy(savingDraft = true, error = "err")
            .afterDraftSaved(PostDraft("d9", "Сохранён", "old", null))
        assertFalse(saved.savingDraft)
        assertEquals("d9", saved.activeDraftUuid)
        assertEquals("Сохранён", saved.activeDraftLabel)
        assertNull(saved.error)

        val renamed = ComposeUiState(activeDraftUuid = "d1", activeDraftLabel = "Старое")
            .afterDraftRenamed("d1", "Новое")
        assertEquals("Новое", renamed.activeDraftLabel)
        assertEquals(
            "Старое",
            ComposeUiState(activeDraftUuid = "d1", activeDraftLabel = "Старое")
                .afterDraftRenamed("d2", "Новое")
                .activeDraftLabel,
        )

        val active = ComposeUiState(
            text = "hello",
            activeDraftUuid = "d1",
            activeDraftLabel = "М",
            images = listOf(photo),
            video = videoItem,
        )
        val deleted = active.afterDraftDeleted("d1")
        assertNull(deleted.activeDraftUuid)
        assertEquals("", deleted.activeDraftLabel)
        assertEquals("", deleted.text)
        assertTrue(deleted.images.isEmpty())
        assertNull(deleted.video)
        assertEquals(active, active.afterDraftDeleted("d2"))
    }

    @Test
    fun `clear keeps the active draft while mode switch resets every binding`() {
        val state = ComposeUiState(
            text = "hi",
            error = "err",
            emojiOpen = true,
            attachOpen = true,
            activeDraftUuid = "d1",
            activeDraftLabel = "Draft",
            images = listOf(photo),
            video = videoItem,
        )
        val cleared = state.afterClear()
        assertEquals("", cleared.text)
        assertTrue(cleared.images.isEmpty())
        assertNull(cleared.video)
        assertNull(cleared.error)
        assertEquals("d1", cleared.activeDraftUuid)
        assertEquals("Draft", cleared.activeDraftLabel)

        assertEquals(state, state.afterModeSwitch(COMPOSE_PROFILE_MODE_ID))

        val switched = state.afterModeSwitch("community:c1")
        assertEquals("community:c1", switched.modeId)
        assertEquals("c1", switched.communityId)
        assertEquals("", switched.text)
        assertNull(switched.activeDraftUuid)
        assertEquals("", switched.activeDraftLabel)
        assertTrue(switched.images.isEmpty())
        assertNull(switched.video)
        assertFalse(switched.emojiOpen)
        assertFalse(switched.attachOpen)

        assertTrue(ComposeUiState(activeDraftUuid = "d1").canSaveDraft)
        assertFalse(ComposeUiState().canSaveDraft)
    }

    @Test
    fun `media mime classification follows the RN normalize helpers`() {
        assertEquals("image/jpeg", classifyImageMime("image/jpeg", null))
        assertEquals("image/jpeg", classifyImageMime("IMAGE/JPEG; charset=binary", null))
        assertEquals("image/png", classifyImageMime(null, "Photo.PNG"))
        assertEquals("image/webp", classifyImageMime("application/octet-stream", "a.webp"))
        assertEquals("image/jpeg", classifyImageMime(null, "scan.jpeg"))
        assertEquals("image/jpeg", classifyImageMime(null, "scan.jpg"))
        assertNull(classifyImageMime("image/gif", "anim.gif"))
        assertNull(classifyImageMime(null, null))

        assertEquals("video/mp4", classifyVideoMime("video/mp4", null))
        assertEquals("video/quicktime", classifyVideoMime("video/quicktime", null))
        assertEquals("video/mp4", classifyVideoMime(null, "clip.MP4"))
        assertEquals("video/mp4", classifyVideoMime(null, "clip.m4v"))
        assertEquals("video/quicktime", classifyVideoMime(null, "clip.mov"))
        assertEquals("video/webm", classifyVideoMime(null, "clip.webm"))
        assertEquals("video/x-matroska", classifyVideoMime(null, "clip.mkv"))
        assertNull(classifyVideoMime("video/avi", "clip.avi"))
        assertNull(classifyVideoMime(null, "clip.3gp"))

        assertEquals("image/png", classifyPickedImage("image/png", null, 1024))
        assertEquals("image/jpeg", classifyPickedImage(null, "a.jpg", null))
        assertEquals(
            "image/webp",
            classifyPickedImage("image/webp", "a.webp", MAX_POST_IMAGE_BYTES),
        )
        assertNull(classifyPickedImage("image/jpeg", "a.jpg", MAX_POST_IMAGE_BYTES + 1))
        assertNull(classifyPickedImage("image/gif", "a.gif", 10))
    }

    @Test
    fun `video pick validation and image limits match RN`() {
        assertEquals(ComposeVideoPick("video/mp4", null), classifyPickedVideo("video/mp4", "a.mp4", 100))
        assertEquals(
            ComposeVideoPick(null, "mobile.compose.bad_video"),
            classifyPickedVideo("video/x-msvideo", "a.avi", 100),
        )
        assertEquals(
            "mobile.compose.video_too_big",
            classifyPickedVideo("video/mp4", "a.mp4", MAX_POST_VIDEO_BYTES + 1).errorKey,
        )
        assertNull(classifyPickedVideo("video/mp4", "a.mp4", MAX_POST_VIDEO_BYTES).errorKey)
        assertNull(classifyPickedVideo("video/mp4", "a.mp4", null).errorKey)

        assertEquals(10, MAX_POST_IMAGES)
        assertEquals(5L * 1024 * 1024, MAX_POST_IMAGE_BYTES)
        assertEquals(200L * 1024 * 1024, MAX_POST_VIDEO_BYTES)

        assertEquals(10, remainingImageSlots(0))
        assertEquals(3, remainingImageSlots(7))
        assertEquals(0, remainingImageSlots(12))
        assertTrue(canAddImages(0, 1))
        assertTrue(canAddImages(9, 5))
        assertFalse(canAddImages(10, 1))
        assertFalse(canAddImages(0, 0))
        assertEquals(10, composeImagesToAccept(0, 12))
        assertEquals(3, composeImagesToAccept(7, 5))
        assertEquals(0, composeImagesToAccept(10, 5))
        assertEquals(0, composeImagesToAccept(0, 0))

        assertEquals("mobile.compose.too_many_photos", imagePickErrorKey(0, 2, 0, 0))
        assertNull(imagePickErrorKey(5, 0, 0, 0))
        assertEquals("mobile.compose.bad_images", imagePickErrorKey(5, 2, 0, 2))
        assertNull(imagePickErrorKey(5, 2, 1, 1))
        assertNull(imagePickErrorKey(5, 2, 2, 0))
    }

    @Test
    fun `images and video replace each other and publish accepts media`() {
        val state = ComposeUiState()
        val withImages = state.afterAddImages(listOf(photo, photo2))
        assertEquals(listOf(photo, photo2), withImages.images)
        assertNull(withImages.video)
        assertTrue(withImages.hasMedia)
        assertTrue(withImages.canPublish)

        val withVideo = withImages.afterPickVideo(videoItem)
        assertTrue(withVideo.images.isEmpty())
        assertEquals(videoItem, withVideo.video)
        assertTrue(withVideo.hasMedia)
        assertTrue(withVideo.canPublish)
        assertFalse(withVideo.copy(publishing = true).canPublish)

        val videoCleared = withVideo.afterClearVideo()
        assertNull(videoCleared.video)
        assertFalse(videoCleared.hasMedia)
        assertFalse(videoCleared.canPublish)

        val removed = withImages.afterRemoveImage(0)
        assertEquals(listOf(photo2), removed.images)
        assertEquals(withImages, withImages.afterRemoveImage(5))

        val imagesAfterVideo = withVideo.afterAddImages(listOf(photo))
        assertNull(imagesAfterVideo.video)
        assertEquals(listOf(photo), imagesAfterVideo.images)

        assertNull(ComposeUiState(error = "err").afterAddImages(listOf(photo)).error)
        assertNull(ComposeUiState(error = "err").afterPickVideo(videoItem).error)
        assertEquals(withImages, withImages.afterAddImages(emptyList()))
    }

    @Test
    fun `emoji insertion splices at selection clamps and advances the cursor`() {
        val atEnd = insertComposeEmoji("hello", "😀", 5, 5)
        assertEquals("hello😀", atEnd.text)
        assertEquals("hello😀".length, atEnd.cursor)

        val middle = insertComposeEmoji("hello", "😀", 2, 2)
        assertEquals("he😀llo", middle.text)
        assertEquals(2 + "😀".length, middle.cursor)

        val replaced = insertComposeEmoji("hello", "😀", 1, 4)
        assertEquals("h😀o", replaced.text)
        assertEquals(1 + "😀".length, replaced.cursor)

        val start = insertComposeEmoji("hi", "🌿", 0, 0)
        assertEquals("🌿hi", start.text)
        assertEquals("🌿".length, start.cursor)

        val outOfRange = insertComposeEmoji("hi", "🌿", 99, 99)
        assertEquals("hi🌿", outOfRange.text)
        assertEquals("hi🌿".length, outOfRange.cursor)

        val full = "a".repeat(MAX_POST_CONTENT_LENGTH)
        val clamped = insertComposeEmoji(full, "🌿", full.length, full.length)
        assertEquals(MAX_POST_CONTENT_LENGTH, clamped.text.length)
        assertEquals(MAX_POST_CONTENT_LENGTH, clamped.cursor)

        val cut = insertComposeEmoji("a".repeat(4999), "🌿", 4999, 4999)
        assertEquals(MAX_POST_CONTENT_LENGTH, cut.text.length)
        assertEquals("a".repeat(4999) + "\uD83C", cut.text)
        assertEquals(5000, cut.cursor)
    }

    @Test
    fun `emoji catalog has nine categories and 1906 emojis`() {
        val categories = ComposeEmojiData.categories
        assertEquals(9, categories.size)
        assertEquals(1906, categories.sumOf { it.emojis.size })
        assertEquals(
            listOf(
                "smileys_emotion",
                "people_body",
                "animals_nature",
                "food_drink",
                "travel_places",
                "activities",
                "objects",
                "symbols",
                "flags",
            ),
            categories.map { it.id },
        )
        val first = categories.first()
        assertEquals("smileys_emotion", first.id)
        assertEquals("Смайлы и эмоции", first.label)
        assertEquals("😀", first.icon)
        assertEquals(169, first.emojis.size)
        assertEquals("😀", first.emojis[0])
        assertEquals("😃", first.emojis[1])
        val flags = categories.last()
        assertEquals("flags", flags.id)
        assertEquals("Флаги", flags.label)
        assertEquals("🏁", flags.icon)
        assertTrue(flags.emojis.contains("🇷🇺"))
        assertTrue(categories.all { it.label.isNotEmpty() && it.icon.isNotEmpty() && it.emojis.isNotEmpty() })
        assertEquals(1906, categories.flatMap { it.emojis }.distinct().size)
    }

    @Test
    fun `post draft parsers and body builders follow the RN contracts`() {
        val draft = parsePostDraft(
            Json.parseToJsonElement(
                """{"draftUuid":"d1","label":"Черновик","content":"hello","communityId":"c1","createdAt":"t1","updatedAt":"t2"}""",
            ),
        )
        assertEquals(PostDraft("d1", "Черновик", "hello", "c1", "t1", "t2"), draft)
        assertEquals(
            PostDraft("d2", "L", "C", null, "", ""),
            parsePostDraft(
                Json.parseToJsonElement("""{"DraftUuid":"d2","Label":"L","Content":"C"}"""),
            ),
        )
        assertEquals(
            PostDraft("d3", "", "", null, "", ""),
            parsePostDraft(Json.parseToJsonElement("""{"draftUuid":"d3","communityId":""}""")),
        )
        assertNull(parsePostDraft(Json.parseToJsonElement("""{"draftUuid":""}""")))
        assertNull(parsePostDraft(Json.parseToJsonElement("""{"label":"x"}""")))
        assertNull(parsePostDraft(Json.parseToJsonElement("""[]""")))
        assertNull(parsePostDraft(null))

        val list = parsePostDraftsList(
            Json.parseToJsonElement(
                """[{"draftUuid":"a","label":"A","content":"x"},{"label":"skip"},7,{"DraftUuid":"b"}]""",
            ),
        )
        assertEquals(
            listOf(PostDraft("a", "A", "x", null), PostDraft("b", "", "", null)),
            list,
        )
        assertTrue(parsePostDraftsList(Json.parseToJsonElement("""{"items":[]}""")).isEmpty())
        assertTrue(parsePostDraftsList(null).isEmpty())

        val createBody = composeCreateDraftBody("  raw text ", " c1 ", null).jsonObject
        assertEquals("  raw text ", createBody["content"]!!.jsonPrimitive.content)
        assertEquals("c1", createBody["communityId"]!!.jsonPrimitive.content)
        assertFalse(createBody.containsKey("label"))

        val createProfile = composeCreateDraftBody("x", null, "Label").jsonObject
        assertEquals("Label", createProfile["label"]!!.jsonPrimitive.content)
        assertFalse(createProfile.containsKey("communityId"))

        val createBlankCommunity = composeCreateDraftBody("x", "   ", null).jsonObject
        assertFalse(createBlankCommunity.containsKey("communityId"))
        assertEquals(
            "",
            composeCreateDraftBody("", null, null).jsonObject["content"]!!.jsonPrimitive.content,
        )

        val updateContent = composeUpdateDraftBody(null, "new").jsonObject
        assertEquals("new", updateContent["content"]!!.jsonPrimitive.content)
        assertFalse(updateContent.containsKey("label"))

        val updateLabel = composeUpdateDraftBody("Имя", null).jsonObject
        assertEquals("Имя", updateLabel["label"]!!.jsonPrimitive.content)
        assertFalse(updateLabel.containsKey("content"))
        assertTrue(composeUpdateDraftBody(null, null).isEmpty())
    }

    @Test
    fun `new compose strings are part of the generated catalog`() {
        for (key in listOf(
            "mobile.compose.bad_images",
            "mobile.compose.bad_video",
            "mobile.compose.close_search",
            "mobile.compose.draft_create_error",
            "mobile.compose.draft_delete_error",
            "mobile.compose.draft_delete_title",
            "mobile.compose.draft_empty_community",
            "mobile.compose.draft_empty_profile",
            "mobile.compose.draft_rename_error",
            "mobile.compose.draft_search_empty",
            "mobile.compose.draft_search_placeholder",
            "mobile.compose.empty_draft",
            "mobile.compose.insert_emoji",
            "mobile.compose.new_draft",
            "mobile.compose.remove_photo",
            "mobile.compose.remove_video",
            "mobile.compose.rename",
            "mobile.compose.stickers",
            "mobile.compose.stickers_link",
            "mobile.compose.stickers_soon",
            "mobile.compose.too_many_photos",
            "mobile.compose.video_too_big",
            "mobile.common.untitled",
            "mobile.common.photo",
            "mobile.common.video",
        )) {
            assertTrue(key, key in FloraI18nKeys.ALL_KEYS)
        }
        assertEquals(1184, FloraI18nKeys.ALL_KEYS.size)
    }
}
