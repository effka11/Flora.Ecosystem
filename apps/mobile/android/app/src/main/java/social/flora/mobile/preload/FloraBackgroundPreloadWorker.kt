package social.flora.mobile.preload

import android.content.Context
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.io.File
import java.util.Locale
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withTimeoutOrNull
import social.flora.ffi.FloraSessionState
import social.flora.mobile.app.FloraRuntime
import social.flora.mobile.feature.communities.CommunitiesApi
import social.flora.mobile.feature.feed.FeedApi
import social.flora.mobile.feature.feed.applyFeedPage
import social.flora.mobile.feature.messages.MessagesApi
import social.flora.mobile.feature.music.MusicApi
import social.flora.mobile.feature.people.PeopleApi
import social.flora.platform.system.cache.DiskCachePolicy

/** Schedules and cancels the WorkManager jobs of the background preload (§7). */
object FloraBackgroundPreload {
    internal const val KEY_CONVERSATION_UUID = "conversationUuid"

    fun schedulePeriodic(context: Context) {
        val app = context.applicationContext ?: context
        val request = PeriodicWorkRequestBuilder<FloraBackgroundPreloadWorker>(
            BackgroundPreloadPolicy.PERIOD_HOURS,
            TimeUnit.HOURS,
            BackgroundPreloadPolicy.FLEX_MINUTES,
            TimeUnit.MINUTES,
        )
            .setConstraints(
                Constraints.Builder()
                    .setRequiredNetworkType(NetworkType.UNMETERED)
                    .setRequiresBatteryNotLow(true)
                    .build(),
            )
            .addTag(BackgroundPreloadPolicy.TAG)
            .build()
        runCatching {
            WorkManager.getInstance(app).enqueueUniquePeriodicWork(
                BackgroundPreloadPolicy.PERIODIC_WORK_NAME,
                ExistingPeriodicWorkPolicy.KEEP,
                request,
            )
        }
    }

    /** Push-triggered warm of one DM conversation; groups stay metrics-gated (§14). */
    fun scheduleChatWarm(context: Context, conversationUuid: String) {
        val app = context.applicationContext ?: context
        val uuid = conversationUuid.trim()
        if (uuid.isEmpty()) return
        val request = OneTimeWorkRequestBuilder<FloraBackgroundPreloadWorker>()
            .setConstraints(
                Constraints.Builder()
                    .setRequiredNetworkType(NetworkType.CONNECTED)
                    .setRequiresBatteryNotLow(true)
                    .build(),
            )
            .setInputData(workDataOf(KEY_CONVERSATION_UUID to uuid))
            .addTag(BackgroundPreloadPolicy.TAG)
            .build()
        runCatching {
            WorkManager.getInstance(app).enqueueUniqueWork(
                BackgroundPreloadPolicy.chatWarmWorkName(uuid),
                ExistingWorkPolicy.KEEP,
                request,
            )
        }
    }

    fun cancelAll(context: Context) {
        val app = context.applicationContext ?: context
        runCatching { WorkManager.getInstance(app).cancelAllWorkByTag(BackgroundPreloadPolicy.TAG) }
    }
}

/**
 * Background preload worker: periodic refresh of existing D1 snapshots and the
 * push-triggered chat warm. It never runs while the app is in the foreground,
 * never logs payloads, relies on the encrypted owner binding for ownership and
 * caps each run by the policy budget.
 */
