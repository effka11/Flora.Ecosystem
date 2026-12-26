package social.flora.mobile.feature.feed

import android.content.ContentResolver
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInParent
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.LineHeightStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import java.util.UUID
import kotlin.math.roundToInt
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import social.flora.design.FloraMotion
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.i18n.format
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN compose TextInput line height `1.7 * kegl(15)` = 25.5 dp (77 px at k=5). */
private const val ComposeInputLineHeightDp = 25.5f

/** RN compose TextInput min height `1.7 * kegl(15) * 4` = 102 dp. */
private const val ComposeInputMinHeightDp = 102

/** Open header menu of the compose ⋮ button: position + trigger bounds. */
private data class ComposeTabLayout(val leftPx: Float, val widthPx: Float)

/**
 * RN `(tabs)/feed/compose.tsx` replica: «Новый пост» header with back/⋮
 * buttons and the profile/community mode tabs, the author card with a 5000
 * char clamped multiline field, media preview, counter and errors, and the
 * bottom toolbar (attach menu, emoji panel, save draft, clear, publish). The
 * header ⋮ menu, the attach menu, the emoji sheet and the drafts sheet are
 * overlays on top of the compose frame.
 *
 * Fixtures mirror `feed_compose` (profile mode Эфа/@effka) and
 * `feed_compose_menu` (Flora Studio mode, menu open on the first frame); the
 * fixture draft store is in-memory and starts empty.
 */
