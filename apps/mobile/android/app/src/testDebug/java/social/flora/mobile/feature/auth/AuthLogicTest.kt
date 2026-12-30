package social.flora.mobile.feature.auth

import java.util.Locale
import java.util.TimeZone
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.FfiAbi
import social.flora.ffi.FloraSessionState
import social.flora.ffi.SessionAuthOutcome
import social.flora.ffi.SignOutOutcome
import social.flora.ffi.contracts.BridgeCommandStatus
import social.flora.ffi.contracts.CommandResultDto
import social.flora.ffi.contracts.SessionAuthErrorCode
import social.flora.ffi.contracts.SessionAuthResultDto
import social.flora.ffi.contracts.SessionAuthStatus

class AuthLogicTest {

    private fun completed(
        status: SessionAuthStatus,
        errorCode: SessionAuthErrorCode? = null,
    ): SessionAuthOutcome.Completed = SessionAuthOutcome.Completed(
        SessionAuthResultDto(
            errorCode = errorCode,
            requestId = 1L,
            status = status,
        ),
    )

    // --- validation ---------------------------------------------------------

    @Test
    fun `login validation accepts email or phone and requires a password`() {
        assertEquals(AuthValidationIssue.IDENTIFIER_REQUIRED, validateLogin("   ", "pw"))
        assertEquals(AuthValidationIssue.IDENTIFIER_INVALID, validateLogin("not-an-id", "pw"))
        assertEquals(AuthValidationIssue.PASSWORD_REQUIRED, validateLogin("user@example.com", ""))
        assertNull(validateLogin("user@example.com", "secret"))
        assertNull(validateLogin("+7 900 123-45-67", "secret"))
        assertTrue(isValidIdentifier("user@example.com"))
        assertTrue(isValidIdentifier("+79001234567"))
        assertFalse(isValidIdentifier("user@"))
        assertFalse(isValidIdentifier("abc"))
    }

    @Test
    fun `register validation checks email password length and confirmation`() {
        assertEquals(
            AuthValidationIssue.EMAIL_REQUIRED,
            validateRegister("", "password1", "password1"),
        )
        assertEquals(
            AuthValidationIssue.EMAIL_INVALID,
            validateRegister("user", "password1", "password1"),
        )
        assertEquals(
            AuthValidationIssue.PASSWORD_REQUIRED,
            validateRegister("user@example.com", "", ""),
        )
        assertEquals(
            AuthValidationIssue.PASSWORD_TOO_SHORT,
            validateRegister("user@example.com", "short", "short"),
        )
        assertEquals(
            AuthValidationIssue.PASSWORDS_MISMATCH,
            validateRegister("user@example.com", "password1", "password2"),
        )
        assertNull(validateRegister(" user@example.com ", "password1", "password1"))
    }

    @Test
    fun `reset password validation enforces length and confirmation`() {
        assertEquals(AuthValidationIssue.PASSWORD_REQUIRED, validateResetPassword("", ""))
        assertEquals(
            AuthValidationIssue.PASSWORD_TOO_SHORT,
            validateResetPassword("1234567", "1234567"),
        )
        assertEquals(
            AuthValidationIssue.PASSWORDS_MISMATCH,
            validateResetPassword("password1", "password2"),
        )
        assertNull(validateResetPassword("password1", "password1"))
    }

    @Test
    fun `code validation requires a non-blank code`() {
        assertEquals(AuthValidationIssue.CODE_REQUIRED, validateCode("  "))
        assertNull(validateCode(" 123456 "))
    }

    @Test
    fun `complete profile validation mirrors the RN username rules`() {
        assertEquals(
            AuthValidationIssue.NAME_REQUIRED,
            validateCompleteProfile("  ", "alice_01"),
        )
        assertEquals(
            AuthValidationIssue.USERNAME_REQUIRED,
            validateCompleteProfile("Alice", "@@@"),
        )
        assertEquals(
            AuthValidationIssue.USERNAME_INVALID,
            validateCompleteProfile("Alice", "ab"),
        )
        assertEquals(
            AuthValidationIssue.USERNAME_INVALID,
            validateCompleteProfile("Alice", "Alice-01"),
        )
        assertNull(validateCompleteProfile("Alice", " @Alice_01 "))
        assertEquals("alice_01", normalizeUsername(" @@Alice_01 "))
        assertTrue(isValidUsername("a".repeat(50)))
        assertFalse(isValidUsername("a".repeat(51)))
    }

