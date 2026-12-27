package social.flora.mobile.feature.settings

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector1D
import androidx.compose.animation.core.exponentialDecay
import androidx.compose.animation.core.tween
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.max
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.FloraEasing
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
import social.flora.mobile.preload.FloraPreloadKeys
import social.flora.mobile.preload.FloraPreloadTtl
import social.flora.mobile.preload.LocalFloraDataCache
import social.flora.mobile.shell.FloraShellFixture
import social.flora.mobile.shell.LocalFloraShellFixture
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.ui.FloraActivity
import social.flora.ui.FloraActivityReason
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
    val cache = if (fixtureMode) null else LocalFloraDataCache.current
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
    val configuration = LocalConfiguration.current
    val density = LocalDensity.current
    val pageWidth = configuration.screenWidthDp.dp
    val pageWidthPx = with(density) { pageWidth.roundToPx() }
    val pagerController = remember(fixture, surface, initialSection) {
        SettingsPagerController(
            scope = scope,
            initialIndex = SettingsSectionId.ALL.indexOf(initialSection).coerceAtLeast(0),
            initialPageWidthPx = pageWidthPx.toFloat(),
            onCommitSection = { section -> activeSection = section },
        )
    }
    DisposableEffect(pagerController) {
        onDispose { pagerController.dispose() }
    }
    SideEffect {
        pagerController.density = density.density
    }

    var me by remember(fixture) {
        mutableStateOf(
            when {
                fixtureMode -> if (fixture == FloraShellFixture.SettingsSecurity) {
                    SettingsFixture.securityMe()
                } else {
                    SettingsFixture.me()
                }
                else -> cache?.peek<SettingsMe>(FloraPreloadKeys.SETTINGS_ME) ?: SettingsMe()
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
    val seededFeed = remember(fixture) {
        if (fixtureMode) {
            SettingsFixture.feed()
        } else {
            cache?.peek<SettingsFeedDraft>(FloraPreloadKeys.SETTINGS_FEED) ?: defaultFeedSettings()
        }
    }
    var feed by remember(fixture) { mutableStateOf(seededFeed) }
    var feedBaseline by remember(fixture) { mutableStateOf(seededFeed) }
    val seededPrivacy = remember(fixture) {
        if (fixtureMode) {
            SettingsFixture.privacy()
        } else {
            cache?.peek<SettingsPrivacyDraft>(FloraPreloadKeys.SETTINGS_PRIVACY)
                ?: defaultPrivacySettings()
        }
    }
    var privacy by remember(fixture) { mutableStateOf(seededPrivacy) }
    var privacyBaseline by remember(fixture) { mutableStateOf(seededPrivacy) }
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
            when {
                fixtureMode -> SettingsFixture.securityStatus()
                else -> cache?.peek<SettingsSecurityStatus>(FloraPreloadKeys.SETTINGS_SECURITY)
                    ?: SettingsSecurityStatus()
            },
        )
    }
    var confirmKind by remember(fixture) { mutableStateOf(SettingsFixture.initialConfirm(fixture)) }
    var alertKind by remember(fixture) { mutableStateOf<SettingsAlertKind?>(null) }
    var saving by remember { mutableStateOf(false) }
    var saveError by remember { mutableStateOf<String?>(null) }
    var saveSuccess by remember { mutableStateOf<String?>(null) }
    var localError by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(fixtureMode, surface, cache) {
        if (fixtureMode) return@LaunchedEffect
        val fetched = if (cache != null) {
            cache.fetch(FloraPreloadKeys.SETTINGS_ME, FloraPreloadTtl.DEFAULT_MS) { api.getMe() }
        } else {
            api.getMe()
        }
        if (fetched != null && !settingsDirty(draft, baseline, avatarPending) && !themeDraft.dirty) {
            me = fetched
            val next = accountDraftFromMe(fetched)
            draft = next
            baseline = next
        }
    }

    LaunchedEffect(fixtureMode, cache) {
        if (fixtureMode) return@LaunchedEffect
        val status = if (cache != null) {
            cache.fetch(FloraPreloadKeys.SETTINGS_SECURITY, FloraPreloadTtl.DEFAULT_MS) {
                api.getSecurityStatus()
            }
        } else {
            api.getSecurityStatus()
        }
        if (status != null) securityStatus = status
        val fetchedFeed = if (cache != null) {
            cache.fetch(FloraPreloadKeys.SETTINGS_FEED, FloraPreloadTtl.DEFAULT_MS) {
                api.getFeedSettings()
            }
        } else {
            api.getFeedSettings()
        }
        if (fetchedFeed != null && settingsFeedDraftEqual(feed, feedBaseline)) {
            feed = fetchedFeed
            feedBaseline = fetchedFeed
        }
        val fetchedPrivacy = if (cache != null) {
            cache.fetch(FloraPreloadKeys.SETTINGS_PRIVACY, FloraPreloadTtl.DEFAULT_MS) {
                api.getPrivacySettings()
            }
        } else {
            api.getPrivacySettings()
        }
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
                    } else {
                        cache?.invalidate(FloraPreloadKeys.SETTINGS_ME)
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
                        cache?.put(FloraPreloadKeys.SETTINGS_ME, updated)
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
                        cache?.put(FloraPreloadKeys.SETTINGS_FEED, updated)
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
                        cache?.put(FloraPreloadKeys.SETTINGS_PRIVACY, updated)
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
                    onSelect = { section -> pagerController.selectSection(section) },
                    controller = pagerController,
                )
                SettingsPager(
                    controller = pagerController,
                    pageWidth = pageWidth,
                    pageWidthPx = pageWidthPx.toFloat(),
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
                            onMeUpdated = { next ->
                                me = next
                                cache?.put(FloraPreloadKeys.SETTINGS_ME, next)
                                cache?.invalidate(FloraPreloadKeys.SETTINGS_SECURITY)
                            },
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

/**
 * Shared motion state of the settings section chip strip and horizontal pager.
 * Ports the RN `settings/index.tsx` shared values and busy owners: drag offsets,
 * settle/handoff coordination (`FloraSettle` 150..450 ms + `FloraEasing.Open`),
 * release snap via [SettingsPagerMotion.pagerTarget] (220 dp/s) and free strip
 * pan + decay (320 dp/s). All members run on the main thread.
 */
internal class SettingsPagerController(
    private val scope: CoroutineScope,
    initialIndex: Int,
    initialPageWidthPx: Float,
    private val onCommitSection: (SettingsSectionId) -> Unit,
) {
    val owner = Any()

    var pageWidthPx: Float = initialPageWidthPx.coerceAtLeast(0f)
        private set
    var density: Float = 1f

    var pagerOffsetValue by mutableFloatStateOf(
        (initialIndex * pageWidthPx).coerceIn(0f, max(pageWidthPx * SettingsSectionId.ALL.lastIndex, 0f)),
    )
        private set
    var stripOffsetValue by mutableFloatStateOf(0f)
        private set

    var stripFree by mutableStateOf(false)
        private set
    var typicalOffsets by mutableStateOf<List<Float>>(emptyList())
        private set
    var maxStripOffset by mutableStateOf(0f)
        private set

    private var targetIndex = initialIndex.coerceIn(0, SettingsSectionId.ALL.lastIndex)
    private var touchCount = 0
    private var pagerMotion = false
    private var stripMotion = false
    private var stripHandoff = 0
    private var pagerSettleJob: Job? = null
    private var pagerSettleUsesHandoff = false
    private var stripSettleJob: Job? = null
    private var stripDecayJob: Job? = null

    fun updateStripMetrics(typicals: List<Float>, maxOffset: Float) {
        val nextMax = maxOffset.coerceAtLeast(0f)
        if (nextMax != maxStripOffset) {
            maxStripOffset = nextMax
            stripOffsetValue = stripOffsetValue.coerceIn(0f, nextMax)
        }
        if (typicals != typicalOffsets) typicalOffsets = typicals
    }

    fun onPageWidthChanged(widthPx: Float) {
        if (widthPx <= 0f) return
        val changed = widthPx != pageWidthPx
        pageWidthPx = widthPx
        if (!changed) return
        cancelPagerSettle()
        cancelStripSettle(resetToFollow = false)
        cancelStripDecay()
        stripFree = false
        stripHandoff = 0
        setStripMotion(false)
        setPagerMotion(false)
        pagerOffsetValue = clampPagerOffset(targetIndex * widthPx)
    }

    fun selectSection(section: SettingsSectionId) {
        val index = SettingsSectionId.ALL.indexOf(section)
        if (index < 0) return
        val width = pageWidthPx
        if (width <= 0f) {
            onCommitSection(section)
            return
        }
        val targetOffset = index * width
        if (index == targetIndex && abs(pagerOffsetValue - targetOffset) < 1f) return
        targetIndex = index
        setPagerMotion(true)
        cancelPagerSettle()
        cancelStripSettle(resetToFollow = true)
        cancelStripDecay()
        setStripMotion(false)
        stripFree = true
        stripHandoff = 0
        val stripTarget = typicalOffsets.getOrNull(index) ?: stripOffsetValue
        launchStripSettle(targetOffset = stripTarget, withHandoff = true)
        launchPagerSettle(
            targetOffset = targetOffset,
            fingerVelocityPxPerSec = 0f,
            withHandoff = true,
        ) { commitPagerIndex(index, section) }
    }

    fun touchBegin() {
        touchCount += 1
        publishBusy()
    }

    fun stripTouchBegin() {
        cancelStripSettle(resetToFollow = true)
        cancelStripDecay()
        touchCount += 1
        stripMotion = false
        publishBusy()
    }

    fun touchFinalize() {
        touchCount = (touchCount - 1).coerceAtLeast(0)
        publishBusy()
    }

    fun onPagerPanStart(): Float {
        val settleWasHandoff = pagerSettleJob?.isActive == true && pagerSettleUsesHandoff
        cancelPagerSettle()
        if (settleWasHandoff) {
            cancelStripSettle(resetToFollow = true)
            cancelStripDecay()
            stripFree = false
            stripHandoff = 0
            setStripMotion(false)
        } else if (stripFree) {
            cancelStripSettle(resetToFollow = true)
            cancelStripDecay()
            setStripMotion(false)
        }
        return pagerOffsetValue
    }

    fun dragPagerTo(offsetPx: Float) {
        pagerOffsetValue = clampPagerOffset(offsetPx)
    }

    fun onPagerPanEnd(fingerVelocityPxPerSec: Float) {
        val width = pageWidthPx
        if (width <= 0f) {
            setPagerMotion(false)
            return
        }
        setPagerMotion(true)
        val target = SettingsPagerMotion.pagerTarget(
            offsetX = pagerOffsetValue,
            pageWidth = width,
            pageCount = SettingsSectionId.ALL.size,
            fingerVelocityPxPerSec = fingerVelocityPxPerSec,
            density = density,
        )
        val section = SettingsSectionId.ALL.getOrNull(target.index) ?: return
        if (stripFree) {
            stripHandoff = 0
            cancelStripSettle(resetToFollow = false)
            cancelStripDecay()
            setStripMotion(false)
            val stripTarget = typicalOffsets.getOrNull(target.index) ?: stripOffsetValue
            launchStripSettle(targetOffset = stripTarget, withHandoff = true)
            launchPagerSettle(
                targetOffset = target.offset,
                fingerVelocityPxPerSec = fingerVelocityPxPerSec,
                withHandoff = true,
            ) { commitPagerIndex(target.index, section) }
        } else {
            stripFree = false
            launchPagerSettle(
                targetOffset = target.offset,
                fingerVelocityPxPerSec = fingerVelocityPxPerSec,
                withHandoff = false,
            ) {
                stripFree = false
                commitPagerIndex(target.index, section)
            }
        }
    }

    fun onStripPanStart(): Float {
        if (!stripFree) {
            stripOffsetValue = SettingsPagerMotion.followStripOffset(
                scrollXPx = pagerOffsetValue,
                pageWidthPx = pageWidthPx,
                typicalOffsets = typicalOffsets,
            ).coerceIn(0f, maxStripOffset.coerceAtLeast(0f))
        }
        stripFree = true
        return stripOffsetValue
    }

    fun dragStripTo(offsetPx: Float) {
        stripOffsetValue = offsetPx.coerceIn(0f, maxStripOffset.coerceAtLeast(0f))
    }

    fun onStripPanEnd(fingerVelocityPxPerSec: Float) {
        stripFree = true
        if (!SettingsPagerMotion.shouldDecayStrip(fingerVelocityPxPerSec, density)) return
        setStripMotion(true)
        cancelStripDecay()
        val start = stripOffsetValue
        val maxOffset = maxStripOffset
        stripDecayJob = scope.launch {
            val animatable = boundedAnimatable(start, 0f, maxOffset)
            animatable.animateDecay(
                initialVelocity = -fingerVelocityPxPerSec,
                animationSpec = exponentialDecay<Float>(),
            ) {
                stripOffsetValue = value.coerceIn(0f, maxStripOffset)
            }
            stripDecayJob = null
            setStripMotion(false)
        }
    }

    fun dispose() {
        cancelPagerSettle()
        cancelStripSettle(resetToFollow = false)
        cancelStripDecay()
        FloraActivity.clearOwner(owner)
    }

    private fun launchStripSettle(targetOffset: Float, withHandoff: Boolean) {
        stripSettleJob?.cancel()
        stripSettleJob = null
        val start = stripOffsetValue
        val maxOffset = maxStripOffset.coerceAtLeast(0f)
        val clampedTarget = targetOffset.coerceIn(0f, maxOffset)
        val duration = SettingsPagerMotion.stripSettleDurationMs(
            offsetPx = start,
            targetPx = clampedTarget,
            maxOffsetPx = maxOffset,
            density = density,
        )
        if (duration == null) {
            stripOffsetValue = clampedTarget
            if (withHandoff) {
                stripHandoff = stripHandoff or 1
                tryStripFollow()
            }
            return
        }
        stripSettleJob = scope.launch {
            val animatable = boundedAnimatable(start, 0f, maxOffset)
            animatable.animateTo(
                targetValue = clampedTarget,
                animationSpec = tween(
                    durationMillis = duration,
                    easing = FloraEasing.Open,
                ),
            ) {
                stripOffsetValue = value.coerceIn(0f, maxStripOffset)
            }
            stripSettleJob = null
            if (withHandoff) {
                stripHandoff = stripHandoff or 1
                tryStripFollow()
            }
        }
    }

    private fun launchPagerSettle(
        targetOffset: Float,
        fingerVelocityPxPerSec: Float,
        withHandoff: Boolean,
        onFinished: () -> Unit,
    ) {
        pagerSettleJob?.cancel()
        pagerSettleJob = null
        pagerSettleUsesHandoff = withHandoff
        val start = pagerOffsetValue
        val clampedTarget = clampPagerOffset(targetOffset)
        val duration = SettingsPagerMotion.pagerSettleDurationMs(
            offsetPx = start,
            targetPx = clampedTarget,
            pageWidthPx = pageWidthPx,
            velocityPxPerSec = fingerVelocityPxPerSec,
            density = density,
        )
        if (duration == null) {
            pagerOffsetValue = clampedTarget
            pagerSettleUsesHandoff = false
            if (withHandoff) {
                stripHandoff = stripHandoff or 2
                tryStripFollow()
            }
            onFinished()
            return
        }
        pagerSettleJob = scope.launch {
            val animatable = boundedAnimatable(start, 0f, maxPagerOffset())
            animatable.animateTo(
                targetValue = clampedTarget,
                animationSpec = tween(
                    durationMillis = duration,
                    easing = FloraEasing.Open,
                ),
            ) {
                pagerOffsetValue = clampPagerOffset(value)
            }
            pagerSettleJob = null
            pagerSettleUsesHandoff = false
            if (withHandoff) {
                stripHandoff = stripHandoff or 2
                tryStripFollow()
            }
            onFinished()
        }
    }

    private fun maxPagerOffset(): Float =
        max(pageWidthPx * SettingsSectionId.ALL.lastIndex, 0f)

    private fun clampPagerOffset(offsetPx: Float): Float =
        offsetPx.coerceIn(0f, maxPagerOffset())

    private fun commitPagerIndex(index: Int, section: SettingsSectionId) {
        targetIndex = index
        setPagerMotion(false)
        onCommitSection(section)
    }

    private fun cancelPagerSettle() {
        pagerSettleJob?.cancel()
        pagerSettleJob = null
        pagerSettleUsesHandoff = false
    }

    private fun cancelStripSettle(resetToFollow: Boolean) {
        val hadSettle = stripSettleJob?.isActive == true
        stripSettleJob?.cancel()
        stripSettleJob = null
        if (hadSettle && resetToFollow) {
            stripFree = false
            stripHandoff = 0
        }
    }

    private fun cancelStripDecay() {
        stripDecayJob?.cancel()
        stripDecayJob = null
    }

    private fun tryStripFollow() {
        if (stripHandoff == 3) {
            stripFree = false
            stripHandoff = 0
        }
    }

    private fun setPagerMotion(active: Boolean) {
        if (pagerMotion == active) return
        pagerMotion = active
        publishBusy()
    }

    private fun setStripMotion(active: Boolean) {
        if (stripMotion == active) return
        stripMotion = active
        publishBusy()
    }

    private fun publishBusy() {
        FloraActivity.setPagerBusy(
            owner = owner,
            touch = touchCount > 0,
            pager = pagerMotion,
            strip = stripMotion,
        )
    }
}

private fun boundedAnimatable(
    initial: Float,
    lower: Float,
    upper: Float,
): Animatable<Float, AnimationVector1D> {
    val safeUpper = max(upper, lower)
    val animatable = Animatable(initial.coerceIn(lower, safeUpper))
    animatable.updateBounds(lower, safeUpper)
    return animatable
}

/**
 * Reports the vertical scroll state of one settings section page into
 * [FloraActivity] (`drag` while the finger scrolls, `momentum` while a fling
 * runs) — the RN `GestureScrollView` scroll-activity contract.
 */
@Composable
private fun SettingsPageScrollActivity(
    owner: Any,
    content: @Composable () -> Unit,
) {
    val connection = remember(owner) {
        object : NestedScrollConnection {
            override fun onPostScroll(
                consumed: Offset,
                available: Offset,
                source: NestedScrollSource,
            ): Offset {
                if (source == NestedScrollSource.UserInput && consumed.y != 0f) {
                    FloraActivity.set(owner, FloraActivityReason.MOMENTUM, false)
                    FloraActivity.set(owner, FloraActivityReason.DRAG, true)
                }
                return Offset.Zero
            }

            override suspend fun onPreFling(available: Velocity): Velocity {
                FloraActivity.set(owner, FloraActivityReason.DRAG, false)
                FloraActivity.set(
                    owner,
                    FloraActivityReason.MOMENTUM,
                    available.y != 0f,
                )
                return Velocity.Zero
            }

            override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
                FloraActivity.set(owner, FloraActivityReason.MOMENTUM, false)
                return Velocity.Zero
            }
        }
    }
    DisposableEffect(owner) {
        onDispose {
            FloraActivity.set(owner, FloraActivityReason.DRAG, false)
            FloraActivity.set(owner, FloraActivityReason.MOMENTUM, false)
        }
    }
    Box(
        modifier = Modifier
            .fillMaxSize()
            .nestedScroll(connection),
    ) {
        content()
    }
}

@Composable
private fun SettingsPager(
    controller: SettingsPagerController,
    pageWidth: Dp,
    pageWidthPx: Float,
    modifier: Modifier = Modifier,
    pageContent: @Composable (SettingsSectionId) -> Unit,
) {
    val density = LocalDensity.current
    val densityScale = density.density
    val scrollOwners = remember {
        SettingsSectionId.ALL.associateWith { Any() }
    }

    LaunchedEffect(controller, pageWidthPx) {
        controller.onPageWidthChanged(pageWidthPx)
    }

    BoxWithConstraints(
        modifier = modifier
            .fillMaxWidth()
            .clipToBounds()
            .pointerInput(controller, pageWidthPx, densityScale) {
                val activeOffsetPx = SettingsPagerMotion.dpToPx(
                    SettingsPagerMotion.PAGER_AXIS_DP,
                    densityScale,
                )
                val failOffsetPx = SettingsPagerMotion.dpToPx(
                    SettingsPagerMotion.PAGER_FAIL_Y_DP,
                    densityScale,
                )
                awaitEachGesture {
                    val down = awaitFirstDown(
                        requireUnconsumed = false,
                        pass = PointerEventPass.Initial,
                    )
                    controller.touchBegin()
                    val velocityTracker = VelocityTracker()
                    velocityTracker.addPosition(down.uptimeMillis, down.position)
                    val pointerId = down.id
                    var decision = SettingsPagerMotion.PanDecision.PENDING
                    var dragStartOffset = 0f
                    try {
                        while (true) {
                            val event = awaitPointerEvent(PointerEventPass.Initial)
                            val change = event.changes.firstOrNull { it.id == pointerId } ?: break
                            if (!change.pressed) break
                            velocityTracker.addPosition(change.uptimeMillis, change.position)
                            val dx = change.position.x - down.position.x
                            val dy = change.position.y - down.position.y
                            if (decision == SettingsPagerMotion.PanDecision.PENDING) {
                                when (
                                    SettingsPagerMotion.panDecision(
                                        translationX = dx,
                                        translationY = dy,
                                        activeOffsetPx = activeOffsetPx,
                                        failOffsetPx = failOffsetPx,
                                    )
                                ) {
                                    SettingsPagerMotion.PanDecision.ACTIVE -> {
                                        decision = SettingsPagerMotion.PanDecision.ACTIVE
                                        dragStartOffset = controller.onPagerPanStart()
                                    }

                                    SettingsPagerMotion.PanDecision.FAILED -> break
                                    SettingsPagerMotion.PanDecision.PENDING -> Unit
                                }
                            }
                            if (decision == SettingsPagerMotion.PanDecision.ACTIVE) {
                                val maxOffset = SettingsSectionId.ALL.lastIndex * pageWidthPx
                                controller.dragPagerTo(
                                    SettingsPagerMotion.pagerDragOffset(
                                        dragStartOffset = dragStartOffset,
                                        fingerTranslationX = dx,
                                        maxOffset = maxOffset,
                                    ),
                                )
                                change.consume()
                            }
                        }
                        if (decision == SettingsPagerMotion.PanDecision.ACTIVE) {
                            controller.onPagerPanEnd(velocityTracker.calculateVelocity().x)
                        }
                    } finally {
                        controller.touchFinalize()
                    }
                }
            },
    ) {
        val pageHeight = maxHeight
        Row(
            modifier = Modifier
                .graphicsLayer { translationX = -controller.pagerOffsetValue }
                .width(pageWidth * SettingsSectionId.ALL.size)
                .height(pageHeight),
        ) {
            SettingsSectionId.ALL.forEach { section ->
                Box(
                    modifier = Modifier
                        .width(pageWidth)
                        .fillMaxHeight(),
                ) {
                    SettingsPageScrollActivity(
                        owner = scrollOwners.getValue(section),
                        content = { pageContent(section) },
                    )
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