@Composable
fun ComposeScreen(
    runtime: FloraRuntime,
    route: FloraRoute = FloraRoute(FloraSurface.FEED_COMPOSE),
) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val density = LocalDensity.current
    val context = LocalContext.current
    val focusManager = LocalFocusManager.current
    val api = remember(runtime) { FeedApi(runtime.apiClient) }
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val statusTopPx = with(density) { statusTop.toPx() }
    val scope = rememberCoroutineScope()
    val isFixture = ComposeFixture.isFixtureMode(fixture)
    val initialCommunityUuid = route.param("communityUuid")?.trim().orEmpty()

    var state by remember(fixture) {
        mutableStateOf(
            when {
                isFixture -> ComposeFixture.initialState(fixture)
                initialCommunityUuid.isNotEmpty() ->
                    ComposeUiState(modeId = composeCommunityModeId(initialCommunityUuid))
                else -> ComposeUiState()
            },
        )
    }
    var viewer by remember(fixture) {
        mutableStateOf(if (isFixture) ComposeFixture.viewer else null)
    }
    var communities by remember(fixture) {
        mutableStateOf(if (isFixture) ComposeFixture.ownedCommunities else emptyList())
    }
    val placeholder = remember(fixture) {
        if (isFixture) COMPOSE_FIXTURE_PLACEHOLDER else pickComposeBodyPlaceholder()
    }
    var selection by remember(fixture) { mutableStateOf(TextRange(0)) }
    var attachAnchor by remember(fixture) { mutableStateOf<Rect?>(null) }
    val fixtureDrafts = remember(fixture) { ComposeDraftStore() }
    var drafts by remember(fixture) { mutableStateOf<List<PostDraft>>(emptyList()) }
    var draftsLoading by remember(fixture) { mutableStateOf(false) }
    var draftsScopeModeId by remember(fixture) { mutableStateOf(state.modeId) }
    var draftsReloadTick by remember(fixture) { mutableIntStateOf(0) }

    LaunchedEffect(fixture, isFixture) {
        if (isFixture) {
            viewer = ComposeFixture.viewer
            communities = ComposeFixture.ownedCommunities
            return@LaunchedEffect
        }
        val owned = api.ownedCommunities()
        communities = owned.orEmpty()
        viewer = api.myProfile()
    }

    LaunchedEffect(state.draftsOpen, draftsScopeModeId, draftsReloadTick, isFixture) {
        if (!state.draftsOpen) return@LaunchedEffect
        val scopeCommunity = composeModeCommunityId(draftsScopeModeId)
        if (isFixture) {
            drafts = fixtureDrafts.list(scopeCommunity)
            draftsLoading = false
            return@LaunchedEffect
        }
        draftsLoading = true
        drafts = api.listDrafts(scopeCommunity).orEmpty()
        draftsLoading = false
    }

    val profileLabel = strings.get("mobile.compose.profile")
    val tabs = remember(communities, profileLabel) { composeTabs(profileLabel, communities) }
    val activeCommunity = communities.firstOrNull { it.communityId == state.communityId }
    val author = composeAuthor(state.modeId, viewer, activeCommunity)
    val title = composeDraftTitle(
        activeDraftUuid = state.activeDraftUuid,
        activeDraftLabel = state.activeDraftLabel,
        untitledLabel = strings.get("mobile.common.untitled"),
        newPostLabel = strings.get("mobile.compose.title"),
    )

    fun publish() {
        if (!state.canPublish) return
        val draftText = state.text
        val draftCommunity = state.communityId
        val activeDraftUuid = state.activeDraftUuid
        state = state.copy(publishing = true, error = null)
        scope.launch {
            if (isFixture) {
                activeDraftUuid?.let { fixtureDrafts.delete(it) }
                state = state.copy(publishing = false)
                runtime.navigator.back()
                return@launch
            }
            // Media bytes are not uploaded here: the Kotlin FFI `api.upload`
            // streams a single raw file while RN posts multipart (P4/P5-2).
            val created = api.createPost(draftText, draftCommunity)
            if (created != null) {
                activeDraftUuid?.let { api.deleteDraft(it) }
                state = state.copy(publishing = false)
                runtime.navigator.back()
            } else {
                state = state.copy(
                    publishing = false,
                    error = strings.get("mobile.compose.publish_error"),
                )
            }
        }
    }

    fun saveDraft() {
        if (!state.canSaveDraft || state.savingDraft) return
        val draftText = state.text
        val draftCommunity = state.communityId
        val activeId = state.activeDraftUuid
        state = state.copy(savingDraft = true, error = null)
        scope.launch {
            if (isFixture) {
                val saved = if (activeId != null) {
                    fixtureDrafts.update(activeId, content = draftText)
                } else {
                    fixtureDrafts.create(
                        draftText,
                        draftCommunity,
                        strings.get("mobile.compose.draft_label"),
                    )
                }
                if (saved != null) {
                    state = state.afterDraftSaved(saved)
                    draftsReloadTick++
                } else {
                    state = state.copy(
                        savingDraft = false,
                        error = strings.get("mobile.compose.draft_save_error"),
                    )
                }
                return@launch
            }
            val saved = if (activeId != null) {
                api.updateDraft(activeId, content = draftText)
            } else {
                api.createDraft(draftText, draftCommunity)
            }
            if (saved != null) {
                state = state.afterDraftSaved(saved)
                draftsReloadTick++
            } else {
                state = state.copy(
                    savingDraft = false,
                    error = strings.get("mobile.compose.draft_save_error"),
                )
            }
        }
    }

    fun createDraft(scopeModeId: String) {
        val sameScope = scopeModeId == state.modeId
        val scopeCommunity = composeModeCommunityId(scopeModeId)
        val initialText = if (sameScope) state.text else ""
        if (!sameScope) {
            state = state.copy(
                modeId = scopeModeId,
                text = "",
                images = emptyList(),
                video = null,
                activeDraftUuid = null,
                activeDraftLabel = "",
            )
            selection = TextRange(0)
        }
        scope.launch {
            val created = if (isFixture) {
                fixtureDrafts.create(
                    initialText,
                    scopeCommunity,
                    strings.get("mobile.compose.draft_label"),
                )
            } else {
                api.createDraft(initialText, scopeCommunity)
            }
            if (created != null) {
                state = state.afterDraftCreated(scopeModeId, created)
                draftsReloadTick++
            } else {
                state = state.copy(error = strings.get("mobile.compose.draft_create_error"))
            }
        }
    }

    fun renameDraft(draft: PostDraft, label: String) {
        scope.launch {
            val updated = if (isFixture) {
                fixtureDrafts.update(draft.draftUuid, label = label)
            } else {
                api.updateDraft(draft.draftUuid, label = label)
            }
            if (updated != null) {
                state = state.afterDraftRenamed(draft.draftUuid, updated.label)
                draftsReloadTick++
            } else {
                state = state.copy(error = strings.get("mobile.compose.draft_rename_error"))
            }
        }
    }

    fun deleteDraft(draft: PostDraft) {
        scope.launch {
            val deleted = if (isFixture) {
                fixtureDrafts.delete(draft.draftUuid)
            } else {
                api.deleteDraft(draft.draftUuid)
            }
            if (deleted) {
                val wasActive = state.activeDraftUuid == draft.draftUuid
                state = state.afterDraftDeleted(draft.draftUuid)
                if (wasActive) selection = TextRange(0)
                draftsReloadTick++
            } else {
                state = state.copy(error = strings.get("mobile.compose.draft_delete_error"))
            }
        }
    }

    fun handlePickedImages(uris: List<Uri>) {
        if (uris.isEmpty()) return
        val remaining = remainingImageSlots(state.images.size)
        if (remaining <= 0) {
            state = state.copy(
                error = strings.format(
                    "mobile.compose.too_many_photos",
                    "max" to MAX_POST_IMAGES.toString(),
                ),
            )
            return
        }
        val picked = ArrayList<ComposeMediaItem>()
        var invalid = 0
        for (uri in uris) {
            if (picked.size >= remaining) break
            val resolver = context.contentResolver
            val mime = runCatching { resolver.getType(uri) }.getOrNull()
            val name = queryDisplayName(resolver, uri) ?: uri.lastPathSegment.orEmpty()
            val size = queryFileSize(resolver, uri)
            val normalized = classifyPickedImage(mime, name, size)
            if (normalized == null) {
                invalid++
                continue
            }
            picked.add(
                ComposeMediaItem(
                    id = newComposeMediaId(),
                    uri = uri.toString(),
                    mimeType = normalized,
                    fileName = fileNameForImageType(normalized),
                    isVideo = false,
                    sizeBytes = size,
                ),
            )
        }
        val errorKey = imagePickErrorKey(
            remaining = remaining,
            pickedCount = uris.size,
            acceptedCount = picked.size,
            skippedInvalid = invalid,
        )
        if (errorKey != null) {
            state = state.copy(error = strings.get(errorKey))
        }
        if (picked.isNotEmpty()) {
            state = state.afterAddImages(picked)
        }
    }

    fun handlePickedVideo(uri: Uri) {
        val resolver = context.contentResolver
        val mime = runCatching { resolver.getType(uri) }.getOrNull()
        val name = queryDisplayName(resolver, uri) ?: uri.lastPathSegment.orEmpty()
        val size = queryFileSize(resolver, uri)
        val pick = classifyPickedVideo(mime, name, size)
        val errorKey = pick.errorKey
        if (errorKey != null) {
            state = state.copy(error = strings.get(errorKey))
            return
        }
        val normalized = pick.mimeType ?: return
        state = state.afterPickVideo(
            ComposeMediaItem(
                id = newComposeMediaId(),
                uri = uri.toString(),
                mimeType = normalized,
                fileName = name.trim().ifEmpty { "video.mp4" },
                isVideo = true,
                sizeBytes = size,
            ),
        )
    }

    val photoSinglePicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia(),
    ) { uri -> if (uri != null) handlePickedImages(listOf(uri)) }
    val photoMultiplePicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(MAX_POST_IMAGES),
    ) { uris -> handlePickedImages(uris) }
    val videoPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia(),
    ) { uri -> if (uri != null) handlePickedVideo(uri) }

    fun launchPhotoPicker() {
        val remaining = remainingImageSlots(state.images.size)
        if (remaining <= 0) {
            state = state.copy(
                error = strings.format(
                    "mobile.compose.too_many_photos",
                    "max" to MAX_POST_IMAGES.toString(),
                ),
            )
            return
        }
        val request = PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)
        if (remaining == 1) {
            photoSinglePicker.launch(request)
        } else {
            photoMultiplePicker.launch(request)
        }
    }

    fun launchVideoPicker() {
        videoPicker.launch(
            PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.VideoOnly),
        )
    }

    BackHandler(enabled = state.headerMenuOpen || state.attachOpen || state.emojiOpen) {
        state = when {
            state.headerMenuOpen -> state.copy(headerMenuOpen = false)
            state.attachOpen -> state.copy(attachOpen = false)
            else -> state.copy(emojiOpen = false)
        }
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.FEED_COMPOSE,
        modifier = Modifier.fillMaxSize(),
    ) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            val windowWidthPx = constraints.maxWidth.toFloat()
            Column(modifier = Modifier.fillMaxSize()) {
                ComposeTopBlock(
                    title = title,
                    tabs = tabs,
                    activeModeId = state.modeId,
                    statusTop = statusTop,
                    strings = strings,
                    onBack = { runtime.navigator.back() },
                    onMore = { state = state.copy(headerMenuOpen = true) },
                    onSelectMode = { id ->
                        if (id != state.modeId) {
                            state = state.afterModeSwitch(id)
                            selection = TextRange(0)
                        }
                    },
                )
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f)
                        .verticalScroll(rememberScrollState())
                        .padding(bottom = sPx(15).dp),
                ) {
                    ComposePostCard(
                        author = author,
                        text = state.text,
                        selection = selection,
                        placeholder = placeholder,
                        counterLabel = state.counterLabel,
                        error = state.error,
                        images = state.images,
                        video = state.video,
                        strings = strings,
                        onTextChange = { value -> state = state.afterTextChange(value) },
                        onSelectionChange = { range ->
                            selection = range.coercedToLength(state.text.length)
                        },
                        onRemoveImage = { index -> state = state.afterRemoveImage(index) },
                        onRemoveVideo = { state = state.afterClearVideo() },
                    )
                }
                ComposeToolbar(
                    emojiOpen = state.emojiOpen,
                    canPublish = state.canPublish,
                    publishing = state.publishing,
                    canSaveDraft = state.canSaveDraft,
                    savingDraft = state.savingDraft,
                    strings = strings,
                    navBottom = navBottom,
                    onToggleEmoji = {
                        val opening = !state.emojiOpen
                        state = state.copy(emojiOpen = opening)
                        if (opening) focusManager.clearFocus()
                    },
                    onAttachClick = { state = state.copy(attachOpen = true) },
                    onAttachLayout = { rect ->
                        if (attachAnchor != rect) attachAnchor = rect
                    },
                    onSaveDraft = { saveDraft() },
                    onClear = {
                        state = state.afterClear()
                        selection = TextRange(0)
                    },
                    onPublish = { publish() },
                )
            }
            if (state.headerMenuOpen) {
                val anchor = composeHeaderMenuAnchorRect(
                    windowWidthPx = windowWidthPx,
                    density = density.density,
                    statusTopPx = statusTopPx,
                )
                val placement = composeMenuAnchorLayout(
                    anchor = anchor,
                    windowWidthPx = windowWidthPx,
                    density = density.density,
                )
                ComposeHeaderMenuOverlay(
                    placement = placement,
                    strings = strings,
                    onDismiss = { state = state.copy(headerMenuOpen = false) },
                    onAction = { action ->
                        state = state.copy(headerMenuOpen = false)
                        when (action) {
                            ComposeHeaderMenuAction.DRAFTS -> {
                                draftsScopeModeId = state.modeId
                                drafts = if (isFixture) {
                                    fixtureDrafts.list(state.communityId)
                                } else {
                                    emptyList()
                                }
                                draftsLoading = !isFixture
                                state = state.copy(draftsOpen = true)
                            }
                            ComposeHeaderMenuAction.SAVE -> saveDraft()
                            ComposeHeaderMenuAction.CLEAR -> {
                                state = state.afterClear()
                                selection = TextRange(0)
                            }
                        }
                    },
                )
            }
            if (state.attachOpen) {
                val anchor = attachAnchor
                if (anchor != null) {
                    ComposeAttachMenuOverlay(
                        anchor = anchor,
                        strings = strings,
                        onDismiss = { state = state.copy(attachOpen = false) },
                        onPickPhoto = {
                            state = state.copy(attachOpen = false)
                            launchPhotoPicker()
                        },
                        onPickVideo = {
                            state = state.copy(attachOpen = false)
                            launchVideoPicker()
                        },
                    )
                }
            }
            if (state.emojiOpen) {
                ComposeEmojiOverlay(
                    navBottom = navBottom,
                    strings = strings,
                    onPickEmoji = { emoji ->
                        val result = insertComposeEmoji(
                            text = state.text,
                            emoji = emoji,
                            selectionStart = selection.start,
                            selectionEnd = selection.end,
                        )
                        state = state.copy(text = result.text)
                        selection = TextRange(result.cursor)
                    },
                    onDismiss = { state = state.copy(emojiOpen = false) },
                )
            }
            if (state.draftsOpen) {
                ComposeDraftsSheet(
                    strings = strings,
                    tabs = tabs,
                    scopeModeId = draftsScopeModeId,
                    activeScopeModeId = state.modeId,
                    activeDraftUuid = state.activeDraftUuid,
                    drafts = drafts,
                    loading = draftsLoading,
                    statusTop = statusTop,
                    navBottom = navBottom,
                    onScopeChange = { modeId ->
                        if (modeId != draftsScopeModeId) {
                            draftsScopeModeId = modeId
                            if (isFixture) {
                                drafts = fixtureDrafts.list(composeModeCommunityId(modeId))
                                draftsLoading = false
                            } else {
                                drafts = emptyList()
                                draftsLoading = true
                            }
                        }
                    },
                    onClose = { state = state.copy(draftsOpen = false) },
                    onSelect = { draft, scopeId ->
                        val next = state.afterSelectDraft(draft, scopeId)
                        state = next
                        selection = TextRange(next.text.length)
                    },
                    onCreate = { scopeId -> createDraft(scopeId) },
                    onRename = { draft, label -> renameDraft(draft, label) },
                    onDelete = { draft -> deleteDraft(draft) },
                )
            }
        }
    }
}

