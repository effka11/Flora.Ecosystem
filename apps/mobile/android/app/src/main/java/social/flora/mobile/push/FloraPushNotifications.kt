package social.flora.mobile.push

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.Build
import android.util.LruCache
import androidx.annotation.RequiresApi
import androidx.core.app.NotificationCompat
import androidx.core.app.Person
import androidx.core.net.toUri
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.URL
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import social.flora.mobile.BuildConfig
import social.flora.mobile.R
import social.flora.mobile.shell.FloraShellActivity
import social.flora.platform.DeepLinkRouter
import social.flora.platform.PushChannelSpec
import social.flora.platform.PushChannels
import social.flora.platform.PushCopy
import social.flora.platform.PushDisplayFields
import social.flora.platform.PushNotificationKind
import social.flora.platform.PushNotificationRequest
import social.flora.platform.PushPlan

/**
 * Android notification manager glue for the debug shell: channels, runtime
 * permission check, grouped MessagingStyle notifications per conversation and
 * deep-link tap intents into [FloraShellActivity]. Title/body are never logged.
 */
object FloraPushNotifications {
    const val PERMISSION_REQUEST_CODE = 4401

    private const val AVATAR_CONNECT_TIMEOUT_MS = 2_000
    private const val AVATAR_READ_TIMEOUT_MS = 2_500
    private const val AVATAR_MAX_DIMENSION = 256
    private const val MAX_AVATAR_BYTES = 2L * 1024 * 1024
    private const val AVATAR_CACHE_KB = 8 * 1024
    private const val MAX_TRACKED_POSTS = 64

    private val avatarScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val avatarCache = object : LruCache<String, Bitmap>(AVATAR_CACHE_KB) {
        override fun sizeOf(key: String, value: Bitmap): Int =
            (value.byteCount / 1024).coerceAtLeast(1)
    }

    private data class NotificationSlot(val key: String, val id: Int)

    private val postLock = Any()
    private var postCounter = 0L

    // Guarded by [postLock].
    private val latestPostBySlot = LinkedHashMap<NotificationSlot, Long>()

