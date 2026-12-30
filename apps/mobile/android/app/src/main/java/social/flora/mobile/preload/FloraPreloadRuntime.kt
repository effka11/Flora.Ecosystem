package social.flora.mobile.preload

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import java.util.Locale
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import social.flora.design.LocalFloraPalette
import social.flora.ffi.FloraSessionState
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.feature.communities.CommunitiesApi
import social.flora.mobile.feature.feed.FeedApi
import social.flora.mobile.feature.messages.MessagesApi
import social.flora.mobile.feature.messages.MessagesConversationsPage
import social.flora.mobile.feature.messages.MessagesGroup
import social.flora.mobile.feature.messages.ThreadMessagesPage
import social.flora.mobile.feature.music.MusicApi
import social.flora.mobile.feature.notifications.NotificationsApi
import social.flora.mobile.feature.people.PeopleApi
import social.flora.mobile.feature.profile.ProfileApi
import social.flora.mobile.feature.profile.ProfileMe
import social.flora.mobile.feature.settings.SettingsApi
import social.flora.navigation.FloraDeepLinks
import social.flora.navigation.FloraRoute
import social.flora.navigation.FloraSurface
import social.flora.platform.StoredSessionIdentity
import social.flora.platform.system.connectivity.ConnectivityLogic

val LocalFloraDataCache = staticCompositionLocalOf<FloraDataCache?> { null }
val LocalFloraPreloadController = staticCompositionLocalOf<FloraPreloadController?> { null }

/** Cold-start D1 hydration barrier before authenticated content is revealed. */
internal const val PRELOAD_HYDRATION_BARRIER_MS: Long = 200L

interface FloraPreloadController {
    fun setActiveThread(conversationUuid: String?)
    fun activeThreadUuid(): String?
    fun requestThreadPrefetch()
}

interface PreloadSettledSource {
    fun isSettled(): Boolean
    fun subscribe(listener: (Boolean) -> Unit): () -> Unit
}

private class HostPreloadController : FloraPreloadController {
    val requests = MutableStateFlow(0L)
    private val active = MutableStateFlow<String?>(null)
    override fun setActiveThread(conversationUuid: String?) {
        if (active.value == conversationUuid) return
        active.value = conversationUuid
        requestThreadPrefetch()
    }
    override fun activeThreadUuid(): String? = active.value
    override fun requestThreadPrefetch() {
        synchronized(requests) { requests.value += 1 }
    }
}