@Composable
private fun ComposeTopBlock(
    title: String,
    tabs: List<ComposeTab>,
    activeModeId: String,
    statusTop: Dp,
    strings: FloraStrings,
    onBack: () -> Unit,
    onMore: () -> Unit,
    onSelectMode: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.bg)
            .padding(top = statusTop + sPx(15).dp)
            .padding(horizontal = sPx(15).dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = sPx(45).dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            ComposeHeaderIconButton(
                icon = "chevron-back",
                iconSize = 24,
                label = strings.get("mobile.common.back"),
                shiftXDp = -1f / 3f,
                shiftYDp = -1f / 3f,
                onClick = onBack,
            )
            Text(
                text = title,
                modifier = Modifier
                    .weight(1f)
                    .padding(start = sPx(15).dp),
                style = rnTextStyle(
                    fontSize = 22,
                    weight = FontWeight.Light,
                    color = palette.whiteTemplate,
                    letterSpacing = 0.88,
                    lineHeight = 28,
                    includeFontPadding = false,
                    lineHeightStyle = LineHeightStyle(
                        LineHeightStyle.Alignment.Center,
                        LineHeightStyle.Trim.None,
                    ),
                ),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            ComposeHeaderIconButton(
                icon = "ellipsis-vertical",
                iconSize = 22,
                label = strings.get("mobile.common.menu"),
                shiftXDp = -1f / 3f,
                shiftYDp = 0f,
                onClick = onMore,
            )
        }
        Spacer(Modifier.height(sPx(5).dp))
        ComposeModeTabs(
            tabs = tabs,
            activeId = activeModeId,
            onSelect = onSelectMode,
        )
    }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(1.dp)
            .background(palette.overlay(0.08f)),
    )
}

