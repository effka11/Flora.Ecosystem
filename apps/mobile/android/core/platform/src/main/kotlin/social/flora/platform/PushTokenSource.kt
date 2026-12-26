package social.flora.platform

/**
 * Push token normalization and native-first resolution (port of
 * `apps/mobile/lib/push_token_source.ts`).
 */
object PushTokenSource {
    const val MAX_TOKEN_LENGTH = 4096

    private val CONTROL_CHAR_PATTERN = Regex("[\\u0000-\\u001F\\u007F]")

    /** Trimmed, non-empty, bounded, control-character-free token or `null`. */
    fun normalize(value: Any?): String? {
        if (value !is String) return null
        val trimmed = value.trim()
        if (trimmed.isEmpty() || trimmed.length > MAX_TOKEN_LENGTH) return null
        if (CONTROL_CHAR_PATTERN.containsMatchIn(trimmed)) return null
        return trimmed
    }

    fun isUsable(value: Any?): Boolean = normalize(value) != null

    /** Non-empty native token wins; otherwise the fallback is used. */
    fun resolve(nativeToken: Any?, fallbackToken: Any?): String? =
        normalize(nativeToken) ?: normalize(fallbackToken)

    /**
     * Reads the native token first and calls [readFallback] only when the
     * native copy is unusable, so the common Android path never reaches the
     * fallback token API.
     */
    fun resolveDevice(readNative: () -> Any?, readFallback: () -> Any?): String? {
        normalize(readNative())?.let { return it }
        return normalize(readFallback())
    }
}

/**
 * Push capability policy (port of `apps/mobile/lib/push_capabilities.ts`):
 * native OS push is disabled in the development package (`social.flora.mobile.dev`)
 * and enabled in production; otherwise the explicit feature flag decides.
 */
object PushCapabilities {
    const val PRODUCTION_ANDROID_PACKAGE = "social.flora.mobile"
    const val DEVELOPMENT_ANDROID_PACKAGE = "social.flora.mobile.dev"

    fun isNativePushEnabled(
        androidPackage: String? = null,
        iosBundle: String? = null,
        extraPushEnabled: Boolean = false,
    ): Boolean {
        if (androidPackage == DEVELOPMENT_ANDROID_PACKAGE) return false
        if (androidPackage == PRODUCTION_ANDROID_PACKAGE) return true
        if (iosBundle == DEVELOPMENT_ANDROID_PACKAGE) return false
        if (iosBundle == PRODUCTION_ANDROID_PACKAGE) return true
        return extraPushEnabled
    }
}
