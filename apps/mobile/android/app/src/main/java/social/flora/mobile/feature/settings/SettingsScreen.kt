package social.flora.mobile.feature.settings

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.FloraThemeId
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.LocalFloraStrings
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.app.FloraScreenProvider
import social.flora.mobile.app.FloraScreenRegistry
import social.flora.mobile.app.LocalFloraThemeCrossfade
import social.flora.mobile.feature.auth.signOutFailedKey
import social.flora.mobile.feature.shell.LocalFloraShellMenu
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraSurfaceScaffold
import social.flora.ui.FloraTabBar
import social.flora.ui.FloraTab

/**
 * RN `(tabs)/settings/index.tsx` replica: top bar «Настройки» with discard /
 * save actions, section chip strip and the horizontal section pager. The
 * split surfaces `settings`, `settings_account` and `settings_customization`
 * share this screen with their initial section; the remaining five sections
 * keep an empty page body for step 14b.
 */
@Composable
fun SettingsScreen(
    runtime: FloraRuntime,
    route: FloraRoute,
    surface: FloraSurface,
) {
    val strings = LocalFloraStrings.current
    val palette = LocalFloraPalette.current
    val menu = LocalFloraShellMenu.current
    val fixture = LocalFloraShellFixture.current
    val fixtureMode = SettingsFixture.isFixtureMode(fixture)
    val crossfade = LocalFloraThemeCrossfade.current
    val api = remember(runtime) { SettingsApi(runtime.apiClient) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val navBottom = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val listPaddingBottom = sPx(59).dp + maxOf(navBottom, sPx(8).dp) + sPx(15).dp

    val initialSection = remember(surface, route) {
        val fallback = initialSettingsSection(surface)
        if (surface == FloraSurface.SETTINGS) {
            parseSettingsSectionId(route.param("section"), fallback)
        } else {
            fallback
        }
    }
    var activeSection by remember(fixture, surface, initialSection) {
        mutableStateOf(initialSection)
    }

    var me by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) {
                if (fixture == FloraShellFixture.SettingsSecurity) {
                    SettingsFixture.securityMe()
                } else {
                    SettingsFixture.me()
                }
            } else {
                SettingsMe()
            },
        )
    }
    var draft by remember(fixture) { mutableStateOf(accountDraftFromMe(me)) }
    var baseline by remember(fixture) { mutableStateOf(accountDraftFromMe(me)) }
    var avatarPending by remember(fixture) { mutableStateOf<SettingsAvatarPendingKind?>(null) }
    var avatarPreview by remember(fixture) { mutableStateOf<ImageBitmap?>(null) }
    var themeDraft by remember(fixture) {
        mutableStateOf(SettingsFixture.initialThemeDraft(fixture, runtime.theme.value))
    }
    var feed by remember(fixture) {
        mutableStateOf(if (fixtureMode) SettingsFixture.feed() else defaultFeedSettings())
    }
    var feedBaseline by remember(fixture) {
        mutableStateOf(if (fixtureMode) SettingsFixture.feed() else defaultFeedSettings())
    }
    var privacy by remember(fixture) {
        mutableStateOf(if (fixtureMode) SettingsFixture.privacy() else defaultPrivacySettings())
    }
    var privacyBaseline by remember(fixture) {
        mutableStateOf(if (fixtureMode) SettingsFixture.privacy() else defaultPrivacySettings())
    }
    var notifications by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) SettingsFixture.notifications() else defaultNotificationsSettings(),
        )
    }
    var notificationsBaseline by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) SettingsFixture.notifications() else defaultNotificationsSettings(),
        )
    }
    var securityStatus by remember(fixture) {
        mutableStateOf(
            if (fixtureMode) SettingsFixture.securityStatus() else SettingsSecurityStatus(),
        )
    }
    var confirmKind by remember(fixture) { mutableStateOf(SettingsFixture.initialConfirm(fixture)) }
    var alertKind by remember(fixture) { mutableStateOf<SettingsAlertKind?>(null) }
    var saving by remember { mutableStateOf(false) }
    var saveError by remember { mutableStateOf<String?>(null) }
    var saveSuccess by remember { mutableStateOf<String?>(null) }
    var localError by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(fixtureMode, surface) {
        if (fixtureMode) return@LaunchedEffect
        val fetched = api.getMe()
        if (fetched != null && !settingsDirty(draft, baseline, avatarPending) && !themeDraft.dirty) {
            me = fetched
            val next = accountDraftFromMe(fetched)
            draft = next
            baseline = next
        }
    }

    LaunchedEffect(fixtureMode) {
        if (fixtureMode) return@LaunchedEffect
        val status = api.getSecurityStatus()
        if (status != null) securityStatus = status
        val fetchedFeed = api.getFeedSettings()
        if (fetchedFeed != null && settingsFeedDraftEqual(feed, feedBaseline)) {
            feed = fetchedFeed
            feedBaseline = fetchedFeed
        }
        val fetchedPrivacy = api.getPrivacySettings()
        if (fetchedPrivacy != null && settingsPrivacyDraftEqual(privacy, privacyBaseline)) {
            privacy = fetchedPrivacy
            privacyBaseline = fetchedPrivacy
        }
    }

    val latestThemeDraft by rememberUpdatedState(themeDraft)
    val latestSaving by rememberUpdatedState(saving)
    DisposableEffect(Unit) {
        onDispose {
            val latest = latestThemeDraft
            if (latest.preview != null && !latestSaving) {
                runtime.setTheme(latest.saved)
            }
        }
    }

    val accountDirty = !accountDraftEqual(draft, baseline) || avatarPending != null
    val feedDirty = !settingsFeedDraftEqual(feed, feedBaseline)
    val privacyDirty = !settingsPrivacyDraftEqual(privacy, privacyBaseline)
    val notificationsDirty = !settingsNotificationsDraftEqual(notifications, notificationsBaseline)
    val dirty = accountDirty || themeDraft.dirty || feedDirty || privacyDirty || notificationsDirty
    val serverHasAvatar = !me.avatarUuid.isNullOrBlank()

    val picker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickVisualMedia(),
    ) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        localError = null
        scope.launch {
            val bitmap = withContext(Dispatchers.IO) { decodeSettingsAvatarBitmap(context, uri) }
            if (bitmap == null) {
                localError = strings.get("mobile.profile.avatar_upload_error")
            } else {
                avatarPreview = bitmap.asImageBitmap()
                avatarPending = SettingsAvatarPendingKind.UPLOAD
                saveSuccess = null
            }
        }
    }

    fun requestAvatar() {
        localError = null
        runCatching {
            picker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
        }.onFailure {
            localError = strings.get("mobile.profile.avatar_pick_error")
        }
    }

    fun requestDeleteAvatar() {
        localError = null
        if (avatarPending == SettingsAvatarPendingKind.UPLOAD) {
            avatarPending = null
            avatarPreview = null
            return
        }
        if (!canDeleteAvatar(serverHasAvatar, avatarPending)) return
        alertKind = SettingsAlertKind.DELETE_AVATAR
    }

    fun requestLogout() {
        localError = null
        alertKind = SettingsAlertKind.LOGOUT
    }

    fun applySelectedTheme(): Boolean {
        val target = themeDraft.effective
        if (target == runtime.theme.value) return false
        runtime.setTheme(target)
        return true
    }

    fun applyThemeTransition() {
        if (fixtureMode || crossfade == null) {
            applySelectedTheme()
            return
        }
        if (themeDraft.effective == runtime.theme.value) return
        crossfade.transition { applySelectedTheme() }
    }

    fun selectTheme(themeId: FloraThemeId) {
        val next = themeDraft.select(themeId)
        if (next == themeDraft) return
        themeDraft = next
        applyThemeTransition()
        saveError = null
        saveSuccess = null
        localError = null
    }

    fun requestSave() {
        val next = settingsConfirmForSave(dirty, saving) ?: return
        saveError = null
        saveSuccess = null
        localError = null
        confirmKind = next
    }

    fun requestDiscard() {
        val next = settingsConfirmForDiscard(dirty, saving) ?: return
        saveError = null
        saveSuccess = null
        localError = null
        confirmKind = next
    }

    fun dismissConfirm() {
        if (saving) return
        confirmKind = settingsConfirmForDismiss(confirmKind, saving)
        saveError = null
        saveSuccess = null
        localError = null
    }

    fun applyDiscard() {
        if (saving) return
        draft = baseline
        avatarPending = null
        avatarPreview = null
        feed = feedBaseline
        privacy = privacyBaseline
        notifications = notificationsBaseline
        val nextTheme = themeDraft.discard()
        themeDraft = nextTheme
        applyThemeTransition()
        confirmKind = null
        saveError = null
        saveSuccess = null
        localError = null
    }

    fun confirmSave() {
        saveError = null
        saveSuccess = null
        val accountChanged = !accountDraftEqual(draft, baseline) || avatarPending != null
        val feedChanged = !settingsFeedDraftEqual(feed, feedBaseline)
        val privacyChanged = !settingsPrivacyDraftEqual(privacy, privacyBaseline)
        val notificationsChanged =
            !settingsNotificationsDraftEqual(notifications, notificationsBaseline)
        val anyDraftChanged = accountChanged || feedChanged || privacyChanged || notificationsChanged
        if (!anyDraftChanged && !themeDraft.dirty) {
            confirmKind = null
            return
        }
        if (accountChanged) {
            val validationKey = validateAccountDraft(draft)
            if (validationKey != null) {
                saveError = strings.get(validationKey)
                return
            }
        }
        if (fixtureMode) {
            if (accountChanged) {
                val savedDraft = SettingsAccountDraft(
                    displayName = draft.displayName.trim(),
                    username = normalizeSettingsUsername(draft.username),
                    birthDate = draft.birthDate.trim(),
                    status = draft.status.trim(),
                )
                draft = savedDraft
                baseline = savedDraft
                avatarPending = null
                avatarPreview = null
            }
            if (feedChanged) feedBaseline = feed
            if (privacyChanged) privacyBaseline = privacy
            if (notificationsChanged) {
                val normalized = normalizeNotificationsDraft(notifications)
                notifications = normalized
                notificationsBaseline = normalized
            }
            themeDraft = themeDraft.commit()
            confirmKind = null
            saveSuccess = if (anyDraftChanged) {
                strings.get("mobile.settings.saved")
            } else {
                null
            }
            return
        }
        saving = true
        scope.launch {
            var ok = true
            var errorKey: String? = null
            try {
                if (avatarPending == SettingsAvatarPendingKind.REMOVE) {
                    if (!api.deleteAvatar()) {
                        ok = false
                        errorKey = "mobile.profile.avatar_delete_error"
                    }
                }
                if (ok && !accountDraftEqual(draft, baseline)) {
                    val updated = api.updateProfile(
                        displayName = draft.displayName.trim(),
                        username = normalizeSettingsUsername(draft.username),
                        status = draft.status.trim(),
                        birthDate = draft.birthDate.trim(),
                    )
                    if (updated != null) {
                        me = updated
                        val next = accountDraftFromMe(updated)
                        draft = next
                        baseline = next
                    } else {
                        ok = false
                        errorKey = "mobile.settings.save_error"
                    }
                }
                if (ok && feedChanged) {
                    val updated = api.updateFeedSettings(feed)
                    if (updated != null) {
                        feed = updated
                        feedBaseline = updated
                    } else {
                        ok = false
                        errorKey = "mobile.settings.save_error"
                    }
                }
                if (ok && privacyChanged) {
                    val updated = api.updatePrivacySettings(privacy)
                    if (updated != null) {
                        privacy = updated
                        privacyBaseline = updated
                    } else {
                        ok = false
                        errorKey = "mobile.settings.save_error"
                    }
                }
                if (ok && notificationsChanged) {
                    val normalized = normalizeNotificationsDraft(notifications)
                    notifications = normalized
                    notificationsBaseline = normalized
                }
            } catch (_: Exception) {
                ok = false
                errorKey = "mobile.settings.save_error"
            }
            if (ok) {
                avatarPending = null
                avatarPreview = null
                themeDraft = themeDraft.commit()
                saving = false
                confirmKind = null
                saveSuccess = strings.get("mobile.settings.saved")
            } else {
                saving = false
                saveError = strings.get(errorKey ?: "mobile.settings.save_error")
            }
        }
    }

    fun confirmAction() {
        when (confirmKind) {
            SettingsConfirmKind.DISCARD -> applyDiscard()
            SettingsConfirmKind.SAVE -> confirmSave()
            null -> Unit
        }
    }

    fun confirmAlert() {
        when (alertKind) {
            SettingsAlertKind.DELETE_AVATAR -> {
                avatarPending = SettingsAvatarPendingKind.REMOVE
                avatarPreview = null
                alertKind = null
                saveSuccess = null
            }

            SettingsAlertKind.LOGOUT -> {
                alertKind = null
                if (fixtureMode) {
                    runtime.navigator.reset(FloraRoute(FloraSurface.LOGIN))
                } else {
                    scope.launch {
                        val outcome = runtime.sessionStore.signOut()
                        val failedKey = signOutFailedKey(outcome)
                        if (failedKey != null) {
                            localError = strings.get(failedKey)
                        } else {
                            runtime.navigator.reset(FloraRoute(FloraSurface.LOGIN))
                        }
                    }
                }
            }

            null -> Unit
        }
    }

    BackHandler(enabled = confirmKind != null || alertKind != null) {
        if (confirmKind != null) {
            dismissConfirm()
        } else {
            alertKind = null
        }
    }

    FloraSurfaceScaffold(
        surface = surface,
        modifier = Modifier.fillMaxSize(),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(palette.bg),
        ) {
            Column(modifier = Modifier.fillMaxSize()) {
                SettingsHeader(
                    strings = strings,
                    canInteract = dirty,
                    saving = saving,
                    onMenu = menu?.let { state -> { state.open() } },
                    onDiscard = { requestDiscard() },
                    onSave = { requestSave() },
                )
                SettingsSectionStrip(
                    strings = strings,
                    selected = activeSection,
                    onSelect = { section -> activeSection = section },
                )
                SettingsPager(
                    activeSection = activeSection,
                    onSelectSection = { section -> activeSection = section },
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) { section ->
                    when (section) {
                        SettingsSectionId.ACCOUNT -> SettingsAccountContent(
                            strings = strings,
                            draft = draft,
                            me = me,
                            avatarPending = avatarPending,
                            avatarPreview = avatarPreview,
                            listPaddingBottom = listPaddingBottom,
                            error = localError,
                            success = saveSuccess,
                            onChangeAvatar = { requestAvatar() },
                            onDeleteAvatar = { requestDeleteAvatar() },
                            onLogout = { requestLogout() },
                            onDraftChange = { next ->
                                draft = next
                                localError = null
                                saveSuccess = null
                            },
                        )

                        SettingsSectionId.CUSTOMIZATION -> SettingsCustomizationContent(
                            strings = strings,
                            selectedTheme = themeDraft.effective,
                            listPaddingBottom = listPaddingBottom,
                            onSelectTheme = { themeId -> selectTheme(themeId) },
                        )

                        SettingsSectionId.FEED -> SettingsFeedContent(
                            strings = strings,
                            draft = feed,
                            listPaddingBottom = listPaddingBottom,
                            saveError = saveError,
                            saveSuccess = saveSuccess,
                            fixtureMode = fixtureMode,
                            api = api,
                            onDraftChange = { next ->
                                feed = next
                                saveError = null
                                saveSuccess = null
                                localError = null
                            },
                        )

                        SettingsSectionId.NOTIFICATIONS -> SettingsNotificationsContent(
                            strings = strings,
                            draft = notifications,
                            listPaddingBottom = listPaddingBottom,
                            saveError = saveError,
                            saveSuccess = saveSuccess,
                            fixtureMode = fixtureMode,
                            onDraftChange = { next ->
                                notifications = next
                                saveError = null
                                saveSuccess = null
                                localError = null
                            },
                        )

                        SettingsSectionId.PRIVACY -> SettingsPrivacyContent(
                            strings = strings,
                            draft = privacy,
                            listPaddingBottom = listPaddingBottom,
                            saveError = saveError,
                            saveSuccess = saveSuccess,
                            fixtureMode = fixtureMode,
                            api = api,
                            onDraftChange = { next ->
                                privacy = next
                                saveError = null
                                saveSuccess = null
                                localError = null
                            },
                        )

                        SettingsSectionId.SECURITY -> SettingsSecurityContent(
                            strings = strings,
                            me = me,
                            status = securityStatus,
                            listPaddingBottom = listPaddingBottom,
                            fixtureMode = fixtureMode,
                            api = api,
                            onMeUpdated = { next -> me = next },
                            onAccountDeleted = {
                                if (!fixtureMode) {
                                    scope.launch {
                                        val outcome = runtime.sessionStore.signOut(
                                            wipeLocalMaterial = true,
                                        )
                                        val failedKey = signOutFailedKey(outcome)
                                        if (failedKey != null) {
                                            localError = strings.get(failedKey)
                                        } else {
                                            runtime.navigator.reset(FloraRoute(FloraSurface.LOGIN))
                                        }
                                    }
                                }
                            },
                        )

                        SettingsSectionId.UPDATES -> SettingsUpdatesContent(
                            strings = strings,
                            listPaddingBottom = listPaddingBottom,
                            fixtureMode = fixtureMode,
                        )
                    }
                }
            }

            FloraTabBar(
                selected = null,
                onSelect = { tab: FloraTab -> runtime.navigator.selectTab(tab) },
                modifier = Modifier.align(Alignment.BottomCenter),
            )

            val kind = confirmKind
            if (kind != null) {
                SettingsConfirmDialog(
                    kind = kind,
                    busy = kind == SettingsConfirmKind.SAVE && saving,
                    error = if (kind == SettingsConfirmKind.SAVE) saveError else null,
                    onDismiss = { dismissConfirm() },
                    onConfirm = { confirmAction() },
                )
            }

            when (alertKind) {
                SettingsAlertKind.DELETE_AVATAR -> SettingsAlertDialog(
                    title = strings.get("mobile.settings_account.delete_avatar_title"),
                    message = strings.get("mobile.settings_account.delete_avatar_body"),
                    confirmLabel = strings.get("mobile.common.delete"),
                    danger = true,
                    onDismiss = { alertKind = null },
                    onConfirm = { confirmAlert() },
                )

                SettingsAlertKind.LOGOUT -> SettingsAlertDialog(
                    title = strings.get("mobile.settings_account.logout_title"),
                    message = strings.get("mobile.settings_account.session_hint"),
                    confirmLabel = strings.get("mobile.settings_account.logout_confirm"),
                    danger = true,
                    onDismiss = { alertKind = null },
                    onConfirm = { confirmAlert() },
                )

                null -> Unit
            }
        }
    }
}

