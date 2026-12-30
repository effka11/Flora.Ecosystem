package expo.modules.florasecurepush

import android.content.Context

/**
 * Cold-start copy of the FCM registration token.
 *
 * `FirebaseMessagingService.onNewToken` may run before the JS runtime is alive and
 * does not repeat for the same token, so the native side owns the value and the JS
 * wrapper reads it back. A registration token is a device-scoped identifier, not a
 * secret, so plain SharedPreferences is enough. The token is never logged.
 */
internal class PushTokenStore(context: Context) {
  private val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

  fun set(token: String) {
    val normalized = token.trim().take(MAX_TOKEN_LENGTH)
    if (normalized.isEmpty()) return
    prefs.edit().putString(KEY_TOKEN, normalized).apply()
  }

  fun get(): String? =
    prefs.getString(KEY_TOKEN, null)
      ?.trim()
      ?.take(MAX_TOKEN_LENGTH)
      ?.takeIf { it.isNotEmpty() }

  fun clear() {
    prefs.edit().remove(KEY_TOKEN).apply()
  }

  private companion object {
    const val PREFS = "flora_secure_push_token_v1"
    const val KEY_TOKEN = "fcm_token"

    /** FCM tokens stay far below 4 KiB; the bound rejects foreign garbage. */
    const val MAX_TOKEN_LENGTH = 4096
  }
}
