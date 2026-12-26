package social.flora.mobile.feature.communities

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.feature.auth.RnStackHeader
import social.flora.mobile.feature.feed.FeedAlertDialog
import social.flora.mobile.feature.feed.FeedAvatar
import social.flora.mobile.feature.feed.feedCommunityInitials
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `dangerBtn` border `rgba(246, 168, 168, 0.5)` and label `#f6a8a8`. */
private val DangerTextColor = Color(0xFFF6A8A8)
private val DangerBorderColor = Color(0xFFF6A8A8).copy(alpha = 0.5f)

/**
 * RN `community-settings/[slug].tsx` replica: native stack header «Настройки
 * сообщества», sections «Основное» (avatar, name, slug), «Приватность» (public
 * switch), «Сохранить изменения» and «Опасная зона» (name-confirmed delete).
 * Fixtures mirror `community_settings` (owner Flora Studio),
 * `community_settings_no_access` (member) and `community_settings_loading`;
 * the real path loads the community by slug through [CommunitiesApi].
 */
@Composable
fun CommunitySettingsScreen(runtime: FloraRuntime, route: FloraRoute) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = CommunitiesFixture.isSettingsFixture(fixture)
    val slugParam = route.param(FloraDeepLinks.PARAM_SLUG)?.trim().orEmpty()
    val slug = if (fixtureMode) {
        slugParam.ifEmpty { CommunitiesFixture.FloraSlug }
    } else {
        communityRouteSlug(slugParam)
    }
    val api = remember(runtime) { CommunitiesApi(runtime.apiClient) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val statusTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()

    val initialCommunity = remember(fixture, slug) {
        if (fixtureMode) CommunitiesFixture.settingsCommunity(fixture) else null
    }
    var community by remember(fixture, slug) { mutableStateOf(initialCommunity) }
    var loading by remember(fixture, slug) {
        mutableStateOf(
            if (fixtureMode) fixture == FloraShellFixture.CommunitySettingsLoading else true,
        )
    }
    var draft by remember(fixture, slug) {
        mutableStateOf(initialCommunity?.let { communitySettingsDraftFromProfile(it) })
    }
    var saveBusy by remember(fixture, slug) { mutableStateOf(false) }
    var saveError by remember(fixture, slug) { mutableStateOf<String?>(null) }
    var avatarBusy by remember(fixture, slug) { mutableStateOf(false) }
    var avatarPreview by remember(fixture, slug) { mutableStateOf<androidx.compose.ui.graphics.ImageBitmap?>(null) }
    var avatarAlert by remember(fixture, slug) { mutableStateOf<String?>(null) }
    var deleteConfirmName by remember(fixture, slug) { mutableStateOf("") }
    var deleteBusy by remember(fixture, slug) { mutableStateOf(false) }
    var deleteError by remember(fixture, slug) { mutableStateOf<String?>(null) }

    LaunchedEffect(fixture, slug) {
        if (fixtureMode) {
            val model = CommunitiesFixture.settingsCommunity(fixture)
            community = model
            draft = model?.let { communitySettingsDraftFromProfile(it) }
            loading = fixture == FloraShellFixture.CommunitySettingsLoading
            return@LaunchedEffect
        }
        loading = true
        val loaded = api.getBySlug(slug)
        community = loaded
        draft = loaded?.let { communitySettingsDraftFromProfile(it) }
        loading = false
    }

    val picker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        avatarBusy = true
        scope.launch {
            val bitmap = withContext(Dispatchers.IO) { decodeCommunityAvatarBitmap(context, uri) }
            if (bitmap == null) {
                avatarAlert = strings.get("mobile.profile.avatar_upload_error")
            } else {
                avatarPreview = bitmap.asImageBitmap()
            }
            avatarBusy = false
        }
    }

    fun pickAvatar() {
        if (avatarBusy || community == null) return
        runCatching {
            picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }.onFailure {
            avatarAlert = strings.get("mobile.profile.avatar_pick_error")
        }
    }

    fun updateDraft(next: CommunitySettingsDraft) {
        draft = next
        saveError = null
    }

    fun save() {
        val current = community ?: return
        val currentDraft = draft ?: return
        if (saveBusy || !communitySettingsDraftHasChanges(currentDraft, current)) return
        val validationKey = validateCommunitySettingsDraft(currentDraft)
        if (validationKey != null) {
            saveError = strings.get(validationKey)
            return
        }
        saveBusy = true
        saveError = null
        val oldSlug = current.slug
        if (fixtureMode) {
            val payload = communitySettingsDraftToPayload(currentDraft)
            val updated = current.copy(
                name = payload.name,
                slug = payload.slug,
                isPrivate = payload.isPrivate,
                role = CommunityRole.OWNER,
            )
            community = updated
            CommunitiesFixture.createdCommunity = updated
            if (updated.slug != oldSlug) {
                saveBusy = false
                runtime.navigator.navigate(
                    FloraRoute(
                        FloraSurface.COMMUNITY,
                        mapOf(FloraDeepLinks.PARAM_SLUG to updated.slug),
                    ),
                    replace = true,
                )
            } else {
                draft = communitySettingsDraftFromProfile(updated)
                saveBusy = false
            }
            return
        }
        scope.launch {
            when (val result = api.update(current.communityId, currentDraft)) {
                is CommunityUpdateResult.Updated -> {
                    val updated = mergeUpdatedCommunity(result.community)
                    community = updated
                    if (updated.slug != oldSlug) {
                        saveBusy = false
                        runtime.navigator.navigate(
                            FloraRoute(
                                FloraSurface.COMMUNITY,
                                mapOf(FloraDeepLinks.PARAM_SLUG to updated.slug),
                            ),
                            replace = true,
                        )
                    } else {
                        draft = communitySettingsDraftFromProfile(updated)
                        saveBusy = false
                    }
                }

                is CommunityUpdateResult.Failed -> {
                    saveError = strings.get(result.errorKey)
                    saveBusy = false
                }
            }
        }
    }

    fun deleteCommunity() {
        val current = community ?: return
        if (deleteBusy) return
        if (!communityDeleteConfirmMatches(deleteConfirmName, current.name)) {
            deleteError = strings.get("mobile.community_settings.name_mismatch")
            return
        }
        deleteBusy = true
        deleteError = null
        if (fixtureMode) {
            deleteBusy = false
            runtime.navigator.navigate(FloraRoute(FloraSurface.COMMUNITIES), replace = true)
            return
        }
        scope.launch {
            if (api.delete(current.communityId)) {
                deleteBusy = false
                runtime.navigator.navigate(FloraRoute(FloraSurface.COMMUNITIES), replace = true)
            } else {
                deleteError = strings.get("mobile.community_settings.delete_error")
                deleteBusy = false
            }
        }
    }

    FloraSurfaceScaffold(
        surface = FloraSurface.COMMUNITY_SETTINGS,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            Column(modifier = Modifier.fillMaxSize()) {
                RnStackHeader(
                    title = strings.get("mobile.shell.title.community_settings"),
                    onBack = { runtime.navigator.back() },
                )
                val current = community
                val currentDraft = draft
                when {
                    loading -> CommunitySettingsLoadingView(statusTop = statusTop)
                    current == null || current.role != CommunityRole.OWNER -> CommunitySettingsNoAccess(
                        statusTop = statusTop,
                        strings = strings,
                        onBack = { runtime.navigator.back() },
                    )

                    currentDraft == null -> CommunitySettingsLoadingView(statusTop = statusTop)
                    else -> CommunitySettingsContent(
                        community = current,
                        draft = currentDraft,
                        strings = strings,
                        saveBusy = saveBusy,
                        saveError = saveError,
                        avatarBusy = avatarBusy,
                        avatarPreview = avatarPreview,
                        deleteConfirmName = deleteConfirmName,
                        deleteBusy = deleteBusy,
                        deleteError = deleteError,
                        navBottom = navBottom,
                        onPickAvatar = { pickAvatar() },
                        onDraftChange = { updateDraft(it) },
                        onSave = { save() },
                        onDeleteConfirmChange = { value ->
                            deleteConfirmName = value
                            deleteError = null
                        },
                        onDelete = { deleteCommunity() },
                    )
                }
            }

            // React Navigation header elevation shadow sits above the screen content.
            Box(
                modifier = Modifier
                    .align(Alignment.TopCenter)
                    .offset(y = statusTop + 56.dp)
                    .fillMaxWidth()
                    .height((5f / 3f).dp)
                    .background(Color.Black.copy(alpha = 0.1f)),
            )

            val alertMessage = avatarAlert
            if (alertMessage != null) {
                FeedAlertDialog(
                    title = strings.get("mobile.profile.avatar"),
                    message = alertMessage,
                    confirmLabel = strings.get("mobile.common.close"),
                    onDismiss = { avatarAlert = null },
                )
            }
        }
    }
}