@Composable
private fun ComposeHeaderIconButton(
    icon: String,
    iconSize: Int,
    label: String,
    shiftXDp: Float,
    shiftYDp: Float,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val shiftX = with(density) { shiftXDp.dp.toPx() }
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .size(sPx(45).dp)
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        Ionicon(
            name = icon,
            size = sPx(iconSize).sp,
            color = palette.gray,
            modifier = Modifier.graphicsLayer {
                translationX = shiftX
                translationY = shiftY
            },
        )
    }
}

/**
 * RN `ComposeModeTabs`: horizontal 35 dp scroll track, 24 dp padded tabs with
 * 15/15 light labels and a 2 dp greenLight capsule sliding under the active tab
 * with `floraMotion.baseMs`.
 */
@Composable
internal fun ComposeModeTabs(
    tabs: List<ComposeTab>,
    activeId: String,
    onSelect: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val scroll = rememberScrollState()
    val layouts = remember(tabs) { mutableStateMapOf<String, ComposeTabLayout>() }
    val indicatorLeft = remember(tabs) { Animatable(0f) }
    val indicatorWidth = remember(tabs) { Animatable(0f) }
    var positioned by remember(tabs) { mutableStateOf(false) }
    val indicatorHeightPx = with(density) { sPx(2).dp.roundToPx() }
    val activeLayout = layouts[activeId]
    LaunchedEffect(activeLayout, tabs) {
        val target = activeLayout ?: return@LaunchedEffect
        if (!positioned) {
            indicatorLeft.snapTo(target.leftPx)
            indicatorWidth.snapTo(target.widthPx)
            positioned = true
        } else {
            coroutineScope {
                launch {
                    indicatorLeft.animateTo(
                        targetValue = target.leftPx,
                        animationSpec = tween(durationMillis = FloraMotion.BASE_MS),
                    )
                }
                launch {
                    indicatorWidth.animateTo(
                        targetValue = target.widthPx,
                        animationSpec = tween(durationMillis = FloraMotion.BASE_MS),
                    )
                }
            }
        }
    }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(sPx(35).dp)
            .clipToBounds(),
    ) {
        Row(
            modifier = Modifier
                .horizontalScroll(scroll)
                .height(sPx(35).dp)
                .selectableGroup(),
        ) {
            Box(modifier = Modifier.height(sPx(35).dp)) {
                Row(modifier = Modifier.height(sPx(35).dp)) {
                    tabs.forEach { tab ->
                        ComposeModeTab(
                            tab = tab,
                            active = tab.id == activeId,
                            onClick = { onSelect(tab.id) },
                            onLayout = { layout -> layouts[tab.id] = layout },
                        )
                    }
                }
                Box(
                    modifier = Modifier
                        .align(Alignment.BottomStart)
                        .offset {
                            IntOffset(x = indicatorLeft.value.roundToInt(), y = 0)
                        }
                        .layout { measurable, constraints ->
                            val widthPx = indicatorWidth.value.roundToInt().coerceAtLeast(1)
                            val placeable = measurable.measure(
                                Constraints.fixed(widthPx, indicatorHeightPx),
                            )
                            layout(widthPx, indicatorHeightPx) { placeable.place(0, 0) }
                        }
                        .clip(RoundedCornerShape(999.dp))
                        .background(palette.greenLight),
                )
            }
        }
    }
}

