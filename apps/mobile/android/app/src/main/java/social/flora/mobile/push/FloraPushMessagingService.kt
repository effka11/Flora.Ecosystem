package social.flora.mobile.push

import android.util.Log
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import social.flora.mobile.app.FloraRuntime
import social.flora.platform.PushPayload
import social.flora.platform.PushPayloadIntent
import social.flora.platform.PushPlan
import social.flora.platform.PushNotificationKind

/**
 * Data-only FCM service of the native Flora shell. Payload fields are
 * validated by the allowlist parser; only generic summaries are logged, never
 * keys, envelopes or message content.
 */
class FloraPushMessagingService : FirebaseMessagingService() {
    override fun onCreate() {
        super.onCreate()
        FloraPushRuntime.attach(applicationContext)
        FloraPushNotifications.ensureChannels(
            applicationContext,
            FloraPushRuntime.pushCopy(applicationContext),
        )
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val data: Map<String, String> = message.data
        val intent = PushPayload.parse(data)
        if (intent is PushPayloadIntent.Ignore) {
            Log.d(TAG, "push ignored reason=${intent.reason}")
            return
        }
        val plan = FloraPushRuntime.planner(applicationContext).plan(
            intent = intent,
            data = data,
            context = FloraPushRuntime.pushContext(applicationContext),
            dedupe = FloraPushRuntime.dedupe(applicationContext),
        )
        if (plan is PushPlan.Show && plan.request.kind == PushNotificationKind.SECURE_MESSAGE) {
            FloraPushRuntime.recordPushPreviewState(plan.request.previewState)
        }
        FloraPushNotifications.dispatch(applicationContext, plan)
        Log.d(TAG, "push plan=${plan::class.simpleName}")
    }

    override fun onNewToken(token: String) {
        FloraPushRuntime.attach(applicationContext)
        val stored = FloraPushRuntime.tokenStore(applicationContext).set(token)
        Log.d(TAG, "push token refreshed stored=$stored")
        if (stored) {
            // Sync with the server when a session is already signed in; never logs the token.
            runCatching { FloraRuntime.application(applicationContext).requestPushTokenSync() }
        }
    }

    override fun onDeletedMessages() {
        Log.d(TAG, "push messages deleted")
    }

    private companion object {
        const val TAG = "FloraPush"
    }
}
