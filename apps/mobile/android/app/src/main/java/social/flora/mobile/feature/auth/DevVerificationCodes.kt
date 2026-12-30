package social.flora.mobile.feature.auth

import java.util.concurrent.ConcurrentHashMap
import social.flora.platform.AndroidHostServices

/**
 * Debug-build capture of the development verification code (`devVerificationCode`) that
 * the local API returns when SMTP is not configured. The core keeps server verification
 * and reset tokens behind the FFI boundary and never forwards the code; in debug builds
 * the host HTTP boundary observes the registration and password-reset start responses so
 * the auth screens can show and prefill the code like the legacy RN flow. Release builds
 * never install the observer.
 */
internal object DevVerificationCodes {
    private const val REGISTER_PATH = "/api/auth/register"
    private const val PASSWORD_RESET_START_PATH = "/api/auth/password-reset/start"

    private val codes = ConcurrentHashMap<String, String>()

    @Volatile
    private var attached = false

    fun attach() {
        if (attached) return
        attached = true
        AndroidHostServices.setDevVerificationCodeObserver { path, code ->
            if (path == REGISTER_PATH || path == PASSWORD_RESET_START_PATH) {
                codes[path] = code
            }
        }
    }

    fun clearRegister() {
        codes.remove(REGISTER_PATH)
    }

    fun clearPasswordReset() {
        codes.remove(PASSWORD_RESET_START_PATH)
    }

    fun takeRegister(): String? = codes.remove(REGISTER_PATH)

    fun takePasswordReset(): String? = codes.remove(PASSWORD_RESET_START_PATH)
}