/** The host owns memory and jobs; screens consume the same cache through composition locals. */
@Composable
fun FloraPreloadHost(
    runtime: FloraRuntime,
    enabled: Boolean,
    settledSource: PreloadSettledSource,
    content: @Composable () -> Unit,
) {
    val snapshots = remember(runtime, enabled) {
        if (enabled) FloraDiskSnapshots(runtime.preloadSnapshotsDirectory) else null
    }
    val diskScope = remember(snapshots) {
        if (snapshots != null) CoroutineScope(SupervisorJob() + Dispatchers.IO) else null
    }
    val disk = remember(snapshots, diskScope) {
        if (snapshots != null && diskScope != null) FloraDiskSync(snapshots, diskScope) else null
    }
    val storedIdentity = remember(runtime, enabled) {
        if (enabled) runtime.storedSessionIdentity() else null
    }
    val cache = remember(runtime, enabled, disk, storedIdentity) {
        val built = when {
            !enabled -> FloraDataCache.noOp()
            disk != null -> FloraDataCache.withListener(disk)
            else -> FloraDataCache()
        }
        if (enabled && storedIdentity != null) {
            // Stale by timestamp: `peek` paints the first frame, `fetch` still refreshes `/me`.
            built.putAt(FloraPreloadKeys.AUTH_ME, storedIdentity.toProfileMe(), at = 0L)
        }
        built
    }
    val controller = remember(runtime, enabled) { HostPreloadController() }
    // Only cold starts that have both a stored owner binding and D1 entries wait for
    // critical hydration; the wait is bounded so the first frame never hangs.
    val gateFirstFrame = remember(runtime, enabled, snapshots) {
        enabled && snapshots != null && runtime.hasStoredSessionOwner() && snapshots.hasEntries()
    }
    var hydrationDone by remember(runtime, enabled, snapshots) { mutableStateOf(!gateFirstFrame) }
    // Bumped on the auth-boundary cache clear so hydrated keys are restored if the
    // session became Authenticated after the first hydration pass had started.
    var hydrationEpoch by remember(runtime, enabled) { mutableIntStateOf(0) }
    LaunchedEffect(gateFirstFrame, snapshots, disk, cache, hydrationEpoch) {
        if (!gateFirstFrame || snapshots == null || disk == null) return@LaunchedEffect
        val io = diskScope ?: return@LaunchedEffect
        // Critical hydration runs on the IO scope so the first-frame barrier can stop
        // waiting without cancelling the disk reads: after a slow cold start the cache
        // still fills in and deferred hydration follows once the owner is resolved.
        val critical = io.async {
            try {
                val owner = runtime.storedSessionOwner() ?: return@async null
                disk.setOwner(owner)
                disk.hydrateKeys(
                    cache,
                    FloraSnapshotKeys.criticalKeys(runtime.navigator.route.value),
                    owner,
                )
                owner
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                null
            }
        }
        val hydratedOwner = withTimeoutOrNull(PRELOAD_HYDRATION_BARRIER_MS) { critical.await() }
        hydrationDone = true
        val owner = hydratedOwner ?: critical.await()
        if (owner != null) {
            disk.hydrateDeferredRest(cache, owner)
        }
    }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(runtime, enabled, settledSource, lifecycle, cache, disk) {
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        var session: PreloadSession? = null
        var wasAuthenticated = false
        var foreground = lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
        var settled = settledSource.isSettled()
        var network = ConnectivityLogic.canWarmNetwork(runtime.network.value)
        fun update() { session?.updateGate(foreground && settled && network) }
        val observer = LifecycleEventObserver { _, _ ->
            foreground = lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)
            update()
        }
        val unsubscribe = if (enabled) {
            lifecycle.addObserver(observer)
            val stop = settledSource.subscribe { value ->
                scope.launch { settled = value; update() }
            }
            scope.launch(start = CoroutineStart.UNDISPATCHED) {
                runtime.sessionStore.state.collect { state ->
                    val isAuthenticated = state is FloraSessionState.Authenticated
                    if (preloadSessionShouldReset(wasAuthenticated, isAuthenticated)) {
                        session?.dispose()
                        cache.clear()
                        if (wasAuthenticated && !isAuthenticated) disk?.wipe()
                        if (isAuthenticated && storedIdentity != null) {
                            // Re-seed after the auth-boundary clear so the first authenticated
                            // frame still has the account label while `/me` is loading/offline.
                            cache.putAt(
                                FloraPreloadKeys.AUTH_ME,
                                storedIdentity.toProfileMe(),
                                at = 0L,
                            )
                        }
                        if (isAuthenticated) hydrationEpoch += 1
                        session = if (isAuthenticated) {
                            PreloadSession(scope, runtime, cache, controller, settledSource, disk)
                        } else null
                    }
                    wasAuthenticated = isAuthenticated
                    update()
                }
            }
            scope.launch {
                runtime.network.collect { snapshot ->
                    network = ConnectivityLogic.canWarmNetwork(snapshot)
                    update()
                }
            }
            scope.launch {
                runtime.navigator.route.collect { route -> session?.onRoute(route) }
            }
            scope.launch { controller.requests.collect { session?.requestThreads() } }
            stop
        } else ({})
        onDispose {
            unsubscribe()
            lifecycle.removeObserver(observer)
            session?.dispose()
            scope.cancel()
            cache.clear()
            diskScope?.cancel()
        }
    }
    CompositionLocalProvider(
        LocalFloraDataCache provides cache,
        LocalFloraPreloadController provides controller,
    ) {
        if (hydrationDone) {
            content()
        } else {
            Box(modifier = Modifier.fillMaxSize().background(LocalFloraPalette.current.bg))
        }
    }
}

internal fun preloadSessionShouldReset(wasAuthenticated: Boolean, nowAuthenticated: Boolean): Boolean =
    wasAuthenticated != nowAuthenticated

internal fun ProfileMe.toStoredIdentity(owner: String): StoredSessionIdentity = StoredSessionIdentity(
    owner = owner,
    username = username.trim(),
    displayName = displayName.trim(),
    avatarUuid = avatarUuid?.trim()?.takeIf { it.isNotEmpty() },
)

internal fun StoredSessionIdentity.toProfileMe(): ProfileMe = ProfileMe(
    userUuid = owner,
    username = username,
    displayName = displayName,
    avatarUuid = avatarUuid,
)

