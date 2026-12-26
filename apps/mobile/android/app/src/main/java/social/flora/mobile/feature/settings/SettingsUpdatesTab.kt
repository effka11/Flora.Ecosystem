package social.flora.mobile.feature.settings

import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import social.flora.design.LocalFloraPalette
import social.flora.design.sPx
import social.flora.i18n.FloraStrings
import social.flora.i18n.format
import social.flora.mobile.app.FloraApkUpdateSync
import social.flora.platform.apk.ApkChannelClient
import social.flora.platform.apk.ApkUpdater
import social.flora.platform.apk.UpdateStateStore
import social.flora.ui.Ionicon
import social.flora.ui.rnTextStyle
import social.flora.ui.rnTrimTrailingTrackingPx

/** RN `FLORA_DOWNLOAD_PAGE_URL` (public download page, not a secret). */
private const val FLORA_DOWNLOAD_PAGE_URL = "https://social.flora-s.net/download"

/**
 * RN `UpdatesSettingsTab`: installed version card with the up-to-date badge,
 * update channel picker, check/download actions and the in-app install
 * toggles. Fixtures keep the deterministic local progress modal; the real
 * path uses the platform APK updater (`:core:platform` `apk` package).
 */
@Composable
internal fun SettingsUpdatesContent(
    strings: FloraStrings,
    listPaddingBottom: Dp,
    fixtureMode: Boolean,
    modifier: Modifier = Modifier,
) {
    val palette = LocalFloraPalette.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val scrollState = rememberScrollState()

    val versionInfo = remember(context) {
        runCatching {
            val info = context.packageManager.getPackageInfo(context.packageName, 0)
            val code = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                info.longVersionCode.toInt()
            } else {
                @Suppress("DEPRECATION")
                info.versionCode
            }
            info.versionName.orEmpty() to code
        }.getOrNull()
    }
    val installedVersion = if (fixtureMode) {
        SettingsFixture.installedVersion()
    } else {
        versionInfo?.first?.takeIf { it.isNotEmpty() } ?: SettingsFixture.installedVersion()
    }
    val installedCode = if (fixtureMode) {
        SettingsFixture.installedVersionCode()
    } else {
        versionInfo?.second ?: SettingsFixture.installedVersionCode()
    }
    val sideload = if (fixtureMode) SettingsFixture.sideloadUpdates() else true

    var latest by remember {
        mutableStateOf(if (fixtureMode) SettingsFixture.latestManifest() else null)
    }
    var latestBusy by remember { mutableStateOf(false) }
    var officiality by remember {
        mutableStateOf<UpdateOfficiality?>(if (fixtureMode) SettingsFixture.officiality() else null)
    }
    var autoUpdate by remember {
        mutableStateOf(
            if (fixtureMode) {
                SettingsFixture.autoUpdate()
            } else {
                UpdateStateStore(context).isAutoUpdateEnabled()
            },
        )
    }
    var hasInstallPerm by remember {
        mutableStateOf(
            if (fixtureMode) {
                SettingsFixture.hasInstallPermission()
            } else {
                ApkUpdater.canRequestPackageInstalls(context)
            },
        )
    }
    var permBusy by remember { mutableStateOf(false) }
    var permDeniedMeta by remember { mutableStateOf(false) }
    var permissionRequested by remember { mutableStateOf(false) }
    var updateChannel by remember {
        mutableStateOf(if (fixtureMode) SettingsFixture.updateChannel() else UpdateChannel.OFFICIAL)
    }
    var channelPickerOpen by remember { mutableStateOf(false) }
    var updating by remember { mutableStateOf(false) }
    var cancelling by remember { mutableStateOf(false) }
    var progress by remember { mutableStateOf<AppUpdateProgress?>(null) }
    var runToken by remember { mutableStateOf(0) }

    suspend fun refreshLatestReal() {
        latestBusy = true
        val fetched = withContext(Dispatchers.IO) {
            runCatching { ApkChannelClient.android(context).fetchLatestUpdateManifest() }
                .getOrNull()
        }
        if (fetched != null) {
            latest = SettingsUpdateManifest(
                version = fetched.version,
                versionCode = fetched.versionCode,
                apkUrl = fetched.apkUrl,
            )
        }
        latestBusy = false
    }

    suspend fun refreshOfficialityReal() {
        officiality = null
        val official = withContext(Dispatchers.IO) {
            runCatching {
                ApkChannelClient.android(context).resolveInstalledBuildOfficiality(
                    installedVersion,
                    installedCode,
                )
            }.getOrNull() ?: false
        }
        officiality = if (official) UpdateOfficiality.OFFICIAL else UpdateOfficiality.UNOFFICIAL
    }

    fun reconcileInstallPermission() {
        val hasPerm = ApkUpdater.canRequestPackageInstalls(context)
        hasInstallPerm = hasPerm
        val store = UpdateStateStore(context)
        if (!hasPerm && store.isAutoUpdateEnabled()) {
            store.setAutoUpdateEnabled(false)
        }
        autoUpdate = hasPerm && store.isAutoUpdateEnabled()
        permBusy = false
    }

    LaunchedEffect(fixtureMode) {
        if (fixtureMode) return@LaunchedEffect
        refreshLatestReal()
        refreshOfficialityReal()
    }

    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(fixtureMode, lifecycleOwner) {
        if (fixtureMode) {
            onDispose {}
        } else {
            val observer = LifecycleEventObserver { _, event ->
                if (event == Lifecycle.Event.ON_RESUME) {
                    reconcileInstallPermission()
                    if (permissionRequested) {
                        permissionRequested = false
                        if (!hasInstallPerm) {
                            permDeniedMeta = true
                        }
                    }
                    if (hasInstallPerm) {
                        permDeniedMeta = false
                    }
                }
            }
            lifecycleOwner.lifecycle.addObserver(observer)
            onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
        }
    }

    fun openUrl(url: String) {
        runCatching {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(url))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            context.startActivity(intent)
        }
    }

    fun closeModal() {
        updating = false
        cancelling = false
        progress = null
    }

    fun handleCancel() {
        if (cancelling) return
        val current = progress
        if (current == null || current.phase == AppUpdatePhase.ERROR || current.phase == AppUpdatePhase.DONE) {
            closeModal()
            return
        }
        cancelling = true
        if (fixtureMode) {
            scope.launch {
                delay(150)
                closeModal()
            }
            return
        }
        runToken += 1
        scope.launch {
            withContext(Dispatchers.IO) {
                runCatching { ApkUpdater.cancelUpdate(context) }
            }
            closeModal()
        }
    }

    fun handleRequestClose() {
        if (cancelling) return
        val current = progress ?: return
        if (current.phase == AppUpdatePhase.ERROR || current.phase == AppUpdatePhase.DONE) {
            closeModal()
        } else {
            handleCancel()
        }
    }

    val updateAvailable = hasUpdateAvailable(latest, installedCode)
    val latestApkUrl = latest?.apkUrl?.trim()?.takeIf { it.isNotEmpty() }
    val primaryMode = updatesPrimaryMode(hasInstallPerm, updateAvailable, latestApkUrl != null)
    val primaryLabel = strings.get(
        updatesPrimaryLabelKey(hasInstallPerm, updateAvailable, latestApkUrl != null),
    )

    fun handlePrimaryClick() {
        if (updating) return
        if (primaryMode == "download" && latestApkUrl != null) {
            openUrl(latestApkUrl)
            return
        }
        updating = true
        cancelling = false
        progress = AppUpdateProgress(AppUpdatePhase.CHECKING)
        if (fixtureMode) {
            scope.launch {
                delay(250)
                if (!updating) return@launch
                progress = AppUpdateProgress(
                    phase = AppUpdatePhase.DONE,
                    message = strings.get("mobile.settings_updates.latest_installed"),
                )
            }
            return
        }
        val run = runToken + 1
        runToken = run
        scope.launch {
            val result = runRealUpdateCheck(
                context = context,
                strings = strings,
                installedCode = installedCode,
                isCancelled = { runToken != run },
                onProgress = { next ->
                    if (runToken == run && updating) {
                        progress = next
                    }
                },
            )
            if (runToken != run || !updating) return@launch
            progress = result
            if (result.phase == AppUpdatePhase.DONE) {
                runCatching { refreshLatestReal() }
                runCatching { refreshOfficialityReal() }
            }
        }
    }

    fun changeInAppUpdates(enabled: Boolean) {
        permDeniedMeta = false
        if (fixtureMode) {
            if (!enabled) {
                hasInstallPerm = false
                return
            }
            if (hasInstallPerm) return
            permDeniedMeta = true
            return
        }
        if (permBusy) return
        if (!enabled && hasInstallPerm) {
            permBusy = true
            val opened = runCatching { ApkUpdater.openInstallPermissionSettings(context) }
                .getOrDefault(false)
            if (!opened) {
                permBusy = false
            }
            return
        }
        if (enabled && !hasInstallPerm) {
            permBusy = true
            val result = runCatching { ApkUpdater.requestInstallPermission(context) }
            if (result.isFailure) {
                permBusy = false
                return
            }
            if (result.getOrDefault(false)) {
                reconcileInstallPermission()
                if (!hasInstallPerm) {
                    permDeniedMeta = true
                }
            } else {
                permissionRequested = true
            }
            return
        }
        reconcileInstallPermission()
    }

    fun changeAutoUpdate(enabled: Boolean) {
        if (fixtureMode) {
            if (!enabled) {
                autoUpdate = false
                return
            }
            if (!hasInstallPerm) {
                autoUpdate = false
                return
            }
            autoUpdate = true
            return
        }
        val store = UpdateStateStore(context)
        if (!enabled) {
            store.setAutoUpdateEnabled(false)
            autoUpdate = false
            return
        }
        val hasPerm = ApkUpdater.canRequestPackageInstalls(context)
        hasInstallPerm = hasPerm
        if (!hasPerm) {
            store.setAutoUpdateEnabled(false)
            autoUpdate = false
            return
        }
        store.setAutoUpdateEnabled(true)
        autoUpdate = store.isAutoUpdateEnabled()
        if (autoUpdate) {
            scope.launch(Dispatchers.IO) {
                runCatching { FloraApkUpdateSync.runCatchUp(context, force = true) }
            }
        }
    }

    val cardShape = RoundedCornerShape(sPx(12).dp)
    val cardPadding = Modifier.padding(
        start = sPx(15).dp * 1.5f + 1.dp,
        end = sPx(15).dp * 1.5f + 1.dp,
        top = sPx(15).dp + 1.dp,
        bottom = sPx(15).dp + 1.dp,
    )

    Box(modifier = modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .verticalScroll(scrollState)
                .padding(
                    start = sPx(15).dp,
                    end = sPx(15).dp,
                    top = sPx(15).dp,
                    bottom = listPaddingBottom,
                ),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = sPx(15).dp),
                verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
            ) {
                Column(
                    modifier = Modifier.fillMaxWidth(),
                    verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                ) {
                    SettingsSectionTitle(strings.get("mobile.settings_updates.version"))
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .heightIn(min = sPx(75).dp)
                                .clip(cardShape)
                                .background(palette.overlay(0.02f))
                                .border(1.dp, palette.overlay(0.08f), cardShape)
                                .then(cardPadding),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(sPx(30).dp),
                        ) {
                            Column(
                                modifier = Modifier.weight(1f),
                                verticalArrangement = Arrangement.spacedBy(sPx(5).dp),
                            ) {
                                SettingsCardTitle(installedVersion)
                                SettingsCardDescription(strings.get(officialityLabelKey(officiality)))
                            }
                            when {
                                latestBusy -> CircularProgressIndicator(
                                    color = palette.greenLight,
                                    strokeWidth = 2.dp,
                                    modifier = Modifier.size(sPx(22).dp),
                                )

                                updateAvailable -> Box(
                                    modifier = Modifier
                                        .padding(start = sPx(5).dp)
                                        .clip(RoundedCornerShape(999.dp))
                                        .background(palette.overlay(0.15f))
                                        .padding(horizontal = sPx(10).dp, vertical = sPx(2).dp),
                                ) {
                                    Text(
                                        text = strings.get(
                                            "mobile.settings_updates.update_available",
                                        ),
                                        modifier = Modifier.rnTrimTrailingTrackingPx(),
                                        style = rnTextStyle(
                                            fontSize = 11,
                                            weight = FontWeight.Normal,
                                            color = palette.greenLight,
                                            subpixel = true,
                                        ),
                                        maxLines = 1,
                                    )
                                }

                                latest != null -> Box(
                                    modifier = Modifier
                                        .graphicsLayer {
                                            translationX = (1f / 3f).dp.toPx()
                                        }
                                        .clip(RoundedCornerShape(999.dp))
                                        .border(
                                            1.dp,
                                            palette.overlay(0.4f),
                                            RoundedCornerShape(999.dp),
                                        )
                                        .padding(
                                            horizontal = sPx(10).dp + 1.dp,
                                            vertical = sPx(2).dp + 1.dp,
                                        ),
                                ) {
                                    Text(
                                        text = strings.get("mobile.settings_updates.up_to_date_badge"),
                                        modifier = Modifier.rnTrimTrailingTrackingPx(),
                                        style = rnTextStyle(
                                            fontSize = 11,
                                            weight = FontWeight.Normal,
                                            color = palette.greenLight,
                                            letterSpacing = 0.2,
                                            subpixel = true,
                                        ),
                                        maxLines = 1,
                                    )
                                }
                            }
                        }

                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clip(cardShape)
                                .background(palette.overlay(0.03f))
                                .border(1.dp, palette.overlay(0.08f), cardShape)
                                .padding(1.dp),
                        ) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .heightIn(min = sPx(60).dp)
                                    .clickable(
                                        interactionSource = remember { MutableInteractionSource() },
                                        indication = null,
                                        role = Role.Button,
                                        onClick = { channelPickerOpen = true },
                                    )
                                    .semantics {
                                        contentDescription = strings.get(
                                            "mobile.settings_updates.choose_channel",
                                        )
                                    }
                                    .padding(
                                        horizontal = sPx(15).dp,
                                        vertical = sPx(15).dp,
                                    ),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(sPx(15).dp),
                            ) {
                                Column(
                                    modifier = Modifier.weight(1f),
                                    verticalArrangement = Arrangement.spacedBy(sPx(2).dp),
                                ) {
                                    Text(
                                        text = strings.get("mobile.settings_updates.channel"),
                                        style = rnTextStyle(
                                            fontSize = 12,
                                            weight = FontWeight.Light,
                                            color = palette.gray,
                                            letterSpacing = 0.36,
                                        ),
                                        maxLines = 1,
                                    )
                                    Text(
                                        text = strings.get(updateChannel.labelKey),
                                        style = rnTextStyle(
                                            fontSize = 15,
                                            weight = FontWeight.Light,
                                            color = palette.whiteTemplate,
                                            letterSpacing = 0.45,
                                        ),
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                                Ionicon(
                                    name = "chevron-forward",
                                    size = sPx(18).sp,
                                    color = palette.gray,
                                )
                            }
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = sPx(15).dp)
                                    .height((1f / 3f).dp)
                                    .background(palette.overlay(0.08f)),
                            )
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(sPx(15).dp),
                                verticalArrangement = Arrangement.spacedBy(sPx(10).dp),
                            ) {
                                val checkShape = RoundedCornerShape(sPx(10).dp)
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .height(sPx(45).dp)
                                        .graphicsLayer {
                                            alpha = if (updating && primaryMode == "check") {
                                                0.72f
                                            } else {
                                                1f
                                            }
                                        }
                                        .clip(checkShape)
                                        .background(palette.greenLight)
                                        .clickable(
                                            interactionSource = remember {
                                                MutableInteractionSource()
                                            },
                                            indication = null,
                                            enabled = !(primaryMode == "check" && updating),
                                            role = Role.Button,
                                            onClick = { handlePrimaryClick() },
                                        )
                                        .semantics { contentDescription = primaryLabel },
                                    contentAlignment = Alignment.Center,
                                ) {
                                    if (primaryMode == "check" && updating) {
                                        CircularProgressIndicator(
                                            color = palette.bg,
                                            strokeWidth = 2.dp,
                                            modifier = Modifier.size(sPx(22).dp),
                                        )
                                    } else {
                                        Text(
                                            text = primaryLabel,
                                            style = rnTextStyle(
                                                fontSize = 14,
                                                weight = FontWeight.Normal,
                                                color = palette.bg,
                                                letterSpacing = 0.42,
                                                subpixel = true,
                                            ),
                                            maxLines = 1,
                                        )
                                    }
                                }
                                Row(
                                    modifier = Modifier
                                        .graphicsLayer {
                                            translationY = (-1f / 3f).dp.toPx()
                                        }
                                        .heightIn(min = sPx(30).dp)
                                        .clickable(
                                            interactionSource = remember {
                                                MutableInteractionSource()
                                            },
                                            indication = null,
                                            role = Role.Button,
                                            onClick = { openUrl(FLORA_DOWNLOAD_PAGE_URL) },
                                        )
                                        .semantics {
                                            contentDescription = strings.get(
                                                "mobile.settings_updates.download_page",
                                            )
                                        }
                                        .padding(vertical = sPx(5).dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(sPx(5).dp),
                                ) {
                                    Text(
                                        text = strings.get("mobile.settings_updates.download_link"),
                                        modifier = Modifier.rnTrimTrailingTrackingPx(),
                                        style = rnTextStyle(
                                            fontSize = 13,
                                            weight = FontWeight.Light,
                                            color = palette.gray,
                                            letterSpacing = 0.39,
                                        ),
                                        maxLines = 1,
                                    )
                                    Ionicon(
                                        name = "open-outline",
                                        size = sPx(15).sp,
                                        color = palette.gray,
                                    )
                                }
                            }
                        }

                        if (updateAvailable && latest?.version != null) {
                            val versionText = buildString {
                                append(latest?.version.orEmpty())
                                val code = latest?.versionCode
                                if (code != null) append(" (").append(code).append(")")
                            }
                            SettingsSectionHint(
                                strings.format(
                                    "mobile.settings_updates.update_available_hint",
                                    "version" to versionText,
                                ),
                            )
                        }
                        if (!sideload) {
                            SettingsSectionHint(
                                strings.get("mobile.settings_updates.no_sideload_hint"),
                            )
                        }
                    }
                }

                if (sideload) {
                    Column(
                        modifier = Modifier.fillMaxWidth(),
                        verticalArrangement = Arrangement.spacedBy(sPx(30).dp),
                    ) {
                        SettingsSectionTitle(strings.get("mobile.settings_updates.install_title"))
                        Column(
                            modifier = Modifier.fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
                        ) {
                            SettingsToggleCard(
                                title = strings.get("mobile.settings_updates.install_updates_title"),
                                description = strings.get("mobile.settings_updates.install_hint"),
                                checked = hasInstallPerm,
                                onCheckedChange = { enabled -> changeInAppUpdates(enabled) },
                                disabled = permBusy,
                                footer = if (permDeniedMeta) {
                                    strings.get("mobile.settings_updates.permission_denied")
                                } else {
                                    null
                                },
                            )
                            SettingsToggleCard(
                                title = strings.get("mobile.settings_updates.background_title"),
                                description = strings.get("mobile.settings_updates.background_hint"),
                                checked = autoUpdate,
                                onCheckedChange = { enabled -> changeAutoUpdate(enabled) },
                                disabled = !hasInstallPerm || permBusy,
                            )
                        }
                    }
                }
            }
        }

        if (channelPickerOpen) {
            SettingsSelectModal(
                title = strings.get("mobile.settings_updates.channel_picker_title"),
                options = UpdateChannel.ALL.map {
                    SettingsSelectOption(it.id, strings.get(it.labelKey))
                },
                value = updateChannel.id,
                onDismiss = { channelPickerOpen = false },
                onSelect = { id ->
                    updateChannel = UpdateChannel.fromId(id)
                    channelPickerOpen = false
                },
            )
        }

        val currentProgress = progress
        if (updating && currentProgress != null) {
            SettingsModal(onDismiss = { handleRequestClose() }) {
                AppUpdateProgressCard(
                    strings = strings,
                    progress = currentProgress,
                    cancelling = cancelling,
                    onClose = { closeModal() },
                    onCancel = { handleCancel() },
                )
            }
        }
    }
}