@Composable
private fun CommunitySettingsLoadingView(statusTop: androidx.compose.ui.unit.Dp) {
    val palette = LocalFloraPalette.current
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .padding(top = statusTop),
        contentAlignment = Alignment.Center,
    ) {
        CircularProgressIndicator(
            color = palette.greenLight,
            strokeWidth = 2.dp,
            modifier = Modifier.size(sPx(20).dp),
        )
    }
}

@Composable
private fun CommunitySettingsNoAccess(
    statusTop: androidx.compose.ui.unit.Dp,
    strings: FloraStrings,
    onBack: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .padding(top = statusTop, start = sPx(15).dp, end = sPx(15).dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
        ) {
            Text(
                text = strings.get("mobile.community_settings.no_access"),
                modifier = Modifier.fillMaxWidth(),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Normal,
                    color = palette.error,
                    textAlign = TextAlign.Center,
                ),
            )
            val shape = RoundedCornerShape(sPx(8).dp)
            Box(
                modifier = Modifier
                    .graphicsLayer { alpha = if (pressed) 0.85f else 1f }
                    .clip(shape)
                    .border(1.dp, palette.border, shape)
                    .clickable(
                        interactionSource = interaction,
                        indication = null,
                        role = Role.Button,
                        onClick = onBack,
                    )
                    .padding(horizontal = sPx(30).dp + 1.dp, vertical = sPx(15).dp + 1.dp),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = strings.get("mobile.common.back"),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = palette.text,
                    ),
                    maxLines = 1,
                )
            }
        }
    }
}