private fun coroutineSchedule(scope: CoroutineScope): IdlePreloadSchedule = { wait, callback ->
    val job = scope.launch { delay(wait); callback() }
    val cancel: () -> Unit = { job.cancel() }
    cancel
}

/**
 * Runs the independent loaders of one preload stage concurrently in the caller's
 * structured scope and awaits them in declaration order. The stage succeeds only
 * when every loader returned a non-null value.
 */
internal suspend fun preloadStageLoaders(loaders: List<suspend () -> Any?>): Boolean = coroutineScope {
    val results = loaders.map { loader -> async { loader() } }
    results.awaitAll().all { it != null }
}

/** All mutable scheduler state is confined to Dispatchers.Main.immediate. */
private class PreloadSession(
    parentScope: CoroutineScope,
    private val runtime: FloraRuntime,
    private val cache: FloraDataCache,
    private val controller: HostPreloadController,
    private val settledSource: PreloadSettledSource,
    private val disk: FloraDiskSync?,
) {
    private val scope = CoroutineScope(parentScope.coroutineContext + SupervisorJob(parentScope.coroutineContext[Job]))
    private val schedule = coroutineSchedule(scope)
    private val serializer = IdleTabPreloadSerializer(schedule)
    private val feed = FeedApi(runtime.apiClient)
    private val profile = ProfileApi(runtime.apiClient)
    private val messages = MessagesApi(runtime.apiClient)
    private val notifications = NotificationsApi(runtime.apiClient)
    private val music = MusicApi(runtime.apiClient)
    private val people = PeopleApi(runtime.apiClient)
    private val communities = CommunitiesApi(runtime.apiClient)
    private val settings = SettingsApi(runtime.apiClient)
    private var gateOpen = false
    private var identityReady = false
    private var identityJob: Job? = null
    private var ownerCheckJob: Job? = null
    private var owner: String? = null
    private var disposed = false
    private var route = runtime.navigator.route.value
    private val complete = mutableMapOf<IdleTabStage, Long>()
    private val owners = IdleTabStage.entries.associateWith { Any() }
    private val jobs = mutableMapOf<IdleTabStage, Job>()
    private val retryGate = IdleStageRetryGate()
    private val idle = mutableMapOf<IdleTabStage, IdleTabPreloadController>()
    private val threads = ChatThreadsPrefetcher(scope, cache, serializer,
        loadMessages = { uuid, peer -> messages.loadMessages(uuid, peer) },
        canRun = { canRun() && complete.containsKey(IdleTabStage.MESSAGES) },
        activeThread = { activeThread() })

    init { resetStages() }

    private fun resetStages() {
        idle.values.forEach { it.dispose() }
        idle.clear()
        complete.clear()
        retryGate.reset()
        IdleTabStage.entries.forEach { stage ->
            beginIdleTabPreloadEpoch(stage)
            idle[stage] = IdleTabPreloadController(schedule,
                isScrollSettled = { gateOpen && settledSource.isSettled() },
                getSnapshot = {
                    val previous = stage.predecessor
                    val previousAt = complete[previous]
                    IdleTabPreloadSnapshot("android", gateOpen, canRun(),
                        route.surface.stackKey == stage.name.lowercase(Locale.ROOT),
                        previous == null || previousAt != null,
                        previousAt?.let { System.currentTimeMillis() - it }
                            ?: if (previous == null) IDLE_TAB_PRELOAD_SERIAL_GAP_MS else 0L)
                },
                prefetch = { enqueue(stage) },
                onSkip = { finish(stage) },
            )
        }
    }

    private fun eligible(): Boolean = !disposed && gateOpen && settledSource.isSettled() &&
        ConnectivityLogic.canWarmNetwork(runtime.network.value) &&
        runtime.sessionStore.state.value is FloraSessionState.Authenticated

    private fun canRun(): Boolean = identityReady && eligible()

    fun updateGate(open: Boolean) {
        if (disposed || gateOpen == open) return
        gateOpen = open
        identityJob?.cancel()
        if (!open) {
            idle.forEach { (stage, machine) ->
                machine.onAppActive(false)
                abortQueuedIdleTabPrefetch(serializer, owners.getValue(stage), machine::unlatch)
            }
            jobs.values.toList().forEach { it.cancel() }
            threads.pause()
            return
        }
        idle.values.toList().forEach { it.onAppActive(true) }
        if (complete.size == IdleTabStage.entries.size) {
            identityReady = owner != null
            idle.values.toList().forEach { it.evaluate() }
            threads.request()
            verifyOwnerWhenComplete()
            return
        }
        // Share the me request with screens. Authenticated currently has no stable owner field.
        identityJob = scope.launch {
            delay(IDLE_TAB_PRELOAD_QUIET_MS)
            while (eligible()) {
                val me = me(force = owner == null)
                currentCoroutineContext().ensureActive()
                if (!eligible()) return@launch
                if (me == null || me.userUuid.isBlank()) {
                    delay(FloraPreloadTtl.DEFAULT_MS)
                    continue
                }
                val storedOwner = owner ?: disk?.owner()
                if (storedOwner != null && !sameThreadUuid(storedOwner, me.userUuid)) {
                    resetOwnerState(me.userUuid, me)
                } else {
                    bindOwner(me.userUuid, me)
                }
                identityReady = true
                idle.values.toList().forEach { it.evaluate() }
                threads.request()
                return@launch
            }
        }
    }

    private fun bindOwner(userUuid: String, me: ProfileMe) {
        owner = userUuid
        disk?.setOwner(userUuid)
        runtime.rememberSessionOwner(userUuid)
        runtime.rememberSessionIdentity(me.toStoredIdentity(userUuid))
        cache.put(FloraPreloadKeys.AUTH_ME, me)
        val disk = disk ?: return
        disk.hydrateDeferred(cache, FloraSnapshotKeys.staticLists, userUuid)
        val username = me.username.takeIf { it.isNotBlank() }
        if (username != null) {
            disk.hydrateDeferred(cache, FloraSnapshotKeys.handleKeys(username), userUuid)
        }
        disk.hydrateDeferredAfterChatList(cache, userUuid)
    }

    /**
     * Owner changed for the same auth boundary (e.g. restored tokens belonged to another
     * account): drop queued jobs, L1 and D1, reset the idle chain and bind the new owner.
     */
    private fun resetOwnerState(userUuid: String, me: ProfileMe) {
        jobs.values.toList().forEach { it.cancel() }
        threads.pause()
        cache.clear()
        disk?.wipe()
        resetStages()
        bindOwner(userUuid, me)
    }

    /** Re-checks `/me` (TTL-cached) on gate reopen after the chain completed. */
    private fun verifyOwnerWhenComplete() {
        val expected = owner ?: return
        if (disposed || ownerCheckJob?.isActive == true) return
        ownerCheckJob = scope.launch {
            val me = me(force = false) ?: return@launch
            val userUuid = me.userUuid.takeIf { it.isNotBlank() } ?: return@launch
            if (disposed) return@launch
            if (!sameThreadUuid(expected, userUuid)) {
                resetOwnerState(userUuid, me)
                identityReady = true
                idle.values.toList().forEach { it.evaluate() }
                threads.request()
            }
        }
    }

    fun onRoute(next: FloraRoute) {
        route = next
        idle.values.toList().forEach { it.evaluate() }
        threads.request()
    }

    private fun activeThread(): String? = if (route.surface == FloraSurface.MESSAGES_THREAD) {
        route.param(FloraDeepLinks.PARAM_CONVERSATION_UUID) ?: controller.activeThreadUuid()
    } else controller.activeThreadUuid()

    fun requestThreads() { threads.request() }

    private fun finish(stage: IdleTabStage) {
        if (disposed || complete.containsKey(stage)) return
        val now = System.currentTimeMillis()
        complete[stage] = now
        markIdleTabPreloadComplete(stage, now)
        if (stage == IdleTabStage.MESSAGES) threads.request()
        // Evaluate only the successor to avoid recursively re-evaluating the current skip.
        IdleTabStage.entries.getOrNull(stage.ordinal + 1)?.let { idle[it]?.evaluate() }
    }

    private fun enqueue(stage: IdleTabStage) {
        val machine = idle.getValue(stage)
        if (!retryGate.canAttempt(stage, System.currentTimeMillis())) {
            machine.unlatch()
            return
        }
        serializer.enqueue(owners.getValue(stage), job = { release ->
            jobs[stage] = scope.launch {
                try {
                    val succeeded = preload(stage)
                    currentCoroutineContext().ensureActive()
                    if (succeeded) {
                        retryGate.onSuccess(stage)
                        finish(stage)
                    } else {
                        // Failed stages stay incomplete and unlatch for a later gate pass.
                        retryGate.onFailure(stage, System.currentTimeMillis())
                    }
                } finally {
                    jobs.remove(stage)
                    if (!complete.containsKey(stage)) machine.unlatch()
                    release()
                }
            }
        }, shouldRun = {
            val previous = stage.predecessor
            val previousAt = complete[previous]
            canRunQueuedIdleTabPrefetch(IdleTabPrefetchFireGate(disposed,
                "android", gateOpen, canRun(), settledSource.isSettled(), machine.quietForMs(),
                route.surface.stackKey == stage.name.lowercase(Locale.ROOT),
                previous == null || previousAt != null,
                previousAt?.let { System.currentTimeMillis() - it }
                    ?: if (previous == null) IDLE_TAB_PRELOAD_SERIAL_GAP_MS else 0L))
        }, onAbort = { machine.unlatch(); machine.evaluate() })
    }

    private suspend fun me(force: Boolean = false): ProfileMe? =
        cache.fetch(FloraPreloadKeys.AUTH_ME, force = force) { profile.getMe() }

    /**
     * Loads one idle stage. Returns true when every required key resolved
     * (empty lists count as success, a missing username skips the handle
     * requests as success); a null fetch is a failure that keeps the stage
     * incomplete for a later retry.
     */
    private suspend fun preload(stage: IdleTabStage): Boolean {
        return when (stage) {
        IdleTabStage.MESSAGES -> preloadStageLoaders(
            listOf(
                { cache.fetch(FloraPreloadKeys.MESSAGES_CONVERSATIONS) { messages.loadConversations() } },
                { cache.fetch(FloraPreloadKeys.MESSAGES_GROUPS) { messages.listGroups() } },
                { cache.fetch(FloraPreloadKeys.MESSAGES_OVERLAY) { messages.getOverlay() } },
                {
                    cache.fetch(FloraPreloadKeys.MESSAGES_VIEWER_UUID) {
                        me()?.userUuid?.takeIf(String::isNotBlank)
                    }
                },
            ),
        )
        IdleTabStage.NOTIFICATIONS -> cache.fetch(
            FloraPreloadKeys.NOTIFICATIONS_ALL,
            FloraPreloadTtl.NOTIFICATIONS_MS,
        ) { notifications.list("all", "", 100) } != null
        IdleTabStage.PROFILE -> {
            val username = me()?.username?.takeIf(String::isNotBlank) ?: return true
            preloadStageLoaders(
                listOf(
                    { cache.fetch(FloraPreloadKeys.profile(username)) { profile.getProfile(username) } },
                    {
                        cache.fetch(FloraPreloadKeys.profilePosts(username)) {
                            profile.getProfilePosts(username)
                        }
                    },
                ),
            )
        }
        IdleTabStage.MUSIC -> preloadStageLoaders(
            listOf(
                { cache.fetch(FloraPreloadKeys.MUSIC_LIBRARY) { music.library() } },
                { cache.fetch(FloraPreloadKeys.MUSIC_PLAYLISTS) { music.playlists() } },
            ),
        )
        IdleTabStage.PEOPLE -> coroutineScope {
            val recommended = async {
                cache.fetch(FloraPreloadKeys.PEOPLE_RECOMMENDED) { people.recommended() }
            }
            val identity = async { me() }
            val username = identity.await()?.username?.takeIf(String::isNotBlank)
            val follows = if (username == null) emptyList() else listOf(
                async {
                    cache.fetch(FloraPreloadKeys.peopleFollowers(username)) {
                        people.followers(username)
                    }
                },
                async {
                    cache.fetch(FloraPreloadKeys.peopleFollowing(username)) {
                        people.following(username)
                    }
                },
            )
            (listOf(recommended) + follows).awaitAll().all { it != null }
        }
        IdleTabStage.COMMUNITIES -> coroutineScope {
            val recommended = async {
                cache.fetch(FloraPreloadKeys.COMMUNITIES_RECOMMENDED) { communities.recommended() }
            }
            val owned = async {
                cache.fetch(FloraPreloadKeys.COMMUNITIES_OWNED) { communities.owned() }
            }
            val identity = async { me() }
            val username = identity.await()?.username?.takeIf(String::isNotBlank)
            val subscriptions = if (username == null) null else async {
                cache.fetch(FloraPreloadKeys.communitiesSubscriptions(username)) {
                    communities.subscriptions(username)
                }
            }
            (listOf(recommended, owned) + listOfNotNull(subscriptions))
                .awaitAll().all { it != null }
        }
        IdleTabStage.SETTINGS -> preloadStageLoaders(
            listOf(
                { cache.fetch(FloraPreloadKeys.SETTINGS_ME) { settings.getMe() } },
                { cache.fetch(FloraPreloadKeys.SETTINGS_SECURITY) { settings.getSecurityStatus() } },
                { cache.fetch(FloraPreloadKeys.SETTINGS_FEED) { settings.getFeedSettings() } },
                { cache.fetch(FloraPreloadKeys.SETTINGS_PRIVACY) { settings.getPrivacySettings() } },
            ),
        )
        IdleTabStage.SEARCH -> {
            val candidates = selectSearchPreloadCandidates(
                lastSuccess = cache.lastSearchSuccess(),
                ageMs = { scope, query -> cache.ageMs(FloraPreloadKeys.search(scope, query)) },
            )
            var allOk = true
            for ((scope, query) in candidates) {
                currentCoroutineContext().ensureActive()
                val loaded = cache.fetch<List<Any>>(
                    FloraPreloadKeys.search(scope, query),
                    FloraPreloadTtl.SEARCH_MS,
                ) {
                    when (scope) {
                        "feed" -> feed.search(query, 40)
                        "people" -> people.search(query, 40)
                        "communities" -> communities.search(query, 0, 40)
                        "music" -> music.searchTracks(query, 40)
                        else -> null
                    }
                }
                if (loaded == null) allOk = false
            }
            allOk
        }
        IdleTabStage.CONTRIBUTE -> true
        }
    }

    fun dispose() {
        if (disposed) return
        disposed = true
        ownerCheckJob?.cancel()
        idle.values.forEach { it.dispose() }
        threads.pause()
        serializer.dispose()
        scope.cancel()
    }
}

