package social.flora.mobile.app

import android.content.Context
import androidx.compose.runtime.staticCompositionLocalOf
import java.io.File
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import social.flora.design.FloraThemeId
import social.flora.ffi.FfiClient
import social.flora.ffi.FloraApiClient
import social.flora.ffi.FloraSessionState
import social.flora.ffi.FloraSessionStore
import social.flora.ffi.JniFfiTransport
import social.flora.i18n.FloraFallbackStrings
import social.flora.i18n.FloraI18n
import social.flora.i18n.FloraI18nLoader
import social.flora.i18n.FloraI18nStrings
import social.flora.i18n.FloraLocale
import social.flora.i18n.FloraStrings
import social.flora.mobile.BuildConfig
import social.flora.mobile.feature.auth.DevVerificationCodes
import social.flora.mobile.feature.auth.registerAuthScreens
import social.flora.mobile.feature.communities.registerCommunitiesScreens
import social.flora.mobile.feature.contribute.registerContributeScreens
import social.flora.mobile.feature.feed.registerFeedScreens
import social.flora.mobile.feature.messages.FfiFscpCommandGateway
import social.flora.mobile.feature.messages.FscpBootstrapCache
import social.flora.mobile.feature.messages.FscpController
import social.flora.mobile.feature.messages.FscpAndroidLegacyUnreadableStore
import social.flora.mobile.feature.messages.FscpMessageCache
import social.flora.mobile.feature.messages.FscpV2AccountPasswordStore
import social.flora.mobile.feature.messages.FscpV2AndroidHistoryBackupKeyStore
import social.flora.mobile.feature.messages.FscpV2ApiTransport
import social.flora.mobile.feature.messages.FscpV2DeviceListRead
import social.flora.mobile.feature.messages.FscpV2DeviceUuidStore
import social.flora.mobile.feature.messages.FscpV2HistoryBackupSession
import social.flora.mobile.feature.messages.FscpV2HttpApi
import social.flora.mobile.feature.messages.FscpV2OwnPlaintext
import social.flora.mobile.feature.messages.FscpV2OwnerDeviceIds
import social.flora.mobile.feature.messages.FscpV2Provisioner
import social.flora.mobile.feature.messages.FscpV2Transport
import social.flora.mobile.feature.messages.registerMessagesScreens
import social.flora.mobile.feature.music.registerMusicScreens
import social.flora.mobile.feature.notifications.registerNotificationsScreens
import social.flora.mobile.feature.people.registerPeopleScreens
import social.flora.mobile.feature.profile.registerProfileScreens
import social.flora.mobile.feature.settings.SettingsApi
import social.flora.mobile.feature.settings.registerSettingsScreens
import social.flora.mobile.push.FloraPushRuntime
import social.flora.mobile.push.FloraPushTokenSync
import social.flora.mobile.preload.FloraBackgroundPreload
import social.flora.mobile.shell.shellUiBuildId
import social.flora.navigation.FloraNavController
import social.flora.mobile.media.FloraImageStore
import social.flora.mobile.media.FloraMediaV2Uploader
import social.flora.mobile.media.FloraVoiceStore
import social.flora.platform.AndroidHostServices
import social.flora.platform.StoredSessionIdentity
import social.flora.platform.AndroidStateStore
import social.flora.platform.media.AndroidHostServicesSandbox
import social.flora.platform.media.AuthMediaLoader
import social.flora.platform.system.cache.DiskCachePolicy
import social.flora.platform.system.cache.PlatformDiskCache
import social.flora.platform.system.connectivity.ConnectivitySnapshot
import social.flora.platform.system.connectivity.SystemConnectivity

/**
 * Process-scoped runtime of the native Compose shell: FFI client, session
 * store, API proxy, navigator, theme/locale state and the screen registry.
 *
 * Coroutines run on [Dispatchers.Default] under a [SupervisorJob]; the runtime
 * never holds an Activity or view reference, so activity recreation keeps the
 * single FFI subscription alive. Tokens, passwords and request bodies are not
 * logged or stored here.
 */
