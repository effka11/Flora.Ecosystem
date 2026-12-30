package social.flora.mobile.feature.auth

import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone
import social.flora.ffi.FloraSessionState
import social.flora.ffi.SessionAuthOutcome
import social.flora.ffi.SignOutOutcome
import social.flora.ffi.contracts.SessionAuthErrorCode
import social.flora.ffi.contracts.SessionAuthStatus
import social.flora.mobile.feature.common.stripLeadingAt

/** Modes of the login surface: sign-in, 2FA challenge and password reset steps. */
enum class LoginMode {
    LOGIN,
    TWO_FACTOR,
    RESET_EMAIL,
    RESET_CODE,
    RESET_PASSWORD,
    RESET_SUCCESS,
}

/** Modes of the register surface: credentials form and email verification. */
enum class RegisterMode {
    REGISTER,
    VERIFY,
}

/** Validation failures mapped to existing `mobile.*` i18n keys. */
enum class AuthValidationIssue(val messageKey: String) {
    IDENTIFIER_REQUIRED("mobile.auth.error.identifier_required"),
    IDENTIFIER_INVALID("mobile.auth.error.identifier_invalid"),
    EMAIL_REQUIRED("mobile.auth.error.email_required"),
    EMAIL_INVALID("mobile.auth.error.email_invalid"),
    PASSWORD_REQUIRED("mobile.auth.error.password_required"),
    PASSWORD_TOO_SHORT("mobile.auth.error.password_too_short"),
    PASSWORDS_MISMATCH("mobile.auth.error.passwords_mismatch"),
    CODE_REQUIRED("mobile.auth.error.code_required"),
    NAME_REQUIRED("mobile.complete_profile.name_required"),
    USERNAME_REQUIRED("mobile.complete_profile.username_required"),
    USERNAME_INVALID("mobile.complete_profile.username_invalid"),
}

/** Outcome of one login-surface step (sign-in, 2FA or reset). */
sealed interface LoginStepResult {
    data class Continue(val mode: LoginMode, val messageKey: String? = null) : LoginStepResult

    data class Failed(val errorKey: String, val mode: LoginMode? = null) : LoginStepResult

    data object Authenticated : LoginStepResult

    data object AccountBlocked : LoginStepResult

    data object UpgradeRequired : LoginStepResult

    /** The 2FA code was refused because the core lost the pending login; retry with the password. */
    data object NeedsPassword : LoginStepResult
}

/** Outcome of one register-surface step. */
sealed interface RegisterStepResult {
    data class Continue(val mode: RegisterMode, val messageKey: String? = null) : RegisterStepResult

    data class Failed(val errorKey: String, val mode: RegisterMode? = null) : RegisterStepResult

    data object Authenticated : RegisterStepResult

    data object TwoFactorRequired : RegisterStepResult

    data object AccountBlocked : RegisterStepResult

    data object UpgradeRequired : RegisterStepResult
}

/** Outcome of the complete-profile submit. */
sealed interface ProfileStepResult {
    data object Saved : ProfileStepResult

    data class Failed(val errorKey: String) : ProfileStepResult
}

/** Localized message descriptor: i18n key plus MF1 placeholder arguments. */
data class LocalizedMessage(
    val key: String,
    val args: Map<String, String> = emptyMap(),
)

/** Public upgrade link resolved for the Android build. */
data class UpgradeLink(
    val url: String,
    val labelKey: String,
)

private val EMAIL_REGEX = Regex("^[^\\s@]+@[^\\s@]+\\.[^\\s@]+$")
private val PHONE_REGEX = Regex("^\\+?[0-9][0-9\\s\\-()]{5,19}$")
private val USERNAME_REGEX = Regex("^[a-z0-9_]{3,50}$")

fun normalizeIdentifier(value: String): String = value.trim()

fun looksLikeEmail(value: String): Boolean = EMAIL_REGEX.matches(value)

fun looksLikePhone(value: String): Boolean = PHONE_REGEX.matches(value)

/** Sign-in accepts an email address or a phone number as the account identifier. */
fun isValidIdentifier(value: String): Boolean = looksLikeEmail(value) || looksLikePhone(value)

fun validateLogin(identifier: String, password: String): AuthValidationIssue? {
    val id = normalizeIdentifier(identifier)
    if (id.isEmpty()) return AuthValidationIssue.IDENTIFIER_REQUIRED
    if (!isValidIdentifier(id)) return AuthValidationIssue.IDENTIFIER_INVALID
    if (password.isEmpty()) return AuthValidationIssue.PASSWORD_REQUIRED
    return null
}