/** Debounces route/close/settle signals and shares the tab serializer's single-flight budget. */
internal class ChatThreadsPrefetcher(
    private val scope: CoroutineScope,
    private val cache: FloraDataCache,
    private val serializer: IdleTabPreloadSerializer,
    private val loadMessages: suspend (String, String?) -> ThreadMessagesPage?,
    private val canRun: () -> Boolean,
    private val activeThread: () -> String?,
    private val now: () -> Long = { System.currentTimeMillis() },
    private val schedule: IdlePreloadSchedule = coroutineSchedule(scope),
) {
    private val owner = Any()
    private var debounce: (() -> Unit)? = null
    private var running: Job? = null

    fun request() {
        pause()
        if (!canRun()) return
        debounce = schedule(IDLE_TAB_PRELOAD_QUIET_MS) {
            debounce = null
            serializer.enqueue(owner, job = { release ->
                running = scope.launch {
                    try { prefetch() } finally { release() }
                }
            }, shouldRun = canRun)
        }
    }

    fun pause() {
        debounce?.invoke()
        debounce = null
        serializer.dropQueued(owner)
        running?.cancel()
        running = null
    }

    private fun probe(uuid: String): ThreadFreshnessProbe? {
        val key = FloraPreloadKeys.threadFirst(uuid)
        val page = cache.peek<ThreadMessagesPage>(key) ?: return null
        val age = cache.ageMs(key) ?: return null
        return ThreadFreshnessProbe(true, page.items.lastOrNull()?.createdAt,
            now() - age, false, false)
    }

    private suspend fun prefetch() {
        val conversations = cache.peek<MessagesConversationsPage>(FloraPreloadKeys.MESSAGES_CONVERSATIONS)
            ?.items.orEmpty()
        val groups = cache.peek<List<MessagesGroup>>(FloraPreloadKeys.MESSAGES_GROUPS).orEmpty()
        val candidates = selectThreadPrefetchCandidates(conversations, groups,
            { uuid, _ -> probe(uuid) }, ::probe,
            { cache.peek<Any>(FloraPreloadKeys.groupDetail(it)) != null }, activeThread(), now())
        for (candidate in candidates) {
            currentCoroutineContext().ensureActive()
            if (!canRun()) return
            if (sameThreadUuid(candidate.conversationUuid, activeThread()) || !candidate.needsMessages) continue
            cache.fetch(FloraPreloadKeys.threadFirst(candidate.conversationUuid),
                FloraPreloadTtl.THREAD_PREFETCH_REFRESH_MS) {
                if (!canRun() || sameThreadUuid(candidate.conversationUuid, activeThread())) null
                else loadMessages(candidate.conversationUuid,
                    candidate.otherUserUuid.takeIf(String::isNotEmpty))
            }
        }
    }
}