@Composable
private fun SettingsPager(
    activeSection: SettingsSectionId,
    onSelectSection: (SettingsSectionId) -> Unit,
    modifier: Modifier = Modifier,
    pageContent: @Composable (SettingsSectionId) -> Unit,
) {
    val configuration = LocalConfiguration.current
    val density = LocalDensity.current
    val pageWidth = configuration.screenWidthDp.dp
    val pageWidthPx = with(density) { pageWidth.roundToPx() }
    val initialIndex = SettingsSectionId.ALL.indexOf(activeSection).coerceAtLeast(0)
    val scrollState = rememberScrollState(initial = initialIndex * pageWidthPx)
    val lastIndex = SettingsSectionId.ALL.lastIndex

    LaunchedEffect(activeSection, pageWidthPx) {
        if (pageWidthPx <= 0) return@LaunchedEffect
        val index = SettingsSectionId.ALL.indexOf(activeSection).coerceAtLeast(0)
        val target = index * pageWidthPx
        if (scrollState.value != target && !scrollState.isScrollInProgress) {
            scrollState.animateScrollTo(target)
        }
    }

    LaunchedEffect(scrollState.isScrollInProgress, pageWidthPx) {
        if (scrollState.isScrollInProgress || pageWidthPx <= 0) return@LaunchedEffect
        val page = ((scrollState.value + pageWidthPx / 2) / pageWidthPx).coerceIn(0, lastIndex)
        val target = page * pageWidthPx
        if (scrollState.value != target) {
            scrollState.animateScrollTo(target)
        }
        val section = SettingsSectionId.ALL[page]
        if (section != activeSection) {
            onSelectSection(section)
        }
    }

    BoxWithConstraints(modifier = modifier.fillMaxWidth()) {
        val pageHeight = maxHeight
        Row(
            modifier = Modifier
                .horizontalScroll(scrollState)
                .width(pageWidth * SettingsSectionId.ALL.size)
                .height(pageHeight),
        ) {
            SettingsSectionId.ALL.forEach { section ->
                Box(
                    modifier = Modifier
                        .width(pageWidth)
                        .fillMaxHeight(),
                ) {
                    pageContent(section)
                }
            }
        }
    }
}