@Composable
private fun CommunitySettingsContent(
    community: CommunityItem,
    draft: CommunitySettingsDraft,
    strings: FloraStrings,
    saveBusy: Boolean,
    saveError: String?,
    avatarBusy: Boolean,
    avatarPreview: androidx.compose.ui.graphics.ImageBitmap?,
    deleteConfirmName: String,
    deleteBusy: Boolean,
    deleteError: String?,
    navBottom: androidx.compose.ui.unit.Dp,
    onPickAvatar: () -> Unit,
    onDraftChange: (CommunitySettingsDraft) -> Unit,
    onSave: () -> Unit,
    onDeleteConfirmChange: (String) -> Unit,
    onDelete: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val hasChanges = communitySettingsDraftHasChanges(draft, community)
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .verticalScroll(rememberScrollState())
            .padding(start = sPx(15).dp, end = sPx(15).dp, top = sPx(15).dp)
            .padding(bottom = navBottom + sPx(15).dp * 2),
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        SettingsSection(title = strings.get("mobile.community_settings.section_main")) {
            AvatarRow(
                name = draft.name,
                busy = avatarBusy,
                preview = avatarPreview,
                strings = strings,
                onPick = onPickAvatar,
            )
            SettingsField(label = strings.get("mobile.community_settings.name")) {
                SettingsInput(
                    value = draft.name,
                    placeholder = strings.get("mobile.community_settings.name_placeholder"),
                    onValueChange = { value ->
                        val capped = if (value.length > MAX_COMMUNITY_NAME_LENGTH) {
                            value.take(MAX_COMMUNITY_NAME_LENGTH)
                        } else {
                            value
                        }
                        onDraftChange(draft.copy(name = capped))
                    },
                )
            }
            SettingsField(label = strings.get("mobile.community_settings.slug")) {
                SettingsInput(
                    value = draft.slug,
                    placeholder = strings.get("mobile.community_settings.slug_placeholder"),
                    onValueChange = { value -> onDraftChange(draft.copy(slug = value)) },
                )
                if (!hasOnlyCommunitySlugChars(draft.slug) && draft.slug.trim().isNotEmpty()) {
                    Text(
                        text = strings.get("mobile.communities.slug_format"),
                        style = rnTextStyle(
                            fontSize = 12,
                            weight = FontWeight.Normal,
                            color = palette.textMuted,
                        ),
                    )
                }
            }
        }

        SettingsSection(title = strings.get("mobile.community_settings.section_privacy")) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                ) {
                    Text(
                        text = strings.get("mobile.community_settings.public"),
                        style = rnTextStyle(
                            fontSize = 15,
                            weight = FontWeight.Normal,
                            color = palette.text,
                            subpixel = true,
                        ),
                        maxLines = 1,
                    )
                    Text(
                        text = strings.get("mobile.community_settings.public_description"),
                        modifier = Modifier.rnSmallLineShift(),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.textMuted,
                            lineHeight = 18,
                        ).copy(lineBreak = LineBreak.Paragraph),
                    )
                }
                RnSwitch(
                    checked = !draft.isPrivate,
                    onCheckedChange = { isPublic ->
                        onDraftChange(draft.copy(isPrivate = !isPublic))
                    },
                    trackChecked = palette.accent,
                    trackUnchecked = palette.border,
                    thumbChecked = palette.text,
                    thumbUnchecked = palette.text,
                )
            }
        }

        if (saveError != null) {
            Text(
                text = saveError,
                modifier = Modifier.fillMaxWidth(),
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.Normal,
                    color = palette.error,
                    textAlign = TextAlign.Center,
                ),
            )
        }

        SettingsActionButton(
            label = strings.get("mobile.community_settings.save"),
            enabled = hasChanges && !saveBusy,
            busy = saveBusy,
            busyColor = palette.text,
            container = palette.accentDark,
            contentColor = palette.text,
            borderColor = null,
            backdrop = palette.bg,
            onClick = onSave,
        )

        SettingsSection(title = strings.get("mobile.community_settings.section_danger")) {
            Text(
                text = strings.get("mobile.community_settings.danger_hint"),
                modifier = Modifier.rnSmallLineShift(),
                style = rnTextStyle(
                    fontSize = 13,
                    weight = FontWeight.Normal,
                    color = palette.textMuted,
                    lineHeight = 18,
                ).copy(lineBreak = LineBreak.Paragraph),
            )
            SettingsField(label = strings.get("mobile.community_settings.confirm_name")) {
                SettingsInput(
                    value = deleteConfirmName,
                    placeholder = community.name,
                    onValueChange = onDeleteConfirmChange,
                )
            }
            if (deleteError != null) {
                Text(
                    text = deleteError,
                    modifier = Modifier.fillMaxWidth(),
                    style = rnTextStyle(
                        fontSize = 14,
                        weight = FontWeight.Normal,
                        color = palette.error,
                        textAlign = TextAlign.Center,
                    ),
                )
            }
            SettingsActionButton(
                label = strings.get("mobile.community_settings.delete"),
                enabled = !deleteBusy && communityDeleteConfirmMatches(deleteConfirmName, community.name),
                busy = deleteBusy,
                busyColor = DangerTextColor,
                container = Color.Transparent,
                contentColor = DangerTextColor,
                borderColor = DangerBorderColor,
                backdrop = palette.surface,
                onClick = onDelete,
            )
        }
    }
}

