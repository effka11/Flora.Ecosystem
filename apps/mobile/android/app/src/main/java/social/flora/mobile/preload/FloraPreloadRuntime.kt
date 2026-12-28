package social.flora.mobile.preload

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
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
import social.flora.platform.system.connectivity.ConnectivityLogic

val LocalFloraDataCache = staticCompositionLocalOf<FloraDataCache?> { null }
val LocalFloraPreloadController = staticCompositionLocalOf<FloraPreloadController?> { null }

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
    val cache = remember(runtime, enabled) { if (enabled) FloraDataCache() else FloraDataCache.noOp() }
    val controller = remember(runtime, enabled) { HostPreloadController() }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(runtime, enabled, settledSource, lifecycle, cache) {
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
                        session = if (isAuthenticated) {
                            PreloadSession(scope, runtime, cache, controller, settledSource)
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
        }
    }
    CompositionLocalProvider(LocalFloraDataCache provides cache,
        LocalFloraPreloadController provides controller, content = content)
}

internal fun preloadSessionShouldReset(wasAuthenticated: Boolean, nowAuthenticated: Boolean): Boolean =
    wasAuthenticated != nowAuthenticated

private fun coroutineSchedule(scope: CoroutineScope): IdlePreloadSchedule = { wait, callback ->
    val job = scope.launch { delay(wait); callback() }
    val cancel: () -> Unit = { job.cancel() }
    cancel
}

/** All mutable scheduler state is confined to Dispatchers.Main.immediate. */
private class PreloadSession(
    parentScope: CoroutineScope,
    private val runtime: FloraRuntime,
    private val cache: FloraDataCache,
    private val controller: HostPreloadController,
    private val settledSource: PreloadSettledSource,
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
                if (owner != null && !sameThreadUuid(owner, me.userUuid)) {
                    jobs.values.toList().forEach { it.cancel() }
                    threads.pause()
                    cache.clear()
                    cache.put(FloraPreloadKeys.AUTH_ME, me)
                    resetStages()
                }
                owner = me.userUuid
                identityReady = true
                idle.values.toList().forEach { it.evaluate() }
                threads.request()
                return@launch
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
        IdleTabStage.MESSAGES -> listOf(
            cache.fetch(FloraPreloadKeys.MESSAGES_CONVERSATIONS) { messages.loadConversations() },
            cache.fetch(FloraPreloadKeys.MESSAGES_GROUPS) { messages.listGroups() },
            cache.fetch(FloraPreloadKeys.MESSAGES_OVERLAY) { messages.getOverlay() },
            cache.fetch(FloraPreloadKeys.MESSAGES_VIEWER_UUID) {
                me()?.userUuid?.takeIf(String::isNotBlank)
            },
        ).all { it != null }
        IdleTabStage.NOTIFICATIONS -> cache.fetch(
            FloraPreloadKeys.NOTIFICATIONS_ALL,
            FloraPreloadTtl.NOTIFICATIONS_MS,
        ) { notifications.list("all", "", 100) } != null
        IdleTabStage.PROFILE -> {
            val username = me()?.username?.takeIf(String::isNotBlank) ?: return true
            cache.fetch(FloraPreloadKeys.profile(username)) { profile.getProfile(username) } != null &&
                cache.fetch(FloraPreloadKeys.profilePosts(username)) {
                    profile.getProfilePosts(username)
                } != null
        }
        IdleTabStage.MUSIC -> cache.fetch(FloraPreloadKeys.MUSIC_LIBRARY) { music.library() } != null &&
            cache.fetch(FloraPreloadKeys.MUSIC_PLAYLISTS) { music.playlists() } != null
        IdleTabStage.PEOPLE -> {
            if (cache.fetch(FloraPreloadKeys.PEOPLE_RECOMMENDED) { people.recommended() } == null) {
                return false
            }
            val username = me()?.username?.takeIf(String::isNotBlank) ?: return true
            cache.fetch(FloraPreloadKeys.peopleFollowers(username)) {
                people.followers(username)
            } != null && cache.fetch(FloraPreloadKeys.peopleFollowing(username)) {
                people.following(username)
            } != null
        }
        IdleTabStage.COMMUNITIES -> {
            if (cache.fetch(FloraPreloadKeys.COMMUNITIES_RECOMMENDED) { communities.recommended() } == null) {
                return false
            }
            if (cache.fetch(FloraPreloadKeys.COMMUNITIES_OWNED) { communities.owned() } == null) {
                return false
            }
            val username = me()?.username?.takeIf(String::isNotBlank) ?: return true
            cache.fetch(FloraPreloadKeys.communitiesSubscriptions(username)) {
                communities.subscriptions(username)
            } != null
        }
        IdleTabStage.SETTINGS -> listOf(
            cache.fetch(FloraPreloadKeys.SETTINGS_ME) { settings.getMe() },
            cache.fetch(FloraPreloadKeys.SETTINGS_SECURITY) { settings.getSecurityStatus() },
            cache.fetch(FloraPreloadKeys.SETTINGS_FEED) { settings.getFeedSettings() },
            cache.fetch(FloraPreloadKeys.SETTINGS_PRIVACY) { settings.getPrivacySettings() },
        ).all { it != null }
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