/** RN `AppUpdateProgressModal` card: phase icon, title, bar/pct, close/cancel. */
@Composable
private fun AppUpdateProgressCard(
    strings: FloraStrings,
    progress: AppUpdateProgress,
    cancelling: Boolean,
    onClose: () -> Unit,
    onCancel: () -> Unit,
) {
    val palette = LocalFloraPalette.current
    val phase = progress.phase
    val isError = phase == AppUpdatePhase.ERROR
    val isDone = phase == AppUpdatePhase.DONE
    val canDismiss = isError || isDone
    val canCancel = !canDismiss && phase != AppUpdatePhase.INSTALLING
    val rawMessage = progress.message?.trim().orEmpty()
    val title = when {
        cancelling -> strings.get("mobile.settings_updates.cancelling")
        rawMessage.isNotEmpty() -> rawMessage
        else -> strings.get(phase.labelKey)
    }
    val fraction = progress.fraction
    val showBar = phase == AppUpdatePhase.DOWNLOADING
    val pct = if (showBar && fraction != null && fraction.isFinite()) {
        (fraction.coerceIn(0f, 1f) * 100f).let { (it + 0.5f).toInt() }
    } else {
        null
    }
    val shape = RoundedCornerShape(sPx(15).dp)

    Box(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = sPx(30).dp),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .widthIn(max = sPx(320).dp),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(shape)
                    .background(palette.surfaceElevated)
                    .border(1.dp, palette.border, shape)
                    .padding(
                        start = sPx(30).dp,
                        end = sPx(30).dp,
                        top = sPx(35).dp,
                        bottom = sPx(25).dp,
                    ),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(sPx(15).dp),
            ) {
                Box(
                    modifier = Modifier.height(sPx(36).dp),
                    contentAlignment = Alignment.Center,
                ) {
                    when {
                        cancelling || (!isError && !isDone) -> CircularProgressIndicator(
                            color = palette.greenLight,
                            strokeWidth = 3.dp,
                            modifier = Modifier.size(sPx(36).dp),
                        )

                        isError -> Ionicon(
                            name = "alert-circle-outline",
                            size = sPx(28).sp,
                            color = palette.signal,
                        )

                        else -> Ionicon(
                            name = "checkmark-circle-outline",
                            size = sPx(28).sp,
                            color = palette.greenLight,
                        )
                    }
                }
                Text(
                    text = title,
                    style = rnTextStyle(
                        fontSize = 16,
                        weight = FontWeight.Normal,
                        color = palette.whiteTemplate,
                        letterSpacing = 0.32,
                        textAlign = TextAlign.Center,
                        lineHeight = 22,
                    ),
                    textAlign = TextAlign.Center,
                )
                if (showBar && !cancelling) {
                    Box(
                        modifier = Modifier
                            .fillMaxWidth()
                            .height(sPx(4).dp)
                            .clip(RoundedCornerShape(sPx(2).dp))
                            .background(palette.overlay(0.08f)),
                    ) {
                        val fillFraction = if (pct != null) {
                            fraction!!.coerceIn(0f, 1f)
                        } else {
                            0.18f
                        }
                        Box(
                            modifier = Modifier
                                .fillMaxHeight()
                                .fillMaxWidth(fillFraction)
                                .graphicsLayer { alpha = if (pct == null) 0.7f else 1f }
                                .clip(RoundedCornerShape(sPx(2).dp))
                                .background(palette.greenLight),
                        )
                    }
                }
                if (pct != null && !cancelling) {
                    Text(
                        text = "$pct%",
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.39,
                        ),
                    )
                }
                if (canDismiss && !cancelling) {
                    Box(
                        modifier = Modifier
                            .padding(top = sPx(5).dp)
                            .widthIn(min = sPx(120).dp)
                            .clip(RoundedCornerShape(999.dp))
                            .background(palette.greenLight)
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                role = Role.Button,
                                onClick = onClose,
                            )
                            .semantics {
                                contentDescription = strings.get("mobile.common.close")
                            }
                            .padding(horizontal = sPx(30).dp, vertical = sPx(10).dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(
                            text = strings.get("mobile.common.close"),
                            style = rnTextStyle(
                                fontSize = 14,
                                weight = FontWeight.Normal,
                                color = palette.bg,
                                letterSpacing = 0.42,
                            ),
                            maxLines = 1,
                        )
                    }
                } else if (!cancelling && !canCancel) {
                    Text(
                        text = strings.get("mobile.settings_updates.installing_system_hint"),
                        style = rnTextStyle(
                            fontSize = 13,
                            weight = FontWeight.Light,
                            color = palette.gray,
                            letterSpacing = 0.39,
                            textAlign = TextAlign.Center,
                        ),
                        textAlign = TextAlign.Center,
                    )
                }
            }
            if (canDismiss || canCancel) {
                Box(
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .padding(top = sPx(10).dp, end = sPx(10).dp)
                        .size(sPx(32).dp)
                        .clip(CircleShape)
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            enabled = !cancelling,
                            role = Role.Button,
                            onClick = { if (canDismiss) onClose() else onCancel() },
                        )
                        .semantics {
                            contentDescription = strings.get(
                                if (canDismiss) {
                                    "mobile.common.close"
                                } else {
                                    "mobile.settings_updates.cancel_update"
                                },
                            )
                        },
                    contentAlignment = Alignment.Center,
                ) {
                    Ionicon(
                        name = "close",
                        size = sPx(22).sp,
                        color = palette.gray,
                    )
                }
            }
        }
    }
}