class FloraBackgroundPreloadWorker(
    appContext: Context,
    params: WorkerParameters,
) : CoroutineWorker(appContext, params) {
    override suspend fun doWork(): Result {
        if (isForeground()) return Result.success()
        val context = applicationContext
        val runtime = runCatching { FloraRuntime.application(context) }.getOrNull()
            ?: return Result.success()
        val state = withTimeoutOrNull(SESSION_WAIT_MS) {
            runtime.sessionStore.state.first { it !is FloraSessionState.Loading }
        } ?: return Result.success()
        if (state !is FloraSessionState.Authenticated) return Result.success()
        val owner = runtime.storedSessionOwner()?.takeIf { it.isNotBlank() }
            ?: return Result.success()
        val snapshots = FloraDiskSnapshots(File(context.cacheDir, DiskCachePolicy.DATA_CACHE_DIRECTORY))
        val conversationUuid = inputData.getString(FloraBackgroundPreload.KEY_CONVERSATION_UUID)
        return if (conversationUuid == null) {
            refreshPeriodic(runtime, snapshots, owner)
        } else {
            warmChat(runtime, snapshots, owner, conversationUuid)
        }
    }

    private fun isForeground(): Boolean =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

    private suspend fun refreshPeriodic(
        runtime: FloraRuntime,
        snapshots: FloraDiskSnapshots,
        owner: String,
    ): Result {
        val keys = BackgroundPreloadPolicy.periodicRefreshKeys(snapshots.keys().toSet())
        if (keys.isEmpty()) return Result.success()
        withTimeoutOrNull(BackgroundPreloadPolicy.RUN_TIMEOUT_MS) {
            val messages = MessagesApi(runtime.apiClient)
            val feed = FeedApi(runtime.apiClient)
            val people = PeopleApi(runtime.apiClient)
            val communities = CommunitiesApi(runtime.apiClient)
            val music = MusicApi(runtime.apiClient)
            var requests = 0
            for (key in keys) {
                if (requests >= BackgroundPreloadPolicy.MAX_REQUESTS_PER_RUN || isForeground()) break
                requests += 1
                val value: Any? = when (key) {
                    FloraPreloadKeys.MESSAGES_CONVERSATIONS -> messages.loadConversations()
                    FloraPreloadKeys.MESSAGES_GROUPS -> messages.listGroups()
                    FloraPreloadKeys.MESSAGES_OVERLAY -> messages.getOverlay()
                    FloraPreloadKeys.feed("recommendations") ->
                        feed.recommendations()?.let(::applyFeedPage)
                    FloraPreloadKeys.feed("subscriptions") ->
                        feed.subscriptions()?.let(::applyFeedPage)
                    FloraPreloadKeys.PEOPLE_RECOMMENDED -> people.recommended()
                    FloraPreloadKeys.COMMUNITIES_RECOMMENDED -> communities.recommended()
                    FloraPreloadKeys.COMMUNITIES_OWNED -> communities.owned()
                    FloraPreloadKeys.MUSIC_LIBRARY -> music.library()
                    FloraPreloadKeys.MUSIC_PLAYLISTS -> music.playlists()
                    else -> null
                }
                if (value != null && !isForeground()) snapshots.put(key, value, owner)
            }
        }
        return Result.success()
    }

    private suspend fun warmChat(
        runtime: FloraRuntime,
        snapshots: FloraDiskSnapshots,
        owner: String,
        conversationUuid: String,
    ): Result {
        val uuid = conversationUuid.trim().lowercase(Locale.ROOT)
        if (uuid.isEmpty()) return Result.success()
        val messages = MessagesApi(runtime.apiClient)
        // Budget: exactly two requests (conversations + first thread page, ciphertext only).
        val conversations = messages.loadConversations() ?: return Result.success()
        val dm = conversations.items.firstOrNull { it.conversationUuid.equals(uuid, ignoreCase = true) }
            ?: return Result.success()
        val page = messages.loadMessages(
            conversationUuid = dm.conversationUuid,
            otherUserUuid = dm.otherUserUuid.takeIf { it.isNotBlank() },
        ) ?: return Result.success()
        if (isForeground()) return Result.success()
        snapshots.put(FloraPreloadKeys.MESSAGES_CONVERSATIONS, conversations, owner)
        snapshots.put(FloraPreloadKeys.threadFirst(dm.conversationUuid), page, owner)
        return Result.success()
    }

    private companion object {
        const val SESSION_WAIT_MS = 5_000L
    }
}