fun validateEmail(email: String): AuthValidationIssue? {
    val value = normalizeIdentifier(email)
    if (value.isEmpty()) return AuthValidationIssue.EMAIL_REQUIRED
    if (!looksLikeEmail(value)) return AuthValidationIssue.EMAIL_INVALID
    return null
}

fun validateRegister(
    email: String,
    password: String,
    confirmPassword: String,
): AuthValidationIssue? {
    validateEmail(email)?.let { return it }
    if (password.isEmpty()) return AuthValidationIssue.PASSWORD_REQUIRED
    if (password.codePointCount(0, password.length) < MIN_PASSWORD_CODE_POINTS) {
        return AuthValidationIssue.PASSWORD_TOO_SHORT
    }
    if (password != confirmPassword) return AuthValidationIssue.PASSWORDS_MISMATCH
    return null
}

fun validateResetPassword(
    newPassword: String,
    confirmPassword: String,
): AuthValidationIssue? {
    if (newPassword.isEmpty()) return AuthValidationIssue.PASSWORD_REQUIRED
    if (newPassword.codePointCount(0, newPassword.length) < MIN_PASSWORD_CODE_POINTS) {
        return AuthValidationIssue.PASSWORD_TOO_SHORT
    }
    if (newPassword != confirmPassword) return AuthValidationIssue.PASSWORDS_MISMATCH
    return null
}

fun validateCode(code: String): AuthValidationIssue? =
    if (code.trim().isEmpty()) AuthValidationIssue.CODE_REQUIRED else null

fun normalizeUsername(value: String): String =
    stripLeadingAt(value.trim()).lowercase(Locale.ROOT)

fun isValidUsername(username: String): Boolean = USERNAME_REGEX.matches(username)

fun validateCompleteProfile(
    displayName: String,
    username: String,
): AuthValidationIssue? {
    if (displayName.trim().isEmpty()) return AuthValidationIssue.NAME_REQUIRED
    val normalized = normalizeUsername(username)
    if (normalized.isEmpty()) return AuthValidationIssue.USERNAME_REQUIRED
    if (!isValidUsername(normalized)) return AuthValidationIssue.USERNAME_INVALID
    return null
}

/** Maps a closed auth error code to a localized message key; raw server text is never used. */
fun authErrorKey(code: SessionAuthErrorCode?): String = when (code) {
    SessionAuthErrorCode.InvalidCredentials -> "mobile.auth.error.invalid_credentials"
    SessionAuthErrorCode.InvalidCode -> "mobile.auth.error.invalid_code"
    SessionAuthErrorCode.ExpiredCode -> "mobile.auth.error.expired_code"
    SessionAuthErrorCode.AccountBlocked -> "mobile.account_blocked.title"
    SessionAuthErrorCode.UpgradeRequired -> "mobile.upgrade_required.title"
    SessionAuthErrorCode.RateLimited -> "mobile.auth.error.rate_limited"
    SessionAuthErrorCode.Conflict -> "mobile.auth.error.conflict"
    SessionAuthErrorCode.Malformed -> "mobile.auth.error.malformed"
    SessionAuthErrorCode.Unavailable -> "mobile.auth.error.unavailable"
    SessionAuthErrorCode.Unknown, null -> "mobile.common.unknown_error"
}

/** Maps an FFI auth outcome to a localized error key; null when the result was accepted. */
fun authErrorKey(outcome: SessionAuthOutcome): String? = when (outcome) {
    is SessionAuthOutcome.Completed -> {
        val result = outcome.result
        when (result.status) {
            SessionAuthStatus.Rejected -> authErrorKey(result.errorCode)
            else -> result.errorCode?.let(::authErrorKey)
        }
    }

    is SessionAuthOutcome.Rejected -> "mobile.auth.error.unavailable"

    SessionAuthOutcome.Cancelled -> "mobile.common.unknown_error"
    SessionAuthOutcome.Unavailable, SessionAuthOutcome.TimedOut -> "mobile.auth.error.unavailable"
}

private fun rejectedStep(errorCode: SessionAuthErrorCode?): LoginStepResult = when (errorCode) {
    SessionAuthErrorCode.AccountBlocked -> LoginStepResult.AccountBlocked
    SessionAuthErrorCode.UpgradeRequired -> LoginStepResult.UpgradeRequired
    else -> LoginStepResult.Failed(authErrorKey(errorCode))
}