    fun ensureChannels(context: Context, copy: PushCopy = FloraPushRuntime.pushCopy(context)) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val manager = context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        for (spec in PushChannels.specs(copy)) {
            manager.createNotificationChannel(buildChannel(spec))
        }
    }

    @RequiresApi(Build.VERSION_CODES.O)
    private fun buildChannel(spec: PushChannelSpec): NotificationChannel =
        NotificationChannel(spec.id, spec.name, spec.importance).apply {
            spec.vibrationPatternMs?.takeIf { it.isNotEmpty() }?.let { pattern ->
                enableVibration(true)
                vibrationPattern = pattern.toLongArray()
            }
        }

    private fun notificationManager(context: Context): NotificationManager =
        context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager

    fun notificationsAllowed(context: Context): Boolean {
        if (
            Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return false
        }
        return notificationManager(context).areNotificationsEnabled()
    }

    /** Requests POST_NOTIFICATIONS on API 33+; callers decide when to prompt. */
    fun requestPermission(activity: Activity): Boolean {
        if (Build.VERSION.SDK_INT < 33) return notificationsAllowed(activity)
        if (notificationsAllowed(activity)) return true
        activity.requestPermissions(
            arrayOf(Manifest.permission.POST_NOTIFICATIONS),
            PERMISSION_REQUEST_CODE,
        )
        return false
    }

    fun dispatch(context: Context, plan: PushPlan) {
        when (plan) {
            is PushPlan.Show -> post(context, plan.request)
            is PushPlan.Dismiss -> cancelKeys(context, plan.keys)
            is PushPlan.Ignore -> Unit
        }
    }

    @SuppressLint("MissingPermission")
    fun post(context: Context, request: PushNotificationRequest) {
        val appContext = context.applicationContext ?: context
        ensureChannels(appContext)
        if (!notificationsAllowed(appContext)) return
        val copy = FloraPushRuntime.pushCopy(appContext)
        val postToken = beginPost(request)
        val avatarUrl = request.avatarUrl?.takeIf { PushDisplayFields.isTrustedAvatarUrl(it) }
        val cachedAvatar = avatarUrl?.let { avatarCache.get(it) }
        notify(appContext, request, copy, cachedAvatar)
        if (avatarUrl == null || cachedAvatar != null) return
        avatarScope.launch {
            val loaded = loadAvatar(avatarUrl) ?: return@launch
            avatarCache.put(avatarUrl, loaded)
            if (!isLatestPost(request, postToken)) return@launch
            if (!notificationsAllowed(appContext)) return@launch
            notify(appContext, request, copy, loaded, onlyAlertOnce = true)
        }
    }

    @SuppressLint("MissingPermission")
    private fun notify(
        context: Context,
        request: PushNotificationRequest,
        copy: PushCopy,
        avatar: Bitmap?,
        onlyAlertOnce: Boolean = false,
    ) {
        val builder = NotificationCompat.Builder(context, request.channelId)
            .setSmallIcon(R.drawable.notification_icon)
            .setContentTitle(request.title)
            .setContentText(request.body)
            .setAutoCancel(true)
            .setOnlyAlertOnce(onlyAlertOnce)
            .setWhen(request.timestampMs)
            .setShowWhen(true)
            .setPriority(
                if (request.kind == PushNotificationKind.NOTIFICATION) {
                    NotificationCompat.PRIORITY_DEFAULT
                } else {
                    NotificationCompat.PRIORITY_HIGH
                },
            )
            .setCategory(
                if (request.kind == PushNotificationKind.NOTIFICATION) {
                    NotificationCompat.CATEGORY_SOCIAL
                } else {
                    NotificationCompat.CATEGORY_MESSAGE
                },
            )
        if (request.groupKey != null) builder.setGroup(request.groupKey)
        if (avatar != null) builder.setLargeIcon(avatar)

        if (request.kind == PushNotificationKind.NOTIFICATION) {
            builder.setStyle(NotificationCompat.BigTextStyle().bigText(request.body))
        } else {
            val localUser = Person.Builder()
                .setName(copy.localUserName)
                .setKey("flora-local-user")
                .build()
            val sender = Person.Builder()
                .setName(request.title)
                .setKey(request.senderUserUuid?.takeIf { it.isNotBlank() } ?: "flora-sender")
                .setImportant(true)
                .build()
            builder.setStyle(
                NotificationCompat.MessagingStyle(localUser)
                    .setGroupConversation(false)
                    .addMessage(request.body, request.timestampMs, sender),
            )
        }

        val pendingIntent = contentIntent(context, request)
        if (pendingIntent != null) builder.setContentIntent(pendingIntent)

        notificationManager(context).notify(
            request.notificationKey,
            request.notificationId,
            builder.build(),
        )
    }

    fun cancelKeys(context: Context, keys: List<String>) {
        val manager = notificationManager(context)
        for (key in keys) {
            if (key.isBlank()) continue
            invalidatePost(NotificationSlot(key, key.hashCode()))
            manager.cancel(key, key.hashCode())
        }
    }

    private fun beginPost(request: PushNotificationRequest): Long = synchronized(postLock) {
        postCounter += 1L
        val slot = NotificationSlot(request.notificationKey, request.notificationId)
        latestPostBySlot.remove(slot)
        latestPostBySlot[slot] = postCounter
        while (latestPostBySlot.size > MAX_TRACKED_POSTS) {
            val iterator = latestPostBySlot.entries.iterator()
            if (!iterator.hasNext()) break
            iterator.next()
            iterator.remove()
        }
        postCounter
    }

    private fun isLatestPost(request: PushNotificationRequest, token: Long): Boolean =
        synchronized(postLock) {
            latestPostBySlot[
                NotificationSlot(request.notificationKey, request.notificationId),
            ] == token
        }

    private fun invalidatePost(slot: NotificationSlot) {
        synchronized(postLock) { latestPostBySlot.remove(slot) }
    }

    private fun contentIntent(
        context: Context,
        request: PushNotificationRequest,
    ): PendingIntent? {
        val deepLink = request.deepLink ?: return null
        // `flora-dev://` — debug-схема: в release пуш-ссылка с ней отклоняется.
        if (DeepLinkRouter.resolve(deepLink, allowDevScheme = BuildConfig.DEBUG) == null) return null
        val intent = Intent(Intent.ACTION_VIEW, deepLink.toUri()).apply {
            setClass(context, FloraShellActivity::class.java)
            addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
        }
        return PendingIntent.getActivity(
            context,
            request.notificationId,
            intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }

    private fun loadAvatar(url: String?): Bitmap? {
        if (url == null || !PushDisplayFields.isTrustedAvatarUrl(url)) return null
        var connection: HttpURLConnection? = null
        try {
            connection = URL(url).openConnection() as? HttpURLConnection ?: return null
            connection.connectTimeout = AVATAR_CONNECT_TIMEOUT_MS
            connection.readTimeout = AVATAR_READ_TIMEOUT_MS
            connection.instanceFollowRedirects = false
            connection.setRequestProperty("Accept", "image/png,image/jpeg,image/webp")
            connection.connect()
            if (connection.responseCode !in 200..299) return null
            val length = connection.contentLengthLong
            if (length > MAX_AVATAR_BYTES) return null
            val bytes = connection.inputStream.use { readBounded(it) } ?: return null
            return decodeAvatar(bytes)
        } catch (_: Exception) {
            return null
        } finally {
            connection?.disconnect()
        }
    }

    private fun readBounded(input: java.io.InputStream): ByteArray? {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        var total = 0L
        while (true) {
            val count = input.read(buffer)
            if (count < 0) break
            total += count
            if (total > MAX_AVATAR_BYTES) return null
            output.write(buffer, 0, count)
        }
        return output.toByteArray()
    }

    private fun decodeAvatar(bytes: ByteArray): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        var sampleSize = 1
        while (
            bounds.outWidth / sampleSize > AVATAR_MAX_DIMENSION ||
            bounds.outHeight / sampleSize > AVATAR_MAX_DIMENSION
        ) {
            sampleSize *= 2
        }
        val options = BitmapFactory.Options().apply { inSampleSize = sampleSize }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    }
}