@Composable
private fun SettingsSection(
    title: String,
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(12).dp)
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(palette.surface)
            .border(1.dp, palette.border, shape)
            // RN border-box: the 1 dp border sits inside the 15 dp padding.
            .padding(sPx(15).dp + 1.dp),
        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        Text(
            text = title,
            style = rnTextStyle(
                fontSize = 16,
                weight = FontWeight.SemiBold,
                color = palette.text,
            ),
        )
        content()
    }
}

@Composable
private fun SettingsField(
    label: String,
    content: @Composable () -> Unit,
) {
    val palette = LocalFloraPalette.current
    Column(
        modifier = Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(sPx(5).dp * 2),
    ) {
        Text(
            text = label,
            style = rnTextStyle(
                fontSize = 13,
                weight = FontWeight.Light,
                color = palette.textMuted,
            ),
            maxLines = 1,
        )
        content()
    }
}

@Composable
private fun SettingsInput(
    value: String,
    placeholder: String,
    onValueChange: (String) -> Unit,
) {
    val palette = LocalFloraPalette.current
    val shape = RoundedCornerShape(sPx(8).dp)
    val inputStyle: TextStyle = rnTextStyle(
        fontSize = 15,
        weight = FontWeight.Normal,
        color = palette.text,
    )
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(palette.bg)
            .border(1.dp, palette.border, shape)
            .padding(horizontal = sPx(12).dp + 1.dp, vertical = sPx(5).dp * 2 + 1.dp),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (value.isEmpty()) {
            Text(
                text = placeholder,
                style = inputStyle.copy(color = palette.textMuted),
                maxLines = 1,
            )
        }
        BasicTextField(
            value = value,
            onValueChange = onValueChange,
            singleLine = true,
            interactionSource = interaction,
            textStyle = inputStyle,
            cursorBrush = SolidColor(palette.greenLight),
            modifier = Modifier.fillMaxWidth(),
        )
    }
}