    // --- error mapping ------------------------------------------------------

    @Test
    fun `every closed auth error code maps to a localized key`() {
        assertEquals(
            "mobile.auth.error.invalid_credentials",
            authErrorKey(SessionAuthErrorCode.InvalidCredentials),
        )
        assertEquals("mobile.auth.error.invalid_code", authErrorKey(SessionAuthErrorCode.InvalidCode))
        assertEquals("mobile.auth.error.expired_code", authErrorKey(SessionAuthErrorCode.ExpiredCode))
        assertEquals(
            "mobile.account_blocked.title",
            authErrorKey(SessionAuthErrorCode.AccountBlocked),
        )
        assertEquals(
            "mobile.upgrade_required.title",
            authErrorKey(SessionAuthErrorCode.UpgradeRequired),
        )
        assertEquals("mobile.auth.error.rate_limited", authErrorKey(SessionAuthErrorCode.RateLimited))
        assertEquals("mobile.auth.error.conflict", authErrorKey(SessionAuthErrorCode.Conflict))
        assertEquals("mobile.auth.error.malformed", authErrorKey(SessionAuthErrorCode.Malformed))
        assertEquals("mobile.auth.error.unavailable", authErrorKey(SessionAuthErrorCode.Unavailable))
        assertEquals("mobile.common.unknown_error", authErrorKey(SessionAuthErrorCode.Unknown))
        assertEquals("mobile.common.unknown_error", authErrorKey(null))
    }

    @Test
    fun `raw transport error text never reaches the mapped keys or steps`() {
        val rawSecret = "server says hunter2-password is wrong"
        val rejected = SessionAuthOutcome.Rejected(
            errorCode = FfiAbi.HOST_ERROR,
            error = rawSecret,
        )
        assertEquals("mobile.auth.error.unavailable", authErrorKey(rejected))
        val otherRejected = SessionAuthOutcome.Rejected(
            errorCode = FfiAbi.INVALID_ARGUMENT,
            error = rawSecret,
        )
        assertEquals("mobile.auth.error.unavailable", authErrorKey(otherRejected))
        val step = signInStepResult(rejected) as LoginStepResult.Failed
        assertEquals("mobile.auth.error.unavailable", step.errorKey)
        assertFalse(step.toString().contains("hunter2"))
        assertFalse(authErrorKey(rejected).orEmpty().contains("server"))
        assertEquals(SessionAuthOutcome.TimedOut, SessionAuthOutcome.TimedOut)
        assertEquals(
            "mobile.auth.error.unavailable",
            (signInStepResult(SessionAuthOutcome.TimedOut) as LoginStepResult.Failed).errorKey,
        )
        assertEquals(
            "mobile.common.unknown_error",
            (signInStepResult(SessionAuthOutcome.Cancelled) as LoginStepResult.Failed).errorKey,
        )
    }

    // --- login / 2FA / reset steps -----------------------------------------