private fun registerRejectedStep(errorCode: SessionAuthErrorCode?): RegisterStepResult =
    when (errorCode) {
        SessionAuthErrorCode.AccountBlocked -> RegisterStepResult.AccountBlocked
        SessionAuthErrorCode.UpgradeRequired -> RegisterStepResult.UpgradeRequired
        else -> RegisterStepResult.Failed(authErrorKey(errorCode))
    }

private fun loginOutcomeFailure(outcome: SessionAuthOutcome): LoginStepResult = when (outcome) {
    is SessionAuthOutcome.Completed -> LoginStepResult.Failed(
        authErrorKey(outcome) ?: "mobile.common.unknown_error",
    )

    is SessionAuthOutcome.Rejected -> LoginStepResult.Failed(
        authErrorKey(outcome) ?: "mobile.common.unknown_error",
    )

    SessionAuthOutcome.Cancelled -> LoginStepResult.Failed("mobile.common.unknown_error")
    SessionAuthOutcome.Unavailable, SessionAuthOutcome.TimedOut -> LoginStepResult.Failed(
        "mobile.auth.error.unavailable",
    )
}

private fun registerOutcomeFailure(outcome: SessionAuthOutcome): RegisterStepResult =
    when (outcome) {
        is SessionAuthOutcome.Completed -> RegisterStepResult.Failed(
            authErrorKey(outcome) ?: "mobile.common.unknown_error",
        )

        is SessionAuthOutcome.Rejected -> RegisterStepResult.Failed(
            authErrorKey(outcome) ?: "mobile.common.unknown_error",
        )

        SessionAuthOutcome.Cancelled -> RegisterStepResult.Failed("mobile.common.unknown_error")
        SessionAuthOutcome.Unavailable, SessionAuthOutcome.TimedOut -> RegisterStepResult.Failed(
            "mobile.auth.error.unavailable",
        )
    }

/** Step of the login submit: authenticated, 2FA challenge, rejection or upgrade/block. */
fun signInStepResult(outcome: SessionAuthOutcome): LoginStepResult =
    if (outcome is SessionAuthOutcome.Completed) {
        val result = outcome.result
        when (result.status) {
            SessionAuthStatus.Authenticated -> LoginStepResult.Authenticated
            SessionAuthStatus.TwoFactorRequired -> LoginStepResult.Continue(
                mode = LoginMode.TWO_FACTOR,
                messageKey = "mobile.auth.error.two_factor_required",
            )

            SessionAuthStatus.Rejected -> rejectedStep(result.errorCode)
            SessionAuthStatus.VerificationPending -> LoginStepResult.Failed(
                "mobile.common.unknown_error",
            )

            SessionAuthStatus.Completed -> LoginStepResult.Failed("mobile.common.unknown_error")
        }
    } else {
        loginOutcomeFailure(outcome)
    }

/**
 * Step of the TOTP submit. A core without a pending login reports
 * `invalidCredentials`; with the password still in memory the UI retries
 * through `twoFactorPassword` ([NeedsPassword]).
 */
fun twoFactorCodeStepResult(
    outcome: SessionAuthOutcome,
    hasPassword: Boolean,
): LoginStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return loginOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.Authenticated -> LoginStepResult.Authenticated
        SessionAuthStatus.TwoFactorRequired -> LoginStepResult.Continue(
            mode = LoginMode.TWO_FACTOR,
            messageKey = "mobile.auth.error.two_factor_required",
        )

        SessionAuthStatus.Rejected -> when (result.errorCode) {
            SessionAuthErrorCode.InvalidCredentials -> if (hasPassword) {
                LoginStepResult.NeedsPassword
            } else {
                LoginStepResult.Failed(authErrorKey(result.errorCode))
            }

            else -> rejectedStep(result.errorCode)
        }

        SessionAuthStatus.VerificationPending ->
            LoginStepResult.Failed("mobile.auth.error.malformed")

        SessionAuthStatus.Completed -> LoginStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Step of the password re-check (`session.twoFactorPassword`) during a 2FA challenge. */
fun twoFactorPasswordStepResult(outcome: SessionAuthOutcome): LoginStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return loginOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.Authenticated -> LoginStepResult.Authenticated
        SessionAuthStatus.TwoFactorRequired -> LoginStepResult.Continue(
            mode = LoginMode.TWO_FACTOR,
            messageKey = "mobile.auth.error.two_factor_required",
        )

        SessionAuthStatus.Rejected -> rejectedStep(result.errorCode)
        SessionAuthStatus.VerificationPending ->
            LoginStepResult.Failed("mobile.auth.error.malformed")

        SessionAuthStatus.Completed -> LoginStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Step of the reset start: accepted challenge moves to the code step. */