private fun decodeSettingsAvatarBitmap(context: Context, uri: Uri): Bitmap? = runCatching {
    val resolver = context.contentResolver
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
    var sample = 1
    val maxSide = maxOf(bounds.outWidth, bounds.outHeight)
    while (maxSide / sample > 512) sample *= 2
    val options = BitmapFactory.Options().apply { inSampleSize = sample }
    resolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) }
}.getOrNull()

/** Registers the eight settings surfaces (14a/14b) on [registry]. */
fun registerSettingsScreens(registry: FloraScreenRegistry) {
    val surfaces = listOf(
        FloraSurface.SETTINGS,
        FloraSurface.SETTINGS_ACCOUNT,
        FloraSurface.SETTINGS_CUSTOMIZATION,
        FloraSurface.SETTINGS_FEED,
        FloraSurface.SETTINGS_NOTIFICATIONS,
        FloraSurface.SETTINGS_PRIVACY,
        FloraSurface.SETTINGS_SECURITY,
        FloraSurface.SETTINGS_UPDATES,
    )
    surfaces.forEach { surface ->
        registry.register(
            surface,
            object : FloraScreenProvider {
                @Composable
                override fun Content(route: FloraRoute, runtime: FloraRuntime) {
                    SettingsScreen(runtime, route, surface)
                }
            },
        )
    }
}