@Composable
private fun AvatarRow(
    name: String,
    busy: Boolean,
    preview: androidx.compose.ui.graphics.ImageBitmap?,
    strings: FloraStrings,
    onPick: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val density = LocalDensity.current
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val avatarSize = sPx(60)
    val initials = remember(name) { feedCommunityInitials(name) }
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .graphicsLayer { alpha = if (pressed) 0.85f else 1f }
            .clickable(
                enabled = !busy,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onPick,
            )
            .semantics { contentDescription = strings.get("mobile.community_settings.change_avatar") },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
    ) {
        if (preview != null) {
            Image(
                bitmap = preview,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier
                    .size(avatarSize.dp)
                    .clip(CircleShape),
            )
        } else {
            FeedAvatar(initials = initials, avatarSizeDp = avatarSize)
        }
        Text(
            text = strings.get(
                if (busy) "mobile.common.loading" else "mobile.community_settings.change_avatar",
            ),
            modifier = Modifier
                .graphicsLayer { translationY = with(density) { (-1f / 3f).dp.toPx() } }
                .rnTrimTrailingTrackingPx(),
            style = rnTextStyle(
                fontSize = 14,
                weight = FontWeight.Light,
                color = palette.greenLight,
            ),
            maxLines = 1,
        )
    }
}

@Composable
private fun SettingsActionButton(
    label: String,
    enabled: Boolean,
    busy: Boolean,
    busyColor: Color,
    container: Color,
    contentColor: Color,
    borderColor: Color?,
    backdrop: Color,
    onClick: () -> Unit,
) {
    val interaction = remember { MutableInteractionSource() }
    val pressed by interaction.collectIsPressedAsState()
    val shape = RoundedCornerShape(sPx(8).dp)
    val alpha = when {
        !enabled -> 0.5f
        pressed -> 0.85f
        else -> 1f
    }
    // RN quantizes the View opacity to the 8-bit paint alpha; composite each
    // layer over its backdrop so the glyph AA matches the RN frame exactly.
    val paintAlpha = (alpha * 255f).toInt().coerceIn(0, 255)
    val bg = if (container.alpha > 0f) compositeOver(container, backdrop, paintAlpha) else null
    val border = borderColor?.let { compositeOver(it, backdrop, paintAlpha) }
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .then(if (bg != null) Modifier.background(bg) else Modifier)
            .then(
                if (border != null) Modifier.border(1.dp, border, shape) else Modifier,
            )
            .clickable(
                enabled = enabled,
                interactionSource = interaction,
                indication = null,
                role = Role.Button,
                onClick = onClick,
            )
            .padding(vertical = sPx(14).dp + if (borderColor != null) 1.dp else 0.dp),
        contentAlignment = Alignment.Center,
    ) {
        if (busy) {
            CircularProgressIndicator(
                color = busyColor,
                strokeWidth = 2.dp,
                modifier = Modifier.size(sPx(20).dp),
            )
        } else {
            Text(
                text = label,
                style = rnTextStyle(
                    fontSize = 14,
                    weight = FontWeight.SemiBold,
                    color = contentColor.copy(alpha = contentColor.alpha * alpha),
                ),
                maxLines = 1,
            )
        }
    }
}

/** Composites [src] (with its own alpha times [viewAlpha255]) over [dst] in 8-bit sRGB. */
private fun compositeOver(src: Color, dst: Color, viewAlpha255: Int): Color {
    val srcAlpha = (src.alpha * 255f).roundToInt().coerceIn(0, 255)
    val effective = (srcAlpha * viewAlpha255.coerceIn(0, 255) + 127) / 255
    val inv = 255 - effective
    fun channel(s: Float, d: Float): Float {
        val si = (s * 255f).roundToInt().coerceIn(0, 255)
        val di = (d * 255f).roundToInt().coerceIn(0, 255)
        return ((si * effective + di * inv + 127) / 255) / 255f
    }
    return Color(
        red = channel(src.red, dst.red),
        green = channel(src.green, dst.green),
        blue = channel(src.blue, dst.blue),
        alpha = 1f,
    )
}

private fun decodeCommunityAvatarBitmap(context: Context, uri: Uri): Bitmap? = runCatching {
    val resolver = context.contentResolver
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
    var sample = 1
    val maxSide = maxOf(bounds.outWidth, bounds.outHeight)
    while (maxSide / sample > 512) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
}.getOrNull()