fun resetStartStepResult(outcome: SessionAuthOutcome): LoginStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return loginOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.VerificationPending, SessionAuthStatus.Completed ->
            LoginStepResult.Continue(LoginMode.RESET_CODE)

        SessionAuthStatus.Rejected -> rejectedStep(result.errorCode)
        SessionAuthStatus.Authenticated -> LoginStepResult.Failed("mobile.common.unknown_error")
        SessionAuthStatus.TwoFactorRequired -> LoginStepResult.Failed("mobile.auth.error.malformed")
    }
}

/** Step of the reset code verify: accepted code moves to the new-password step. */
fun resetVerifyStepResult(outcome: SessionAuthOutcome): LoginStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return loginOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.Completed, SessionAuthStatus.VerificationPending ->
            LoginStepResult.Continue(LoginMode.RESET_PASSWORD)

        SessionAuthStatus.Rejected -> when (result.errorCode) {
            SessionAuthErrorCode.ExpiredCode -> LoginStepResult.Failed(
                errorKey = "mobile.auth.error.reset_expired",
                mode = LoginMode.RESET_EMAIL,
            )

            else -> rejectedStep(result.errorCode)
        }

        else -> LoginStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Step of the reset complete: accepted new password moves to the success step. */
fun resetCompleteStepResult(outcome: SessionAuthOutcome): LoginStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return loginOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.Completed, SessionAuthStatus.VerificationPending ->
            LoginStepResult.Continue(LoginMode.RESET_SUCCESS)

        SessionAuthStatus.Rejected -> when (result.errorCode) {
            SessionAuthErrorCode.ExpiredCode -> LoginStepResult.Failed(
                errorKey = "mobile.auth.error.reset_expired",
                mode = LoginMode.RESET_EMAIL,
            )

            else -> rejectedStep(result.errorCode)
        }

        else -> LoginStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Step of resending the reset code from the code step. */
fun resetResendStepResult(outcome: SessionAuthOutcome): LoginStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return loginOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.VerificationPending, SessionAuthStatus.Completed ->
            LoginStepResult.Continue(LoginMode.RESET_CODE)

        SessionAuthStatus.Rejected -> rejectedStep(result.errorCode)
        else -> LoginStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Back navigation inside the login surface; [LOGIN] stays at the host boundary. */
fun loginBackMode(mode: LoginMode): LoginMode? = when (mode) {
    LoginMode.LOGIN -> null
    LoginMode.TWO_FACTOR -> LoginMode.LOGIN
    LoginMode.RESET_EMAIL -> LoginMode.LOGIN
    LoginMode.RESET_CODE -> LoginMode.RESET_EMAIL
    LoginMode.RESET_PASSWORD -> LoginMode.RESET_EMAIL
    LoginMode.RESET_SUCCESS -> LoginMode.LOGIN
}

/** Step of the register submit: accepted registration waits for the email code. */
fun registerStepResult(outcome: SessionAuthOutcome): RegisterStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return registerOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.VerificationPending -> RegisterStepResult.Continue(
            mode = RegisterMode.VERIFY,
        )

        SessionAuthStatus.Authenticated -> RegisterStepResult.Authenticated
        SessionAuthStatus.TwoFactorRequired -> RegisterStepResult.TwoFactorRequired
        SessionAuthStatus.Rejected -> registerRejectedStep(result.errorCode)
        SessionAuthStatus.Completed -> RegisterStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Step of the registration code verify. */
fun registerVerifyStepResult(outcome: SessionAuthOutcome): RegisterStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return registerOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.Authenticated -> RegisterStepResult.Authenticated
        SessionAuthStatus.TwoFactorRequired -> RegisterStepResult.TwoFactorRequired
        SessionAuthStatus.Rejected -> registerRejectedStep(result.errorCode)
        SessionAuthStatus.VerificationPending ->
            RegisterStepResult.Failed("mobile.common.unknown_error")

        SessionAuthStatus.Completed -> RegisterStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Step of resending the registration code (re-submits the same email/password). */
fun registerResendStepResult(outcome: SessionAuthOutcome): RegisterStepResult {
    if (outcome !is SessionAuthOutcome.Completed) return registerOutcomeFailure(outcome)
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.VerificationPending, SessionAuthStatus.Completed ->
            RegisterStepResult.Continue(RegisterMode.VERIFY)

        SessionAuthStatus.Authenticated -> RegisterStepResult.Authenticated
        SessionAuthStatus.TwoFactorRequired -> RegisterStepResult.TwoFactorRequired
        SessionAuthStatus.Rejected -> registerRejectedStep(result.errorCode)
    }
}