class FloraRuntime(
    context: Context,
    apiOrigin: String,
    uiBuildId: String,
) {
    private val applicationContext: Context = context.applicationContext ?: context
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    init {
        if (BuildConfig.DEBUG) DevVerificationCodes.attach()
    }

    val ffiClient: FfiClient = FfiClient(JniFfiTransport)
    val apiClient: FloraApiClient = FloraApiClient(
        ffiClient,
        downloadSandbox = AndroidHostServicesSandbox,
        uploadSandbox = AndroidHostServicesSandbox,
    )
    val sessionStore: FloraSessionStore = FloraSessionStore(ffiClient, scope)
    val mediaLoader: AuthMediaLoader by lazy {
        AuthMediaLoader.fromFfiClient(applicationContext.cacheDir, ffiClient)
    }
    val imageStore: FloraImageStore by lazy {
        FloraImageStore(applicationContext.cacheDir, mediaLoader)
    }
    val mediaV2Uploader: FloraMediaV2Uploader by lazy {
        FloraMediaV2Uploader(applicationContext.cacheDir, mediaLoader)
    }
    val voiceStore: FloraVoiceStore by lazy {
        FloraVoiceStore(applicationContext.cacheDir, mediaLoader)
    }
    val navigator: FloraNavController = FloraNavController()
    val screens: FloraScreenRegistry = FloraScreenRegistry().also {
        registerDefaultScreens(it)
    }

    val stateStoreStatus: Int = AndroidStateStore.configure(applicationContext)
    val hostServicesStatus: Int = AndroidHostServices.configure(applicationContext, apiOrigin)
    val connectivity: SystemConnectivity = SystemConnectivity(applicationContext)
    val network: StateFlow<ConnectivitySnapshot> = connectivity.state
    val diskCache: PlatformDiskCache = PlatformDiskCache(applicationContext)
    private val v2DeviceUuidStore: FscpV2DeviceUuidStore by lazy {
        FscpV2DeviceUuidStore(applicationContext)
    }
    private val v2Transport: FscpV2Transport by lazy {
        FscpV2ApiTransport(apiClient)
    }
    private val v2HttpApi: FscpV2HttpApi by lazy {
        FscpV2HttpApi(v2Transport)
    }
    private val v2HistoryBackupKeyStore: FscpV2AndroidHistoryBackupKeyStore by lazy {
        FscpV2AndroidHistoryBackupKeyStore(applicationContext)
    }

    /**
     * Owner → verified local v2 device id, shared by provisioning, history and send. The
     * unverified (install) fallback is the persistent installation id; a restored installation
     * binds the device id it proved against the trusted material so history and sends use the
     * same id.
     */
    internal val ownerDeviceIds: FscpV2OwnerDeviceIds by lazy {
        FscpV2OwnerDeviceIds { v2DeviceUuid() }
    }

    /** Process-wide settled FSCP bootstrap verdicts shared by the list and thread controllers. */
    internal val fscpBootstrapCache: FscpBootstrapCache = FscpBootstrapCache()

    /** Process-wide decrypt previews and opened wires shared by the list and thread controllers. */
    internal val fscpMessageCache: FscpMessageCache = FscpMessageCache(
        unreadableStore = FscpAndroidLegacyUnreadableStore(applicationContext),
    )

    /** Process-wide encrypted-history session shared by provisioning, list previews and threads. */
    internal val v2HistoryBackup: FscpV2HistoryBackupSession by lazy {
        FscpV2HistoryBackupSession(
            transport = v2Transport,
            getPassword = { owner -> FscpV2AccountPasswordStore.shared.peek(owner) },
            getDeviceUuid = { owner -> ownerDeviceIds.get(owner) },
            keyStore = v2HistoryBackupKeyStore,
            getPrimaryKeyEpochId = { owner ->
                when (val read = v2HttpApi.deviceList(owner)) {
                    is FscpV2DeviceListRead.Ok ->
                        read.primaryKeyEpochId?.trim()?.takeIf { it.isNotEmpty() }
                    is FscpV2DeviceListRead.Failed -> null
                }
            },
            scope = scope,
        )
    }
    internal val v2Provisioner: FscpV2Provisioner by lazy {
        FscpV2Provisioner(
            commands = FfiFscpCommandGateway(ffiClient),
            api = v2HttpApi,
            deviceUuidProvider = { v2DeviceUuid() },
            historyBackup = v2HistoryBackup,
            onVerifiedDevice = ownerDeviceIds::remember,
        )
    }

    private val i18n: FloraI18n? = runCatching {
        FloraI18nLoader.fromAssets(applicationContext)
    }.getOrNull()

    private val themePreferences = applicationContext.getSharedPreferences(
        THEME_PREFS_NAME,
        Context.MODE_PRIVATE,
    )
    private val _theme = MutableStateFlow(
        themePreferences.getString(KEY_THEME, null)
            ?.let(FloraThemeId::fromId)
            ?: FloraThemeId.DEFAULT,
    )
    val theme: StateFlow<FloraThemeId> = _theme.asStateFlow()

    private val _locale = MutableStateFlow(defaultLocale())
    val locale: StateFlow<FloraLocale> = _locale.asStateFlow()

    private val _strings = MutableStateFlow(stringsFor(_locale.value))
    val strings: StateFlow<FloraStrings> = _strings.asStateFlow()

    private val uiBuildId: String = uiBuildId
    private var started = false
    @Volatile private var pushOwnerUserUuid: String? = null
    private var pendingPasswordJob: Job? = null

    fun setTheme(themeId: FloraThemeId) {
        _theme.value = themeId
    }

    /** Applies a user-selected theme and persists it across process restarts. */
    fun persistTheme(themeId: FloraThemeId) {
        _theme.value = themeId
        if (themePreferences.getString(KEY_THEME, null) != themeId.id) {
            themePreferences.edit().putString(KEY_THEME, themeId.id).apply()
        }
    }

    /** Directory holding D1 preload snapshots (wiped with the transient caches). */
    val preloadSnapshotsDirectory: File
        get() = File(applicationContext.cacheDir, DiskCachePolicy.DATA_CACHE_DIRECTORY)

    /** Owner uuid bound to the encrypted session tokens when `/me` was verified earlier. */
    fun storedSessionOwner(): String? = AndroidHostServices.storedSessionOwner()

    /** Existence probe for the owner binding (no keystore work on the caller thread). */
    fun hasStoredSessionOwner(): Boolean = AndroidHostServices.hasStoredSessionOwner()

    /** Binds a verified owner uuid to the active token session after `/me` matched it. */
    fun rememberSessionOwner(owner: String) {
        if (sessionStore.state.value !is FloraSessionState.Authenticated) return
        runCatching { AndroidHostServices.rememberSessionOwner(owner) }
    }

    /**
     * Encrypted account label (owner uuid + public profile fields) stored next to the
     * token session; lets the first frame render the account offline without `/me`.
     */
    fun storedSessionIdentity(): StoredSessionIdentity? =
        runCatching { AndroidHostServices.storedSessionIdentity() }.getOrNull()

    /** Binds the verified `/me` label to the same token session as the owner uuid. */
    fun rememberSessionIdentity(identity: StoredSessionIdentity) {
        if (sessionStore.state.value !is FloraSessionState.Authenticated) return
        runCatching { AndroidHostServices.rememberSessionIdentity(identity) }
    }

    /** Subscribes to FFI events and performs the bridge handshake once. */
    fun start() {
        if (started) return
        started = true
        connectivity.start()
        ffiClient.subscribe()
        sessionStore.start()
        scope.launch {
            val outcome = ffiClient.handshake(uiBuildId)
            sessionStore.onHandshake(outcome)
        }
        scope.launch { observeSessionForPush() }
    }

    /**
     * Registers / unregisters the device push token on session transitions
     * (RN provider effect equivalent) without holding any Activity reference.
     */
    private suspend fun observeSessionForPush() {
        var previousSignedIn = false
        sessionStore.state.collect { state ->
            val signedIn = state is FloraSessionState.Authenticated
            FloraSessionAuthMeCache.onSessionTransition(apiClient, previousSignedIn, state)
            if (signedIn) {
                requestPushTokenSync()
                if (!previousSignedIn) {
                    runCatching { FloraBackgroundPreload.schedulePeriodic(applicationContext) }
                    scope.launch { provisionV2ForCurrentOwner() }
                }
            } else if (previousSignedIn &&
                (state is FloraSessionState.SignedOut ||
                    state is FloraSessionState.Blocked ||
                    state is FloraSessionState.UpgradeRequired)
            ) {
                requestPushTokenUnregister()
            }
            if (previousSignedIn && !signedIn) {
                wipeSessionStateAsync()
            }
            if (state !is FloraSessionState.Loading) {
                previousSignedIn = signedIn
            }
        }
    }

    /**
     * Clears transient caches, staged sandbox files, session-scoped push state
     * and the per-owner secure-push preview key on sign-out and account switch.
     */
    private fun wipeSessionStateAsync() {
        FloraSessionAuthMeCache.onSessionWipe(apiClient)
        FscpController.clearSharedSessionState()
        fscpBootstrapCache.clear()
        fscpMessageCache.clear()
        // Drop verified device ids so a restored binding never leaks into the next account.
        ownerDeviceIds.clear()
        // clearAll also drops the pending login handoff, atomically against a late bindPending.
        FscpV2AccountPasswordStore.shared.clearAll()
        FscpV2OwnPlaintext.clear()
        runCatching { imageStore.clear() }
        runCatching { voiceStore.clear() }
        v2HistoryBackup.reset()
        v2Provisioner.resetRestoredKeyBackupOwners()
        // Wipe cached history keys synchronously before any new session can persist one.
        runCatching { v2HistoryBackupKeyStore.clearAll() }
        scope.launch(Dispatchers.IO) {
            runCatching {
                diskCache.clear()
                PlatformDiskCache.clearAll(applicationContext)
                AndroidHostServices.clearSandboxFiles()
                AndroidHostServices.clearSessionOwner()
                FloraBackgroundPreload.cancelAll(applicationContext)
            }
            runCatching { FloraPushRuntime.clearSessionState(applicationContext) }
        }
    }

    /** Persistent v2 installation identifier (UUIDv4); a public device id, never key material. */
    fun v2DeviceUuid(): String = v2DeviceUuidStore.getOrCreate()

    /**
     * Commits the account password proven by the auth form to the process-scoped v2 provisioning
     * pass. Call it synchronously right before the auth request: the session flip replaces the
     * auth screen, which cancels the screen's composition scope before the request continuation
     * may resume, so the handoff must not depend on that coroutine. The password stays in process
     * memory (TTL 5 min) and never reaches storage, logs or UI state.
     */
    fun rememberV2AccountPassword(password: String) {
        if (password.trim().isEmpty()) return
        FscpV2AccountPasswordStore.shared.rememberPending(password)
        synchronized(this) {
            if (pendingPasswordJob?.isActive == true) return
            pendingPasswordJob = scope.launch { applyPendingV2PasswordAndProvision() }
        }
    }

    /** Drops a pending handoff when the auth form fails before the password was proven. */
    fun clearPendingV2AccountPassword() {
        FscpV2AccountPasswordStore.shared.clearPending()
    }

    /** Cold start / account switch pass; shared owner mutex serializes it with login passes. */
    private suspend fun provisionV2ForCurrentOwner() {
        val owner = resolveAuthenticatedOwner() ?: return
        v2Provisioner.provision(owner)
    }

    /** Owner resolver used by the controller owner providers (binds the pending handoff). */
    internal suspend fun resolveAuthenticatedOwner(): String? =
        resolveOwnerBindingPending()?.first

    /**
     * Resolves the signed-in owner and binds any pending login password for a stable authenticated
     * session. The session identity is checked under the store monitor, so a logout or new login
     * cannot slip between the check and the bind; never binds before auth. Returns
     * (owner, wonHandoff), or null when not authenticated or the owner is unknown.
     */
    private suspend fun resolveOwnerBindingPending(): Pair<String, Boolean>? {
        val session = sessionStore.state.value
        if (session !is FloraSessionState.Authenticated) return null
        val owner = currentOwnerUserUuid() ?: return null
        val won = FscpV2AccountPasswordStore.shared.bindPending(owner) {
            sessionStore.state.value === session
        }
        if (sessionStore.state.value !== session) return null
        runCatching { AndroidHostServices.rememberSessionOwner(owner) }
        return owner to won
    }

    /**
     * Fallback pass: provisions only when this pass won the pending handoff (so it does not
     * duplicate the observer); exits once the handoff is consumed or expired.
     */
    private suspend fun applyPendingV2PasswordAndProvision() {
        var attempts = 0
        while (true) {
            if (!FscpV2AccountPasswordStore.shared.hasPending()) return
            val resolved = resolveOwnerBindingPending()
            if (resolved != null) {
                if (resolved.second) v2Provisioner.provision(resolved.first)
                return
            }
            attempts += 1
            delay(if (attempts <= PENDING_PASSWORD_FAST_POLLS) PENDING_PASSWORD_POLL_MS else PENDING_PASSWORD_RETRY_MS)
        }
    }

    private suspend fun currentOwnerUserUuid(): String? =
        storedSessionOwner()?.trim()?.takeIf { it.isNotEmpty() } ?: try {
            val result = apiClient.getAuthMe()
            if (!result.isSuccess) {
                null
            } else {
                val obj = result.body as? JsonObject
                val field = obj?.let { it["userUuid"] ?: it["user_uuid"] }
                (field as? JsonPrimitive)
                    ?.takeIf { it.isString }
                    ?.content
                    ?.trim()
                    ?.takeIf { it.isNotEmpty() }
            }
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (_: Exception) {
            null
        }

    /** Safe foreground / onNewToken refresh of the push-token registration. */
    fun requestPushTokenSync() {
        scope.launch {
            if (sessionStore.state.value !is FloraSessionState.Authenticated) return@launch
            val owner = pushOwnerUserUuid
                ?: storedSessionOwner()?.trim()?.takeIf { it.isNotEmpty() }
                ?: runCatching {
                    SettingsApi(apiClient).getMe()?.userUuid?.takeIf { it.isNotBlank() }
                }.getOrNull()?.also { pushOwnerUserUuid = it }
            if (owner.isNullOrBlank()) return@launch
            runCatching {
                FloraPushTokenSync.register(applicationContext, apiClient, owner)
            }
        }
    }

    fun requestPushTokenUnregister() {
        pushOwnerUserUuid = null
        scope.launch {
            runCatching { FloraPushTokenSync.unregister(applicationContext, apiClient) }
        }
    }

    /** Throttled channel catch-up on app foreground (auto-update opt-in only). */
    fun requestUpdateCatchUp(force: Boolean = false) {
        scope.launch {
            runCatching { FloraApkUpdateSync.runCatchUp(applicationContext, force) }
        }
    }

    /** Stops the subscription, session collection and the runtime scope. */
    fun close() {
        started = false
        connectivity.close()
        sessionStore.close()
        ffiClient.unsubscribe()
        scope.cancel()
    }

    private fun stringsFor(locale: FloraLocale): FloraStrings =
        i18n?.let { FloraI18nStrings(it, locale.lang) } ?: FloraFallbackStrings

    private fun defaultLocale(): FloraLocale = when (Locale.getDefault().language.lowercase(Locale.ROOT)) {
        "en" -> FloraLocale.En
        "ar" -> FloraLocale.Ar
        "ru" -> FloraLocale.Ru
        else -> FloraLocale.Ru
    }

    companion object {
        private const val THEME_PREFS_NAME = "flora_shell_theme_prefs"
        private const val KEY_THEME = "theme"
        private const val PENDING_PASSWORD_POLL_MS = 400L
        private const val PENDING_PASSWORD_FAST_POLLS = 10
        private const val PENDING_PASSWORD_RETRY_MS = 2_000L

        /** Registers the real auth-surface providers; the rest keep the placeholder. */
        fun registerDefaultScreens(registry: FloraScreenRegistry) {
            registerAuthScreens(registry)
            registerCommunitiesScreens(registry)
            registerContributeScreens(registry)
            registerFeedScreens(registry)
            registerMessagesScreens(registry)
            registerMusicScreens(registry)
            registerNotificationsScreens(registry)
            registerPeopleScreens(registry)
            registerProfileScreens(registry)
            registerSettingsScreens(registry)
        }

        @Volatile
        private var instance: FloraRuntime? = null

        /** Application-scoped runtime shared by every shell activity instance. */
        @JvmStatic
        fun application(context: Context): FloraRuntime {
            instance?.let { return it }
            return synchronized(this) {
                instance ?: FloraRuntime(
                    context = context.applicationContext ?: context,
                    apiOrigin = BuildConfig.FLORA_API_ORIGIN,
                    uiBuildId = shellUiBuildId(BuildConfig.VERSION_NAME),
                ).also {
                    it.start()
                    instance = it
                }
            }
        }
    }
}

/** Composition-local runtime for screens added in P2–P5. */
val LocalFloraRuntime = staticCompositionLocalOf<FloraRuntime?> { null }

/**
 * Auth-me cache invalidation points used by [FloraRuntime]. The Android runtime cannot be
 * instantiated in plain JVM tests, so session transitions and the sign-out/account-switch wipe
 * route through this helper and are covered by JVM tests.
 */
internal object FloraSessionAuthMeCache {
    fun onSessionTransition(
        apiClient: FloraApiClient,
        previousSignedIn: Boolean,
        state: FloraSessionState,
    ) {
        if (previousSignedIn != (state is FloraSessionState.Authenticated)) {
            apiClient.invalidateAuthMe()
        }
    }

    fun onSessionWipe(apiClient: FloraApiClient) {
        apiClient.invalidateAuthMe()
    }
}