@Composable
private fun ComposeModeTab(
    tab: ComposeTab,
    active: Boolean,
    onClick: () -> Unit,
    onLayout: (ComposeTabLayout) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .height(sPx(35).dp)
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .selectable(
                selected = active,
                interactionSource = interaction,
                indication = null,
                role = Role.Tab,
                onClick = onClick,
            )
            .onGloballyPositioned { coordinates ->
                onLayout(
                    ComposeTabLayout(
                        leftPx = coordinates.positionInParent().x,
                        widthPx = coordinates.size.width.toFloat(),
                    ),
                )
            }
            .padding(horizontal = sPx(24).dp),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .height(sPx(15).dp)
                .clipToBounds(),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                text = tab.label,
                modifier = Modifier
                    .wrapContentHeight(unbounded = true, align = Alignment.CenterVertically)
                    .rnTrimTrailingTrackingPx(),
                style = rnTextStyle(
                    fontSize = 15,
                    weight = FontWeight.Light,
                    color = if (active) palette.greenLight else palette.gray,
                    letterSpacing = 0.45,
                    lineHeight = 15,
                    includeFontPadding = false,
                ),
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun ComposePostCard(
    author: ComposeAuthor,
    text: String,
    selection: TextRange,
    placeholder: String,
    counterLabel: String,
    error: String?,
    images: List<ComposeMediaItem>,
    video: ComposeMediaItem?,
    strings: FloraStrings,
    onTextChange: (String) -> Unit,
    onSelectionChange: (TextRange) -> Unit,
    onRemoveImage: (Int) -> Unit,
    onRemoveVideo: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val inputLineHeightPx = with(density) { (ComposeInputLineHeightDp * density.density).roundToInt() }
    val inputLineHeightSp = with(density) { inputLineHeightPx.toSp() }
    val inputStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.grayLight,
        letterSpacing = 0.45,
        includeFontPadding = false,
        lineHeightStyle = LineHeightStyle(
            LineHeightStyle.Alignment.Top,
            LineHeightStyle.Trim.None,
        ),
    ).copy(lineHeight = inputLineHeightSp)
    val placeholderStyle = inputStyle.copy(color = palette.gray)
    val inputMinHeight = sPx(ComposeInputMinHeightDp).dp

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(
                start = sPx(15).dp,
                end = sPx(15).dp,
                top = sPx(30).dp,
                bottom = sPx(32).dp,
            ),
    ) {
        FeedAvatar(author.initials)
        // RN cardRow gap 20 dp + contentColumn marginLeft contentNudgeX -5 dp.
        Spacer(Modifier.width(sPx(15).dp))
        Column(modifier = Modifier.weight(1f)) {
            ComposeAuthorHeader(author)
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = sPx(5).dp, end = sPx(10).dp),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(bottom = sPx(15).dp),
                ) {
                    BasicTextField(
                        value = TextFieldValue(
                            text = text,
                            selection = selection.coercedToLength(text.length),
                        ),
                        onValueChange = { next ->
                            onTextChange(next.text)
                            onSelectionChange(
                                next.selection.coercedToLength(
                                    clampComposeContent(next.text).length,
                                ),
                            )
                        },
                        modifier = Modifier
                            .fillMaxWidth()
                            .heightIn(min = inputMinHeight),
                        textStyle = inputStyle,
                        singleLine = false,
                        cursorBrush = SolidColor(palette.greenLight),
                        decorationBox = { innerTextField ->
                            Box(modifier = Modifier.fillMaxWidth()) {
                                if (text.isEmpty()) {
                                    Text(text = placeholder, style = placeholderStyle)
                                }
                                innerTextField()
                            }
                        },
                    )
                }
                ComposeMediaPreview(
                    images = images,
                    video = video,
                    strings = strings,
                    onRemoveImage = onRemoveImage,
                    onRemoveVideo = onRemoveVideo,
                )
                Text(
                    text = counterLabel,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = sPx(5).dp),
                    style = rnTextStyle(
                        fontSize = 12,
                        weight = FontWeight.Light,
                        color = palette.gray,
                        textAlign = TextAlign.End,
                    ),
                    textAlign = TextAlign.End,
                    maxLines = 1,
                )
                if (!error.isNullOrEmpty()) {
                    Text(
                        text = error,
                        modifier = Modifier.padding(top = sPx(5).dp),
                        style = rnTextStyle(
                            fontSize = 14,
                            weight = FontWeight.Light,
                            color = palette.error,
                        ),
                    )
                }
            }
        }
    }
}