/** Step of the complete-profile submit. */
fun completeProfileStepResult(outcome: SessionAuthOutcome): ProfileStepResult {
    if (outcome !is SessionAuthOutcome.Completed) {
        return ProfileStepResult.Failed(authErrorKey(outcome) ?: "mobile.common.unknown_error")
    }
    val result = outcome.result
    return when (result.status) {
        SessionAuthStatus.Completed -> if (result.errorCode == null) {
            ProfileStepResult.Saved
        } else {
            ProfileStepResult.Failed(authErrorKey(result.errorCode))
        }

        SessionAuthStatus.Rejected -> ProfileStepResult.Failed(authErrorKey(result.errorCode))
        else -> ProfileStepResult.Failed("mobile.common.unknown_error")
    }
}

/** Localized failure of `session.signOut`; null when the command completed. */
fun signOutFailedKey(outcome: SignOutOutcome): String? = when (outcome) {
    is SignOutOutcome.Completed -> null
    else -> "mobile.account_blocked.logout_error"
}

/**
 * Copy under the account-blocked wall title. Without a known duration the
 * copy neither claims a date nor that the block is permanent.
 */
fun accountBlockedBody(
    blocked: FloraSessionState.Blocked,
    formatUntil: (Long) -> String,
): LocalizedMessage {
    val untilMs = blocked.blockedUntilMs
    return when {
        blocked.permanent -> LocalizedMessage("mobile.account_blocked.body_permanent")
        untilMs != null -> LocalizedMessage(
            key = "mobile.account_blocked.body_until",
            args = mapOf("until" to formatUntil(untilMs)),
        )

        else -> LocalizedMessage("mobile.account_blocked.body_unknown")
    }
}

fun formatAccountBlockedUntil(
    untilMs: Long,
    locale: Locale,
    timeZone: TimeZone = TimeZone.getDefault(),
): String = SimpleDateFormat("d MMMM yyyy, HH:mm", locale)
    .apply { this.timeZone = timeZone }
    .format(Date(untilMs))

/**
 * Upgrade link resolver mirroring the RN `store_links.ts` fallback: an Android
 * release build points at Google Play, everything else at the Flora website.
 */
object UpgradeLinks {
    const val WEBSITE_URL: String = "https://flora.social"
    const val DOWNLOAD_URL: String = "https://flora.social/download"
    const val PLAY_STORE_PREFIX: String = "https://play.google.com/store/apps/details?id="
    const val PRODUCTION_PACKAGE: String = "social.flora.mobile"
    const val DEVELOPMENT_PACKAGE: String = "social.flora.mobile.dev"

    private val ALLOWED_PACKAGES: Set<String> = setOf(PRODUCTION_PACKAGE, DEVELOPMENT_PACKAGE)
    private val PACKAGE_PATTERN: Regex = Regex("^[A-Za-z0-9._]+$")

    fun resolve(
        platform: String,
        playStoreBuild: Boolean,
        androidPackage: String?,
    ): UpgradeLink {
        if (platform == "android" && playStoreBuild) {
            val packageName = androidPackage
                ?.trim()
                ?.takeIf { PACKAGE_PATTERN.matches(it) && it in ALLOWED_PACKAGES }
                ?: PRODUCTION_PACKAGE
            return UpgradeLink(
                url = PLAY_STORE_PREFIX + packageName,
                labelKey = "mobile.upgrade_required.open_google_play",
            )
        }
        return UpgradeLink(
            url = WEBSITE_URL,
            labelKey = "mobile.upgrade_required.open_website",
        )
    }

    /** Intent allowlist: Flora website/download pages and the Play listing of the two apps. */
    fun isAllowedUrl(url: String): Boolean {
        if (url == WEBSITE_URL || url == DOWNLOAD_URL) return true
        if (!url.startsWith(PLAY_STORE_PREFIX)) return false
        val packageName = url.removePrefix(PLAY_STORE_PREFIX)
        return PACKAGE_PATTERN.matches(packageName) && packageName in ALLOWED_PACKAGES
    }

    fun labelKeyFor(url: String): String =
        if (url.startsWith(PLAY_STORE_PREFIX)) {
            "mobile.upgrade_required.open_google_play"
        } else {
            "mobile.upgrade_required.open_website"
        }
}

/** Password policy shared with the server (`flora-auth` rejects shorter values). */
const val MIN_PASSWORD_CODE_POINTS: Int = 8