    @Test
    fun `sign in step covers authenticated 2FA rejection block and upgrade`() {
        assertEquals(
            LoginStepResult.Authenticated,
            signInStepResult(completed(SessionAuthStatus.Authenticated)),
        )
        assertEquals(
            LoginStepResult.Continue(LoginMode.TWO_FACTOR, "mobile.auth.error.two_factor_required"),
            signInStepResult(completed(SessionAuthStatus.TwoFactorRequired)),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.invalid_credentials"),
            signInStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCredentials),
            ),
        )
        assertEquals(
            LoginStepResult.AccountBlocked,
            signInStepResult(completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.AccountBlocked)),
        )
        assertEquals(
            LoginStepResult.UpgradeRequired,
            signInStepResult(completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.UpgradeRequired)),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.rate_limited"),
            signInStepResult(completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.RateLimited)),
        )
    }

    @Test
    fun `two factor step retries through password only when a password is available`() {
        assertEquals(
            LoginStepResult.Authenticated,
            twoFactorCodeStepResult(completed(SessionAuthStatus.Authenticated), hasPassword = true),
        )
        assertEquals(
            LoginStepResult.NeedsPassword,
            twoFactorCodeStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCredentials),
                hasPassword = true,
            ),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.invalid_credentials"),
            twoFactorCodeStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCredentials),
                hasPassword = false,
            ),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.invalid_code"),
            twoFactorCodeStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCode),
                hasPassword = true,
            ),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.expired_code"),
            twoFactorCodeStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.ExpiredCode),
                hasPassword = true,
            ),
        )
        assertEquals(
            LoginStepResult.Continue(LoginMode.TWO_FACTOR, "mobile.auth.error.two_factor_required"),
            twoFactorCodeStepResult(completed(SessionAuthStatus.TwoFactorRequired), hasPassword = true),
        )
        assertEquals(
            LoginStepResult.Authenticated,
            twoFactorPasswordStepResult(completed(SessionAuthStatus.Authenticated)),
        )
        assertEquals(
            LoginStepResult.Continue(LoginMode.TWO_FACTOR, "mobile.auth.error.two_factor_required"),
            twoFactorPasswordStepResult(completed(SessionAuthStatus.TwoFactorRequired)),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.invalid_credentials"),
            twoFactorPasswordStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCredentials),
            ),
        )
    }

    @Test
    fun `password reset steps advance and expire back to email`() {
        assertEquals(
            LoginStepResult.Continue(LoginMode.RESET_CODE),
            resetStartStepResult(completed(SessionAuthStatus.VerificationPending)),
        )
        assertEquals(
            LoginStepResult.Continue(LoginMode.RESET_CODE),
            resetResendStepResult(completed(SessionAuthStatus.VerificationPending)),
        )
        assertEquals(
            LoginStepResult.Continue(LoginMode.RESET_PASSWORD),
            resetVerifyStepResult(completed(SessionAuthStatus.Completed)),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.reset_expired", LoginMode.RESET_EMAIL),
            resetVerifyStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.ExpiredCode),
            ),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.invalid_code"),
            resetVerifyStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCode),
            ),
        )
        assertEquals(
            LoginStepResult.Continue(LoginMode.RESET_SUCCESS),
            resetCompleteStepResult(completed(SessionAuthStatus.Completed)),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.reset_expired", LoginMode.RESET_EMAIL),
            resetCompleteStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.ExpiredCode),
            ),
        )
        assertEquals(
            LoginStepResult.Failed("mobile.auth.error.unavailable"),
            resetStartStepResult(SessionAuthOutcome.Unavailable),
        )
    }

    @Test
    fun `login back navigation unwinds each sub-flow to login`() {
        assertNull(loginBackMode(LoginMode.LOGIN))
        assertEquals(LoginMode.LOGIN, loginBackMode(LoginMode.TWO_FACTOR))
        assertEquals(LoginMode.LOGIN, loginBackMode(LoginMode.RESET_EMAIL))
        assertEquals(LoginMode.RESET_EMAIL, loginBackMode(LoginMode.RESET_CODE))
        assertEquals(LoginMode.RESET_EMAIL, loginBackMode(LoginMode.RESET_PASSWORD))
        assertEquals(LoginMode.LOGIN, loginBackMode(LoginMode.RESET_SUCCESS))
    }

    // --- register / complete profile ---------------------------------------

    @Test
    fun `register steps cover verification resend conflict and 2FA`() {
        assertEquals(
            RegisterStepResult.Continue(RegisterMode.VERIFY),
            registerStepResult(completed(SessionAuthStatus.VerificationPending)),
        )
        assertEquals(
            RegisterStepResult.Continue(RegisterMode.VERIFY),
            registerResendStepResult(completed(SessionAuthStatus.VerificationPending)),
        )
        assertEquals(
            RegisterStepResult.Authenticated,
            registerVerifyStepResult(completed(SessionAuthStatus.Authenticated)),
        )
        assertEquals(
            RegisterStepResult.TwoFactorRequired,
            registerVerifyStepResult(completed(SessionAuthStatus.TwoFactorRequired)),
        )
        assertEquals(
            RegisterStepResult.Failed("mobile.auth.error.expired_code"),
            registerVerifyStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.ExpiredCode),
            ),
        )
        assertEquals(
            RegisterStepResult.Failed("mobile.auth.error.conflict"),
            registerStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.Conflict),
            ),
        )
        assertEquals(
            RegisterStepResult.AccountBlocked,
            registerStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.AccountBlocked),
            ),
        )
        assertEquals(
            RegisterStepResult.UpgradeRequired,
            registerVerifyStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.UpgradeRequired),
            ),
        )
        assertEquals(
            RegisterStepResult.Failed("mobile.auth.error.unavailable"),
            registerResendStepResult(SessionAuthOutcome.Unavailable),
        )
    }

    @Test
    fun `complete profile step maps saved conflict and transport failures`() {
        assertEquals(
            ProfileStepResult.Saved,
            completeProfileStepResult(completed(SessionAuthStatus.Completed)),
        )
        assertEquals(
            ProfileStepResult.Failed("mobile.auth.error.conflict"),
            completeProfileStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.Conflict),
            ),
        )
        assertEquals(
            ProfileStepResult.Failed("mobile.auth.error.malformed"),
            completeProfileStepResult(
                completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.Malformed),
            ),
        )
        assertEquals(
            ProfileStepResult.Failed("mobile.auth.error.unavailable"),
            completeProfileStepResult(SessionAuthOutcome.TimedOut),
        )
    }

    // --- blocked wall / sign out -------------------------------------------

    @Test
    fun `blocked body distinguishes permanent until and unknown durations`() {
        val permanent = accountBlockedBody(
            FloraSessionState.Blocked(permanent = true),
        ) { "ignored" }
        assertEquals("mobile.account_blocked.body_permanent", permanent.key)
        assertTrue(permanent.args.isEmpty())

        val until = accountBlockedBody(
            FloraSessionState.Blocked(blockedUntilMs = 1_764_500_000_000L),
        ) { "24 декабря 2026, 18:50" }
        assertEquals("mobile.account_blocked.body_until", until.key)
        assertEquals(mapOf("until" to "24 декабря 2026, 18:50"), until.args)

        val unknown = accountBlockedBody(FloraSessionState.Blocked()) { "ignored" }
        assertEquals("mobile.account_blocked.body_unknown", unknown.key)
        assertTrue(unknown.args.isEmpty())
    }

    @Test
    fun `blocked until formatting uses the requested locale and timezone`() {
        val text = formatAccountBlockedUntil(
            untilMs = 0L,
            locale = Locale.forLanguageTag("ru"),
            timeZone = TimeZone.getTimeZone("UTC"),
        )
        assertTrue(text.contains("1970"))
        assertTrue(text.isNotBlank())
    }

    @Test
    fun `sign out failure key is null only on completion`() {
        assertNull(
            signOutFailedKey(
                SignOutOutcome.Completed(
                    CommandResultDto(
                        error = null,
                        errorCode = null,
                        requestId = 1L,
                        status = BridgeCommandStatus.Ok,
                    ),
                ),
            ),
        )
        assertEquals("mobile.account_blocked.logout_error", signOutFailedKey(SignOutOutcome.Unavailable))
        assertEquals(
            "mobile.account_blocked.logout_error",
            signOutFailedKey(SignOutOutcome.Rejected(errorCode = FfiAbi.HOST_ERROR, error = "raw")),
        )
    }

    // --- upgrade link -------------------------------------------------------

    @Test
    fun `upgrade link resolves play store for release android and website otherwise`() {
        val store = UpgradeLinks.resolve(
            platform = "android",
            playStoreBuild = true,
            androidPackage = UpgradeLinks.PRODUCTION_PACKAGE,
        )
        assertEquals(
            "https://play.google.com/store/apps/details?id=social.flora.mobile",
            store.url,
        )
        assertEquals("mobile.upgrade_required.open_google_play", store.labelKey)
        assertTrue(UpgradeLinks.isAllowedUrl(store.url))

        val devStore = UpgradeLinks.resolve(
            platform = "android",
            playStoreBuild = true,
            androidPackage = UpgradeLinks.DEVELOPMENT_PACKAGE,
        )
        assertEquals(
            "https://play.google.com/store/apps/details?id=social.flora.mobile.dev",
            devStore.url,
        )
        assertTrue(UpgradeLinks.isAllowedUrl(devStore.url))

        val fallbackPackage = UpgradeLinks.resolve(
            platform = "android",
            playStoreBuild = true,
            androidPackage = "com.evil.app",
        )
        assertEquals(
            "https://play.google.com/store/apps/details?id=social.flora.mobile",
            fallbackPackage.url,
        )

        val site = UpgradeLinks.resolve(
            platform = "android",
            playStoreBuild = false,
            androidPackage = UpgradeLinks.PRODUCTION_PACKAGE,
        )
        assertEquals("https://flora.social", site.url)
        assertEquals("mobile.upgrade_required.open_website", site.labelKey)
    }

    @Test
    fun `upgrade intent allowlist rejects foreign hosts schemes and extra params`() {
        assertTrue(UpgradeLinks.isAllowedUrl("https://flora.social"))
        assertTrue(UpgradeLinks.isAllowedUrl("https://flora.social/download"))
        assertTrue(
            UpgradeLinks.isAllowedUrl(
                "https://play.google.com/store/apps/details?id=social.flora.mobile",
            ),
        )
        assertFalse(UpgradeLinks.isAllowedUrl("http://flora.social"))
        assertFalse(UpgradeLinks.isAllowedUrl("https://flora.social.evil.example"))
        assertFalse(UpgradeLinks.isAllowedUrl("https://evil.example/https://flora.social"))
        assertFalse(UpgradeLinks.isAllowedUrl("javascript:alert(1)"))
        assertFalse(UpgradeLinks.isAllowedUrl("intent://flora.social#Intent;end"))
        assertFalse(
            UpgradeLinks.isAllowedUrl(
                "https://play.google.com/store/apps/details?id=com.evil.app",
            ),
        )
        assertFalse(
            UpgradeLinks.isAllowedUrl(
                "https://play.google.com/store/apps/details?id=social.flora.mobile&x=1",
            ),
        )
        assertEquals(
            "mobile.upgrade_required.open_google_play",
            UpgradeLinks.labelKeyFor(
                "https://play.google.com/store/apps/details?id=social.flora.mobile",
            ),
        )
        assertEquals(
            "mobile.upgrade_required.open_website",
            UpgradeLinks.labelKeyFor("https://flora.social"),
        )
    }

    @Test
    fun `passwords and codes do not appear in step or error string states`() {
        val password = "s3cret-Pa55word!"
        val code = "654321"
        val issue = validateRegister("user@example.com", password, "other-password")
        assertEquals(AuthValidationIssue.PASSWORDS_MISMATCH, issue)
        assertFalse(issue.toString().contains(password))
        val failed = signInStepResult(
            completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCredentials),
        )
        assertFalse(failed.toString().contains(password))
        assertFalse(failed.toString().contains(code))
        val twoFactor = twoFactorCodeStepResult(
            completed(SessionAuthStatus.Rejected, SessionAuthErrorCode.InvalidCode),
            hasPassword = true,
        )
        assertFalse(twoFactor.toString().contains(password))
        assertFalse(twoFactor.toString().contains(code))
        val errorKey = authErrorKey(SessionAuthErrorCode.InvalidCredentials)
        assertFalse(errorKey.contains(password))
        assertFalse(errorKey.contains(code))
    }
}