@Composable
private fun ComposeAuthorHeader(author: ComposeAuthor) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val authorStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.whiteTemplate,
        letterSpacing = 0.45,
        lineHeight = 20,
        includeFontPadding = false,
    )
    val handleStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Light,
        color = palette.gray,
        letterSpacing = 0.45,
        lineHeight = 20,
        includeFontPadding = false,
    )
    val authorShiftPx = with(density) { (AuthorTranslateYDp + AuthorCompensationDp).dp.toPx() }
    val lineHeightPx = with(density) { sPx(20).dp.toPx() }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(sPx(45).dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(top = sPx(5).dp),
            verticalAlignment = Alignment.Top,
        ) {
            Text(
                text = author.label,
                modifier = Modifier
                    .graphicsLayer { translationY = authorShiftPx }
                    .layout { measurable, constraints ->
                        val placeable = measurable.measure(constraints)
                        layout(placeable.width, lineHeightPx.toInt()) {
                            placeable.place(0, 0)
                        }
                    }
                    .rnTrimTrailingTrackingPx(),
                style = authorStyle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (author.showHandle && author.username.isNotEmpty()) {
                Spacer(Modifier.width(sPx(13).dp))
                Text(
                    text = feedFormatAtHandle(author.username),
                    modifier = Modifier
                        .graphicsLayer { translationY = authorShiftPx }
                        .layout { measurable, constraints ->
                            val placeable = measurable.measure(constraints)
                            layout(placeable.width, lineHeightPx.toInt()) {
                                placeable.place(0, 0)
                            }
                        },
                    style = handleStyle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun ComposeToolbar(
    emojiOpen: Boolean,
    canPublish: Boolean,
    publishing: Boolean,
    canSaveDraft: Boolean,
    savingDraft: Boolean,
    strings: FloraStrings,
    navBottom: Dp,
    onToggleEmoji: () -> Unit,
    onAttachClick: () -> Unit,
    onAttachLayout: (Rect) -> Unit,
    onSaveDraft: () -> Unit,
    onClear: () -> Unit,
    onPublish: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = maxOf(navBottom, sPx(8).dp)),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = sPx(5).dp, vertical = sPx(5).dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(sPx(2).dp),
        ) {
            Box(
                modifier = Modifier.onGloballyPositioned { coordinates ->
                    onAttachLayout(coordinates.boundsInRoot())
                },
            ) {
                ComposeToolbarIconButton(
                    icon = "attach-outline",
                    iconSize = 24,
                    tint = palette.gray,
                    label = strings.get("mobile.compose.attach"),
                    onClick = onAttachClick,
                )
            }
            ComposeToolbarIconButton(
                icon = if (emojiOpen) "keypad-outline" else "happy-outline",
                iconSize = 24,
                tint = if (emojiOpen) palette.greenLight else palette.gray,
                label = strings.get("mobile.compose.emoji"),
                onClick = onToggleEmoji,
            )
            Spacer(Modifier.weight(1f))
            ComposeToolbarIconButton(
                icon = "save-outline",
                iconSize = 22,
                tint = palette.gray,
                label = strings.get("mobile.compose.save_draft"),
                enabled = canSaveDraft && !savingDraft,
                dimWhenDisabled = true,
                spinner = savingDraft,
                shiftYDp = -1f / 3f,
                onClick = onSaveDraft,
            )
            ComposeToolbarIconButton(
                icon = "trash-outline",
                iconSize = 22,
                tint = palette.gray,
                label = strings.get("mobile.compose.clear"),
                shiftYDp = -1f / 3f,
                onClick = onClear,
            )
            ComposePublishButton(
                canPublish = canPublish,
                publishing = publishing,
                label = strings.get("mobile.common.publish"),
                onClick = onPublish,
            )
        }
    }
}

@Composable
private fun ComposeToolbarIconButton(
    icon: String,
    iconSize: Int,
    tint: Color,
    label: String,
    enabled: Boolean = true,
    dimWhenDisabled: Boolean = false,
    spinner: Boolean = false,
    shiftYDp: Float = 0f,
    onClick: () -> Unit,
) {
    val density = LocalDensity.current
    val shiftY = with(density) { shiftYDp.dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    // RN multiplies the view opacity into the icon paint, so the dimmed glyph
    // blends once over the surface instead of through an offscreen layer.
    val effectiveTint = if (!enabled && dimWhenDisabled) tint.copy(alpha = 0.4f) else tint
    Box(
        modifier = Modifier
            .size(sPx(44).dp)
            .graphicsLayer { alpha = if (pressed && enabled) 0.72f else 1f }
            .clickable(
                enabled = enabled,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label },
        contentAlignment = Alignment.Center,
    ) {
        if (spinner) {
            CircularProgressIndicator(
                color = effectiveTint.copy(alpha = 0.4f),
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
        } else {
            Ionicon(
                name = icon,
                size = sPx(iconSize).sp,
                color = effectiveTint,
                modifier = Modifier.graphicsLayer { translationY = shiftY },
            )
        }
    }
}

@Composable
private fun ComposePublishButton(
    canPublish: Boolean,
    publishing: Boolean,
    label: String,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val textShiftY = with(density) { (-1f / 3f).dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = RoundedCornerShape(sPx(10).dp)
    // RN view opacity multiplies each draw (background, text): keep the same
    // per-primitive alpha instead of dimming a composited layer.
    val opacity = when {
        !canPublish -> 0.4f
        pressed -> 0.72f
        else -> 1f
    }
    Box(modifier = Modifier.padding(end = sPx(5).dp)) {
        Box(
            modifier = Modifier
                .heightIn(min = sPx(36).dp)
                .clip(shape)
                .background(palette.overlay(0.14f * opacity))
                .clickable(
                    enabled = canPublish,
                    interactionSource = interaction,
                    indication = null,
                    role = Role.Button,
                    onClick = onClick,
                )
                .semantics { contentDescription = label }
                .padding(horizontal = sPx(14).dp),
            contentAlignment = Alignment.Center,
        ) {
            if (publishing) {
                CircularProgressIndicator(
                    color = palette.greenLight.copy(alpha = opacity),
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(sPx(20).dp),
                )
            } else {
                Text(
                    text = label,
                    modifier = Modifier
                        .graphicsLayer { translationY = textShiftY }
                        .rnTrimTrailingTrackingPx(),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = palette.greenLight.copy(alpha = opacity),
                        letterSpacing = 0.4,
                        subpixel = true,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}

/**
 * RN `DropdownMenuOverlay` modal of the compose ⋮ button: a transparent
 * full-screen backdrop closes on tap (no dim) and the panel sits 8 dp below
 * the button, aligned to the window end edge.
 */
@Composable
private fun ComposeHeaderMenuOverlay(
    placement: ComposeMenuPlacement,
    strings: FloraStrings,
    onDismiss: () -> Unit,
    onAction: (ComposeHeaderMenuAction) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val closeLabel = strings.get("mobile.common.close_menu")
    val shape = RoundedCornerShape(sPx(12).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = closeLabel },
        )
        Column(
            modifier = Modifier
                .align(Alignment.TopEnd)
                .offset {
                    IntOffset(
                        x = -placement.rightPx.roundToInt(),
                        y = placement.topPx.roundToInt(),
                    )
                }
                .widthIn(min = sPx(180).dp)
                .width(IntrinsicSize.Max)
                .clip(shape)
                .background(palette.popoverInset)
                .border(1.dp, palette.popoverDivider, shape)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {},
                )
                .padding(horizontal = 1.dp, vertical = sPx(6).dp + 1.dp),
        ) {
            composeHeaderMenuItems().forEach { item ->
                ComposeHeaderMenuRow(
                    item = item,
                    strings = strings,
                    onClick = { onAction(item.action) },
                )
            }
        }
    }
}

@Composable
private fun ComposeHeaderMenuRow(
    item: ComposeHeaderMenuItem,
    strings: FloraStrings,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val iconShiftY = with(density) { (-1f / 3f).dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val label = strings.get(item.labelKey)
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label }
            .padding(horizontal = sPx(14).dp, vertical = sPx(12).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(12).dp),
    ) {
        Ionicon(
            name = item.icon,
            size = sPx(18).sp,
            color = palette.gray,
            modifier = Modifier.graphicsLayer { translationY = iconShiftY },
        )
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = palette.whiteTemplate,
            ),
            maxLines = 1,
        )
    }
}

/**
 * RN `DropdownMenuOverlay` of the compose attach button: transparent
 * full-screen backdrop plus the popover panel 8 dp above the anchor, aligned
 * to the anchor start edge (min width 160 dp).
 */
@Composable
private fun ComposeAttachMenuOverlay(
    anchor: Rect,
    strings: FloraStrings,
    onDismiss: () -> Unit,
    onPickPhoto: () -> Unit,
    onPickVideo: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val gapPx = with(density) { COMPOSE_MENU_GAP_BELOW_DP.dp.toPx() }
    val closeLabel = strings.get("mobile.common.close_menu")
    val shape = RoundedCornerShape(sPx(12).dp)
    Box(modifier = Modifier.fillMaxSize()) {
        Box(
            modifier = Modifier
                .matchParentSize()
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    role = Role.Button,
                    onClick = onDismiss,
                )
                .semantics { contentDescription = closeLabel },
        )
        Layout(
            modifier = Modifier.fillMaxSize(),
            content = {
                Column(
                    modifier = Modifier
                        .widthIn(min = sPx(160).dp)
                        .width(IntrinsicSize.Max)
                        .clip(shape)
                        .background(palette.popoverInset)
                        .border(1.dp, palette.popoverDivider, shape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {},
                        )
                        .padding(horizontal = 1.dp, vertical = sPx(6).dp + 1.dp),
                ) {
                    ComposeAttachMenuRow(
                        icon = "image-outline",
                        label = strings.get("mobile.common.photo"),
                        onClick = onPickPhoto,
                    )
                    ComposeAttachMenuRow(
                        icon = "videocam-outline",
                        label = strings.get("mobile.common.video"),
                        onClick = onPickVideo,
                    )
                }
            },
        ) { measurables, constraints ->
            val placeable = measurables.first().measure(
                Constraints(
                    minWidth = 0,
                    minHeight = 0,
                    maxWidth = constraints.maxWidth,
                    maxHeight = constraints.maxHeight,
                ),
            )
            val x = anchor.left.roundToInt()
                .coerceIn(0, maxOf(0, constraints.maxWidth - placeable.width))
            val y = (anchor.top - gapPx - placeable.height).roundToInt().coerceAtLeast(0)
            layout(constraints.maxWidth, constraints.maxHeight) {
                placeable.place(x, y)
            }
        }
    }
}

@Composable
private fun ComposeAttachMenuRow(
    icon: String,
    label: String,
    onClick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val iconShiftY = with(density) { (-1f / 3f).dp.toPx() }
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (pressed) 0.72f else 1f }
            .clickable(
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .semantics { contentDescription = label }
            .padding(horizontal = sPx(14).dp, vertical = sPx(12).dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(12).dp),
    ) {
        Ionicon(
            name = icon,
            size = sPx(20).sp,
            color = palette.greenLight,
            modifier = Modifier.graphicsLayer { translationY = iconShiftY },
        )
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 15,
                weight = FontWeight.Light,
                color = palette.whiteTemplate,
            ),
            maxLines = 1,
        )
    }
}

private fun TextRange.coercedToLength(length: Int): TextRange {
    val clampedStart = start.coerceIn(0, length)
    val clampedEnd = end.coerceIn(clampedStart, length)
    return TextRange(clampedStart, clampedEnd)
}

private fun newComposeMediaId(): String = UUID.randomUUID().toString()

private fun queryDisplayName(resolver: ContentResolver, uri: Uri): String? =
    runCatching {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (!cursor.moveToFirst()) return@use null
            val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            if (index >= 0) cursor.getString(index)?.takeIf { it.isNotBlank() } else null
        }
    }.getOrNull()

/** Known content size in bytes, or null when the provider does not report it. */
private fun queryFileSize(resolver: ContentResolver, uri: Uri): Long? =
    runCatching {
        resolver.openAssetFileDescriptor(uri, "r")?.use { descriptor ->
            descriptor.length.takeIf { it >= 0L }
        }
    }.getOrNull()
