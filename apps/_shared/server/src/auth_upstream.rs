//! Shell → `flora-api` auth transport (`web_upstream_trust.md` §1).
//!
//! The shell is the single browser auth edge: it renders the no-JS login form,
//! validates the form contract and forwards the credentials to
//! `POST /api/auth/login`. The request/response types are the generated
//! `flora-client-api-contracts` copies — the shell cannot import
//! `flora-auth-contracts` (`module-contracts`), and a hand-written mirror is
//! forbidden (`next_architecture.md` §5).
//!
//! Only the credentials travel upstream; cookies and CSRF values stay in the
//! shell. Bodies are capped and never logged.

use std::fmt;
use std::time::Duration;

use flora_client_api_contracts::{
    DisableTwoFactorRequest, LoginRequest, LoginResponse, MeResponse, RefreshRequest,
    TwoFactorChallengeResponse, TwoFactorCodeRequest, TwoFactorPasswordRequest,
    TwoFactorSetupResponse,
};

use crate::epoch_check::BoxFuture;

/// Login path on `flora-api` (anonymous public route).
pub const AUTH_LOGIN_PATH: &str = "/api/auth/login";

/// Refresh path on `flora-api` (anonymous public route; the refresh token is
/// the credential and never leaves the shell).
pub const AUTH_REFRESH_PATH: &str = "/api/auth/refresh";

/// Logout path on `flora-api` (Bearer access token revokes the session).
pub const AUTH_LOGOUT_PATH: &str = "/api/auth/logout";

/// Two-factor enrolment setup path on `flora-api` (Bearer access token).
pub const AUTH_TWO_FACTOR_SETUP_PATH: &str = "/api/auth/me/2fa/setup";

/// Two-factor enrolment confirmation path on `flora-api` (Bearer access token).
pub const AUTH_TWO_FACTOR_ENABLE_PATH: &str = "/api/auth/me/2fa/enable";

/// Two-factor management path on `flora-api` (Bearer access token).
pub const AUTH_TWO_FACTOR_PATH: &str = "/api/auth/me/2fa";

/// Viewer path on `flora-api` (Bearer access token).
pub const AUTH_ME_PATH: &str = "/api/auth/me";

/// Security status path on `flora-api` (Bearer access token).
pub const AUTH_SECURITY_PATH: &str = "/api/auth/me/security";

/// Password change path on `flora-api` (`PATCH`, Bearer access token).
pub const AUTH_CHANGE_PASSWORD_PATH: &str = "/api/auth/me/password";

/// Account deletion path on `flora-api` (`POST`, Bearer access token).
pub const AUTH_DELETE_ACCOUNT_PATH: &str = "/api/auth/delete-account";

/// Email change start path on `flora-api` (`POST`, Bearer access token).
pub const AUTH_EMAIL_CHANGE_PATH: &str = "/api/auth/me/email/change";

/// Email change confirmation path on `flora-api` (`POST`, Bearer access token).
pub const AUTH_EMAIL_CONFIRM_PATH: &str = "/api/auth/me/email/confirm";

/// Phone change path on `flora-api` (`PATCH`, Bearer access token).
pub const AUTH_PHONE_CHANGE_PATH: &str = "/api/auth/me/phone";

/// Profile path on `flora-api` (`PATCH`, Bearer access token).
pub const AUTH_PROFILE_PATH: &str = "/api/auth/profile";

/// Avatar upload/delete path on `flora-api` (Bearer access token).
pub const AUTH_AVATAR_PATH: &str = "/api/auth/profile/avatar";

/// Privacy settings path on `flora-api` (`GET`/`PATCH`, Bearer access token).
pub const AUTH_PRIVACY_PATH: &str = "/api/auth/me/privacy";

/// Blocklist path on `flora-api` (`GET`, Bearer access token; mutations append `/{username}`).
pub const AUTH_BLOCKS_PATH: &str = "/api/auth/me/blocks";

/// Registration start path on `flora-api` (anonymous public route).
pub const AUTH_REGISTER_PATH: &str = "/api/auth/register";

/// Registration verification path on `flora-api` (anonymous public route).
pub const AUTH_VERIFY_REGISTRATION_PATH: &str = "/api/auth/verify-registration";

/// Pending registration cancellation path on `flora-api` (anonymous route).
pub const AUTH_CANCEL_REGISTRATION_PATH: &str = "/api/auth/cancel-registration";

/// Password reset start path on `flora-api` (anonymous public route).
pub const AUTH_PASSWORD_RESET_START_PATH: &str = "/api/auth/password-reset/start";

/// Password reset code verification path on `flora-api` (anonymous route).
pub const AUTH_PASSWORD_RESET_VERIFY_PATH: &str = "/api/auth/password-reset/verify";

/// Password reset completion path on `flora-api` (anonymous route).
pub const AUTH_PASSWORD_RESET_COMPLETE_PATH: &str = "/api/auth/password-reset/complete";

/// Upstream request timeout.
pub const AUTH_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted auth response body.
pub const AUTH_UPSTREAM_MAX_BODY_BYTES: usize = 64 * 1024;

/// Trusted client rate-limit key header on anonymous auth calls.
///
/// The shell is the browser edge: it forwards the browser IP (or a stable
/// per-session key for background refresh) in `X-Real-IP` — the same header
/// nginx sets from the TCP peer — so `flora-api` rate-limits per client instead
/// of one shared `anon` bucket.
pub const AUTH_CLIENT_KEY_HEADER: &str = "x-real-ip";

/// Outcome of one login attempt.
#[derive(Debug, Clone)]
pub enum LoginOutcome {
    /// Access/refresh pair issued.
    Success(LoginResponse),
    /// The account needs the TOTP code before tokens are issued.
    TwoFactor,
    /// Credentials rejected (400/401/403).
    Rejected,
    /// The upstream is unhealthy or broke the contract; retry later.
    Unavailable,
}

/// Outcome of one viewer read (`GET /api/auth/me`).
#[derive(Clone)]
pub enum ViewerOutcome {
    /// The signed-in account and its own profile counters.
    Viewer(Box<MeResponse>),
    /// The access token is no longer valid: the shell drops the session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

impl fmt::Debug for ViewerOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Viewer(_) => formatter.write_str("Viewer(<redacted>)"),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Security status of the signed-in account (`GET /api/auth/me/security`).
///
/// The auth contract schema does not export this endpoint yet, so the shell
/// transport keeps the closed mirror: every field is required, camelCase and
/// unknown fields are rejected, and a violated shape fails closed as
/// [`SecurityOutcome::Unavailable`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SecurityStatus {
    /// Two-factor authentication is enabled for the account.
    pub two_factor_enabled: bool,
    /// Account email is verified.
    pub email_verified: bool,
    /// Account phone is verified.
    pub phone_verified: bool,
    /// New-device sign-in approval is required.
    pub require_new_device_approval: bool,
    /// Chat protection from untrusted devices is required.
    pub require_chat_protection_from_untrusted_devices: bool,
}

/// Outcome of one security status read (`GET /api/auth/me/security`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecurityOutcome {
    /// The signed-in account security flags.
    Status(SecurityStatus),
    /// The access token is no longer valid: the shell drops the session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Outcome of one refresh attempt.
#[derive(Debug, Clone)]
pub enum RefreshOutcome {
    /// A rotated access/refresh pair.
    Success(LoginResponse),
    /// The refresh token is expired, revoked or already rotated.
    Rejected,
    /// The upstream is unhealthy or broke the contract; keep the session and
    /// retry later.
    Unavailable,
}

/// Outcome of an authenticated account mutation (2FA enable/disable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountOutcome {
    /// The mutation was applied.
    Done,
    /// The caller's confirmation was rejected (wrong password/code, conflict).
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Outcome of one privacy settings call (`GET`/`PATCH /api/auth/me/privacy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrivacyOutcome {
    /// 200 with the closed upstream privacy JSON body.
    Loaded(Vec<u8>),
    /// The upstream rejected the payload (400).
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or the body exceeded the cap.
    Unavailable,
}

/// Outcome of one blocklist call (`GET/POST/DELETE /api/auth/me/blocks`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlocklistOutcome {
    /// The upstream returned the closed JSON body (blocklist array).
    Loaded(Vec<u8>),
    /// The mutation was applied (200/204).
    Done,
    /// The username was not found (404).
    NotFound,
    /// The upstream rejected the input (400/403/409/422).
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy, broke the contract or the body exceeded the cap.
    Unavailable,
}

/// Fields of one `PATCH /api/auth/profile` update.
///
/// Missing `status`/`birth_date` leave the stored value untouched; an empty
/// `birth_date` string clears the stored date, matching `flora_users`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileUpdate<'a> {
    /// Display name (`displayName`).
    pub display_name: &'a str,
    /// Username without a leading `@` (`username`).
    pub username: &'a str,
    /// Optional profile description (`status`).
    pub status: Option<&'a str>,
    /// Optional ISO birth date (`YYYY-MM-DD`); `Some("")` clears it.
    pub birth_date: Option<&'a str>,
}

/// Outcome of starting an email change (`POST /api/auth/me/email/change`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmailChangeStartOutcome {
    /// A verification code was issued for the new address.
    Started {
        /// Opaque email-change token (bound into the confirmation form).
        change_token: String,
        /// Development-only code hint when the upstream returns one.
        dev_verification_code: Option<String>,
    },
    /// The new address belongs to another account (`409`).
    EmailTaken,
    /// The caller's password or new address was rejected (`400/403/422`).
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

/// Outcome of a two-factor enrolment setup request.
#[derive(Clone)]
pub enum SetupOutcome {
    /// A fresh secret and otpauth URI were issued.
    Setup(TwoFactorSetupResponse),
    /// The caller's password was rejected, or enrolment already exists.
    Rejected,
    /// The access token is no longer valid: drop the shell session.
    Unauthenticated,
    /// The upstream is unhealthy or broke the contract; keep the session.
    Unavailable,
}

impl fmt::Debug for SetupOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Setup(_) => formatter.write_str("Setup(<redacted>)"),
            Self::Rejected => formatter.write_str("Rejected"),
            Self::Unauthenticated => formatter.write_str("Unauthenticated"),
            Self::Unavailable => formatter.write_str("Unavailable"),
        }
    }
}

/// Outcome of starting a registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegisterOutcome {
    /// Verification token issued; the account is not created yet.
    Started {
        /// Opaque pending-registration token (bound into the verify form).
        verification_token: String,
        /// Development-only code hint when the upstream returns one.
        dev_verification_code: Option<String>,
    },
    /// The email is already registered.
    EmailTaken,
    /// The input failed upstream validation.
    Rejected,
    /// The upstream is unhealthy or broke the contract.
    Unavailable,
}

/// Outcome of verifying a pending registration.
#[derive(Debug, Clone)]
pub enum RegisterVerifyOutcome {
    /// Account created and a token pair issued.
    Verified(LoginResponse),
    /// The code did not match.
    InvalidCode,
    /// The pending registration expired or is unknown.
    Expired,
    /// The email was registered in the meantime.
    EmailTaken,
    /// The upstream is unhealthy or broke the contract.
    Unavailable,
}

/// Outcome of starting a password reset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetStartOutcome {
    /// Reset token issued.
    Started {
        /// Opaque reset token (bound into the reset-code form).
        reset_token: String,
        /// Development-only code hint when the upstream returns one.
        dev_verification_code: Option<String>,
    },
    /// The input failed upstream validation.
    Rejected,
    /// The upstream rate limit answered `429`.
    RateLimited,
    /// The upstream is unhealthy or broke the contract.
    Unavailable,
}

/// Outcome of verifying a password reset code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetVerifyOutcome {
    /// Completion token issued.
    Verified {
        /// Opaque completion token (bound into the new-password form).
        completion_token: String,
    },
    /// The code did not match.
    InvalidCode,
    /// The reset token expired or is unknown.
    Expired,
    /// The upstream is unhealthy or broke the contract.
    Unavailable,
}

/// Outcome of completing a password reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetCompleteOutcome {
    /// The password was changed.
    Done,
    /// The new password failed validation.
    Rejected,
    /// The completion token expired or is unknown.
    Expired,
    /// The upstream is unhealthy or broke the contract.
    Unavailable,
}

/// Auth transport failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AuthUpstreamError {
    /// The request could not be built (invalid base/path).
    #[error("auth upstream url is invalid")]
    InvalidUrl,
    /// The HTTP client could not be built or the request failed.
    #[error("auth upstream is unavailable")]
    Client,
}

/// Shell → `flora-api` auth port.
pub trait AuthUpstream: Send + Sync {
    /// Performs one login attempt.
    fn login<'a>(
        &'a self,
        request: &'a LoginRequest,
    ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>>;

    /// Rotates the token pair with the refresh token held server-side.
    fn refresh<'a>(
        &'a self,
        request: &'a RefreshRequest,
    ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>>;

    /// Revokes the upstream session behind an access token (logout).
    ///
    /// The shell drops its local session even when this call fails: a browser
    /// logout must not be blocked by an unavailable upstream.
    fn logout<'a>(&'a self, access_token: &'a str) -> BoxFuture<'a, Result<(), AuthUpstreamError>>;

    /// Reads the signed-in account behind an access token.
    ///
    /// A transport without viewer support fails closed: routes that need the
    /// account identity report an outage instead of inventing a viewer.
    fn me<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(ViewerOutcome::Unavailable) })
    }

    /// Reads the signed-in account security status behind an access token.
    ///
    /// A transport without security status support fails closed: the settings
    /// page reports an outage instead of inventing a status.
    fn security_status<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<SecurityOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(SecurityOutcome::Unavailable) })
    }

    /// Starts two-factor enrolment and returns the secret and otpauth URI.
    ///
    /// A transport that does not implement account management keeps the
    /// fail-closed default: the settings page reports an outage instead of
    /// inventing an enrolment.
    fn begin_two_factor_setup<'a>(
        &'a self,
        _access_token: &'a str,
        _request: &'a TwoFactorPasswordRequest,
    ) -> BoxFuture<'a, Result<SetupOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(SetupOutcome::Unavailable) })
    }

    /// Confirms two-factor enrolment with a TOTP code.
    fn enable_two_factor<'a>(
        &'a self,
        _access_token: &'a str,
        _request: &'a TwoFactorCodeRequest,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Disables two-factor authentication with a password or a TOTP code.
    fn disable_two_factor<'a>(
        &'a self,
        _access_token: &'a str,
        _request: &'a DisableTwoFactorRequest,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Updates the signed-in profile (`PATCH /api/auth/profile`).
    ///
    /// A transport that does not implement profile writes keeps the fail-closed
    /// default: the profile setup and settings forms report an outage instead
    /// of pretending the update landed.
    fn update_profile<'a>(
        &'a self,
        _access_token: &'a str,
        _update: &'a ProfileUpdate<'a>,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Uploads a new avatar image (`POST /api/auth/profile/avatar`, multipart `file`).
    ///
    /// A transport that does not implement avatar writes keeps the fail-closed
    /// default: the settings page reports an outage instead of pretending the
    /// upload landed.
    fn upload_avatar<'a>(
        &'a self,
        _access_token: &'a str,
        _content_type: &'a str,
        _bytes: &'a [u8],
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Deletes the signed-in account avatar (`DELETE /api/auth/profile/avatar`).
    fn delete_avatar<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Reads the viewer's privacy settings (`GET /api/auth/me/privacy`).
    fn read_privacy<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<PrivacyOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(PrivacyOutcome::Unavailable) })
    }

    /// Updates the viewer's privacy settings (`PATCH /api/auth/me/privacy`).
    fn update_privacy<'a>(
        &'a self,
        _access_token: &'a str,
        _payload: &'a serde_json::Value,
    ) -> BoxFuture<'a, Result<PrivacyOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(PrivacyOutcome::Unavailable) })
    }

    /// Reads the viewer's blocklist (`GET /api/auth/me/blocks`).
    fn list_blocks<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(BlocklistOutcome::Unavailable) })
    }

    /// Blocks one username (`POST /api/auth/me/blocks/{username}`).
    fn block_user<'a>(
        &'a self,
        _access_token: &'a str,
        _username: &'a str,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(BlocklistOutcome::Unavailable) })
    }

    /// Unblocks one username (`DELETE /api/auth/me/blocks/{username}`).
    fn unblock_user<'a>(
        &'a self,
        _access_token: &'a str,
        _username: &'a str,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(BlocklistOutcome::Unavailable) })
    }

    /// Changes the signed-in account password (`PATCH /api/auth/me/password`).
    fn change_password<'a>(
        &'a self,
        _access_token: &'a str,
        _current_password: &'a str,
        _new_password: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Deletes the signed-in account (`POST /api/auth/delete-account`).
    fn delete_account<'a>(
        &'a self,
        _access_token: &'a str,
        _password: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Starts an email change for the signed-in account.
    fn begin_email_change<'a>(
        &'a self,
        _access_token: &'a str,
        _password: &'a str,
        _new_email: &'a str,
    ) -> BoxFuture<'a, Result<EmailChangeStartOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(EmailChangeStartOutcome::Unavailable) })
    }

    /// Confirms an email change with the emailed code.
    fn confirm_email_change<'a>(
        &'a self,
        _access_token: &'a str,
        _change_token: &'a str,
        _code: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Changes the signed-in account phone number (`PATCH /api/auth/me/phone`).
    fn change_phone<'a>(
        &'a self,
        _access_token: &'a str,
        _password: &'a str,
        _phone: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(AccountOutcome::Unavailable) })
    }

    /// Starts a registration: the upstream issues a verification token.
    ///
    /// Transports without registration support keep the fail-closed default.
    fn register<'a>(
        &'a self,
        _email: &'a str,
        _password: &'a str,
    ) -> BoxFuture<'a, Result<RegisterOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(RegisterOutcome::Unavailable) })
    }

    /// Verifies the pending registration code and returns the issued tokens.
    fn verify_registration<'a>(
        &'a self,
        _verification_token: &'a str,
        _code: &'a str,
    ) -> BoxFuture<'a, Result<RegisterVerifyOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(RegisterVerifyOutcome::Unavailable) })
    }

    /// Best-effort cancellation of a pending registration.
    fn cancel_registration<'a>(
        &'a self,
        _verification_token: &'a str,
    ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
        Box::pin(async { Ok(()) })
    }

    /// Starts a password reset for an email.
    fn password_reset_start<'a>(
        &'a self,
        _email: &'a str,
    ) -> BoxFuture<'a, Result<ResetStartOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(ResetStartOutcome::Unavailable) })
    }

    /// Verifies the reset code and returns the completion token.
    fn password_reset_verify<'a>(
        &'a self,
        _reset_token: &'a str,
        _code: &'a str,
    ) -> BoxFuture<'a, Result<ResetVerifyOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(ResetVerifyOutcome::Unavailable) })
    }

    /// Completes the password reset with the new password.
    fn password_reset_complete<'a>(
        &'a self,
        _completion_token: &'a str,
        _new_password: &'a str,
    ) -> BoxFuture<'a, Result<ResetCompleteOutcome, AuthUpstreamError>> {
        Box::pin(async { Ok(ResetCompleteOutcome::Unavailable) })
    }

    /// Per-client login: `client_key` lets the upstream rate-limit per browser
    /// client instead of one shared anonymous bucket.
    fn login_scoped<'a>(
        &'a self,
        request: &'a LoginRequest,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
        self.login(request)
    }

    /// Per-client refresh (`client_key` is a stable per-session key).
    fn refresh_scoped<'a>(
        &'a self,
        request: &'a RefreshRequest,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
        self.refresh(request)
    }

    /// Per-client registration start.
    fn register_scoped<'a>(
        &'a self,
        email: &'a str,
        password: &'a str,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<RegisterOutcome, AuthUpstreamError>> {
        self.register(email, password)
    }

    /// Per-client registration code verification.
    fn verify_registration_scoped<'a>(
        &'a self,
        verification_token: &'a str,
        code: &'a str,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<RegisterVerifyOutcome, AuthUpstreamError>> {
        self.verify_registration(verification_token, code)
    }

    /// Per-client registration cancellation.
    fn cancel_registration_scoped<'a>(
        &'a self,
        verification_token: &'a str,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
        self.cancel_registration(verification_token)
    }

    /// Per-client password reset start.
    fn password_reset_start_scoped<'a>(
        &'a self,
        email: &'a str,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<ResetStartOutcome, AuthUpstreamError>> {
        self.password_reset_start(email)
    }

    /// Per-client password reset code verification.
    fn password_reset_verify_scoped<'a>(
        &'a self,
        reset_token: &'a str,
        code: &'a str,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<ResetVerifyOutcome, AuthUpstreamError>> {
        self.password_reset_verify(reset_token, code)
    }

    /// Per-client password reset completion.
    fn password_reset_complete_scoped<'a>(
        &'a self,
        completion_token: &'a str,
        new_password: &'a str,
        _client_key: &'a str,
    ) -> BoxFuture<'a, Result<ResetCompleteOutcome, AuthUpstreamError>> {
        self.password_reset_complete(completion_token, new_password)
    }
}

/// `reqwest` auth transport.
#[derive(Debug, Clone)]
pub struct ReqwestAuthUpstream {
    client: reqwest::Client,
    base: String,
    login_url: String,
    refresh_url: String,
    logout_url: String,
    me_url: String,
    security_url: String,
    two_factor_setup_url: String,
    two_factor_enable_url: String,
    two_factor_url: String,
    profile_url: String,
    avatar_url: String,
    privacy_url: String,
    blocks_url: String,
    register_url: String,
    verify_registration_url: String,
    cancel_registration_url: String,
    reset_start_url: String,
    reset_verify_url: String,
    reset_complete_url: String,
    change_password_url: String,
    delete_account_url: String,
    email_change_url: String,
    email_confirm_url: String,
    phone_change_url: String,
    max_body_bytes: usize,
}

impl ReqwestAuthUpstream {
    /// Builds the transport for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`AuthUpstreamError::InvalidUrl`] for a base/path the request
    /// builder rejects and [`AuthUpstreamError::Client`] when the HTTP client
    /// cannot be created.
    pub fn new(base: &str) -> Result<Self, AuthUpstreamError> {
        let login_url = flora_client_http::join_url(base, AUTH_LOGIN_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let refresh_url = flora_client_http::join_url(base, AUTH_REFRESH_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let logout_url = flora_client_http::join_url(base, AUTH_LOGOUT_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let me_url = flora_client_http::join_url(base, AUTH_ME_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let security_url = flora_client_http::join_url(base, AUTH_SECURITY_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let two_factor_setup_url = flora_client_http::join_url(base, AUTH_TWO_FACTOR_SETUP_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let two_factor_enable_url = flora_client_http::join_url(base, AUTH_TWO_FACTOR_ENABLE_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let two_factor_url = flora_client_http::join_url(base, AUTH_TWO_FACTOR_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let profile_url = flora_client_http::join_url(base, AUTH_PROFILE_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let avatar_url = flora_client_http::join_url(base, AUTH_AVATAR_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let privacy_url = flora_client_http::join_url(base, AUTH_PRIVACY_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let blocks_url = flora_client_http::join_url(base, AUTH_BLOCKS_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let register_url = flora_client_http::join_url(base, AUTH_REGISTER_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let verify_registration_url =
            flora_client_http::join_url(base, AUTH_VERIFY_REGISTRATION_PATH)
                .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let cancel_registration_url =
            flora_client_http::join_url(base, AUTH_CANCEL_REGISTRATION_PATH)
                .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let reset_start_url = flora_client_http::join_url(base, AUTH_PASSWORD_RESET_START_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let reset_verify_url = flora_client_http::join_url(base, AUTH_PASSWORD_RESET_VERIFY_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let reset_complete_url =
            flora_client_http::join_url(base, AUTH_PASSWORD_RESET_COMPLETE_PATH)
                .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let change_password_url = flora_client_http::join_url(base, AUTH_CHANGE_PASSWORD_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let delete_account_url = flora_client_http::join_url(base, AUTH_DELETE_ACCOUNT_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let email_change_url = flora_client_http::join_url(base, AUTH_EMAIL_CHANGE_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let email_confirm_url = flora_client_http::join_url(base, AUTH_EMAIL_CONFIRM_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let phone_change_url = flora_client_http::join_url(base, AUTH_PHONE_CHANGE_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(AUTH_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| AuthUpstreamError::Client)?;
        Ok(Self {
            client,
            base: base.to_string(),
            login_url,
            refresh_url,
            logout_url,
            me_url,
            security_url,
            two_factor_setup_url,
            two_factor_enable_url,
            two_factor_url,
            profile_url,
            avatar_url,
            privacy_url,
            blocks_url,
            register_url,
            verify_registration_url,
            cancel_registration_url,
            reset_start_url,
            reset_verify_url,
            reset_complete_url,
            change_password_url,
            delete_account_url,
            email_change_url,
            email_confirm_url,
            phone_change_url,
            max_body_bytes: AUTH_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
    }

    /// Posts one JSON body with the trusted client rate-limit key header.
    async fn post_json_scoped<T: serde::Serialize + ?Sized>(
        &self,
        url: &str,
        body: &T,
        client_key: &str,
    ) -> Result<(u16, Vec<u8>), AuthUpstreamError> {
        let mut builder = self
            .client
            .post(url)
            .header(reqwest::header::ACCEPT, "application/json");
        if let Some(value) = client_key_header(client_key) {
            builder = builder.header(AUTH_CLIENT_KEY_HEADER, value);
        }
        let response = builder
            .json(body)
            .send()
            .await
            .map_err(|_| AuthUpstreamError::Client)?;
        let status = response.status().as_u16();
        let body = read_capped(response, self.max_body_bytes)
            .await
            .ok_or(AuthUpstreamError::Client)?;
        Ok((status, body))
    }
}

impl AuthUpstream for ReqwestAuthUpstream {
    fn login<'a>(
        &'a self,
        request: &'a LoginRequest,
    ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.login_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(request)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify(status.as_u16(), &body))
        })
    }

    fn refresh<'a>(
        &'a self,
        request: &'a RefreshRequest,
    ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.refresh_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(request)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_refresh(status.as_u16(), &body))
        })
    }

    fn logout<'a>(&'a self, access_token: &'a str) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.logout_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            match response.status().as_u16() {
                // Already gone upstream: nothing left to revoke.
                200..=204 | 401 | 403 => Ok(()),
                _ => Err(AuthUpstreamError::Client),
            }
        })
    }

    fn me<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .get(&self.me_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_viewer(status.as_u16(), &body))
        })
    }

    fn security_status<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<SecurityOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .get(&self.security_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_security(status.as_u16(), &body))
        })
    }

    fn begin_two_factor_setup<'a>(
        &'a self,
        access_token: &'a str,
        request: &'a TwoFactorPasswordRequest,
    ) -> BoxFuture<'a, Result<SetupOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.two_factor_setup_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(request)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_setup(status.as_u16(), &body))
        })
    }

    fn enable_two_factor<'a>(
        &'a self,
        access_token: &'a str,
        request: &'a TwoFactorCodeRequest,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.two_factor_enable_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(request)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            // The body is capped even though it carries no data: an upstream
            // that answers with a stream must not stall the shell.
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn disable_two_factor<'a>(
        &'a self,
        access_token: &'a str,
        request: &'a DisableTwoFactorRequest,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .delete(&self.two_factor_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(request)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn update_profile<'a>(
        &'a self,
        access_token: &'a str,
        update: &'a ProfileUpdate<'a>,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let mut payload = serde_json::json!({
                "displayName": update.display_name,
                "username": update.username,
            });
            if let Some(status) = update.status {
                payload["status"] = serde_json::Value::String(status.to_string());
            }
            if let Some(birth_date) = update.birth_date {
                payload["birthDate"] = serde_json::Value::String(birth_date.to_string());
            }
            let response = self
                .client
                .patch(&self.profile_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(&payload)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            // The body is capped even though it carries no data: an upstream
            // that answers with a stream must not stall the shell.
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn upload_avatar<'a>(
        &'a self,
        access_token: &'a str,
        content_type: &'a str,
        bytes: &'a [u8],
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let part = reqwest::multipart::Part::bytes(bytes.to_vec())
                .file_name("avatar")
                .mime_str(content_type)
                .map_err(|_| AuthUpstreamError::Client)?;
            let form = reqwest::multipart::Form::new().part("file", part);
            let response = self
                .client
                .post(&self.avatar_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .multipart(form)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn delete_avatar<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .delete(&self.avatar_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn register<'a>(
        &'a self,
        email: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<RegisterOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.register_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({ "email": email, "password": password }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_register(status.as_u16(), &body))
        })
    }

    fn verify_registration<'a>(
        &'a self,
        verification_token: &'a str,
        code: &'a str,
    ) -> BoxFuture<'a, Result<RegisterVerifyOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.verify_registration_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({
                    "verificationToken": verification_token,
                    "code": code,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_register_verify(status.as_u16(), &body))
        })
    }

    fn cancel_registration<'a>(
        &'a self,
        verification_token: &'a str,
    ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.cancel_registration_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({ "verificationToken": verification_token }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(())
        })
    }

    fn password_reset_start<'a>(
        &'a self,
        email: &'a str,
    ) -> BoxFuture<'a, Result<ResetStartOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.reset_start_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({ "email": email }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_reset_start(status.as_u16(), &body))
        })
    }

    fn password_reset_verify<'a>(
        &'a self,
        reset_token: &'a str,
        code: &'a str,
    ) -> BoxFuture<'a, Result<ResetVerifyOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.reset_verify_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({
                    "resetToken": reset_token,
                    "code": code,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_reset_verify(status.as_u16(), &body))
        })
    }

    fn password_reset_complete<'a>(
        &'a self,
        completion_token: &'a str,
        new_password: &'a str,
    ) -> BoxFuture<'a, Result<ResetCompleteOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.reset_complete_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .json(&serde_json::json!({
                    "completionToken": completion_token,
                    "newPassword": new_password,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_reset_complete(status.as_u16(), &body))
        })
    }

    fn login_scoped<'a>(
        &'a self,
        request: &'a LoginRequest,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let (status, body) = self
                .post_json_scoped(&self.login_url, request, client_key)
                .await?;
            Ok(classify(status, &body))
        })
    }

    fn refresh_scoped<'a>(
        &'a self,
        request: &'a RefreshRequest,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let (status, body) = self
                .post_json_scoped(&self.refresh_url, request, client_key)
                .await?;
            Ok(classify_refresh(status, &body))
        })
    }

    fn register_scoped<'a>(
        &'a self,
        email: &'a str,
        password: &'a str,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<RegisterOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let body = serde_json::json!({ "email": email, "password": password });
            let (status, body) = self
                .post_json_scoped(&self.register_url, &body, client_key)
                .await?;
            Ok(classify_register(status, &body))
        })
    }

    fn verify_registration_scoped<'a>(
        &'a self,
        verification_token: &'a str,
        code: &'a str,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<RegisterVerifyOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let body = serde_json::json!({
                "verificationToken": verification_token,
                "code": code,
            });
            let (status, body) = self
                .post_json_scoped(&self.verify_registration_url, &body, client_key)
                .await?;
            Ok(classify_register_verify(status, &body))
        })
    }

    fn cancel_registration_scoped<'a>(
        &'a self,
        verification_token: &'a str,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
        Box::pin(async move {
            let body = serde_json::json!({ "verificationToken": verification_token });
            let _ = self
                .post_json_scoped(&self.cancel_registration_url, &body, client_key)
                .await?;
            Ok(())
        })
    }

    fn password_reset_start_scoped<'a>(
        &'a self,
        email: &'a str,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<ResetStartOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let body = serde_json::json!({ "email": email });
            let (status, body) = self
                .post_json_scoped(&self.reset_start_url, &body, client_key)
                .await?;
            Ok(classify_reset_start(status, &body))
        })
    }

    fn password_reset_verify_scoped<'a>(
        &'a self,
        reset_token: &'a str,
        code: &'a str,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<ResetVerifyOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let body = serde_json::json!({
                "resetToken": reset_token,
                "code": code,
            });
            let (status, body) = self
                .post_json_scoped(&self.reset_verify_url, &body, client_key)
                .await?;
            Ok(classify_reset_verify(status, &body))
        })
    }

    fn password_reset_complete_scoped<'a>(
        &'a self,
        completion_token: &'a str,
        new_password: &'a str,
        client_key: &'a str,
    ) -> BoxFuture<'a, Result<ResetCompleteOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let body = serde_json::json!({
                "completionToken": completion_token,
                "newPassword": new_password,
            });
            let (status, body) = self
                .post_json_scoped(&self.reset_complete_url, &body, client_key)
                .await?;
            Ok(classify_reset_complete(status, &body))
        })
    }

    fn change_password<'a>(
        &'a self,
        access_token: &'a str,
        current_password: &'a str,
        new_password: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .patch(&self.change_password_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(&serde_json::json!({
                    "currentPassword": current_password,
                    "newPassword": new_password,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            // The body is capped even though it carries no data: an upstream
            // that answers with a stream must not stall the shell.
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn delete_account<'a>(
        &'a self,
        access_token: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.delete_account_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(&serde_json::json!({ "password": password }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn begin_email_change<'a>(
        &'a self,
        access_token: &'a str,
        password: &'a str,
        new_email: &'a str,
    ) -> BoxFuture<'a, Result<EmailChangeStartOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.email_change_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(&serde_json::json!({
                    "password": password,
                    "newEmail": new_email,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_email_change_start(status.as_u16(), &body))
        })
    }

    fn confirm_email_change<'a>(
        &'a self,
        access_token: &'a str,
        change_token: &'a str,
        code: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .post(&self.email_confirm_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(&serde_json::json!({
                    "changeToken": change_token,
                    "code": code,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn change_phone<'a>(
        &'a self,
        access_token: &'a str,
        password: &'a str,
        phone: &'a str,
    ) -> BoxFuture<'a, Result<AccountOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .patch(&self.phone_change_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(&serde_json::json!({
                    "password": password,
                    "phone": phone,
                }))
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_account(status.as_u16()))
        })
    }

    fn read_privacy<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<PrivacyOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .get(&self.privacy_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_privacy(status.as_u16(), &body))
        })
    }

    fn update_privacy<'a>(
        &'a self,
        access_token: &'a str,
        payload: &'a serde_json::Value,
    ) -> BoxFuture<'a, Result<PrivacyOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .patch(&self.privacy_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .json(payload)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_privacy(status.as_u16(), &body))
        })
    }

    fn list_blocks<'a>(
        &'a self,
        access_token: &'a str,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            let response = self
                .client
                .get(&self.blocks_url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let body = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_blocklist_list(status.as_u16(), &body))
        })
    }

    fn block_user<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        self.send_block_mutation(access_token, username, reqwest::Method::POST)
    }

    fn unblock_user<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        self.send_block_mutation(access_token, username, reqwest::Method::DELETE)
    }
}

impl ReqwestAuthUpstream {
    fn send_block_mutation<'a>(
        &'a self,
        access_token: &'a str,
        username: &'a str,
        method: reqwest::Method,
    ) -> BoxFuture<'a, Result<BlocklistOutcome, AuthUpstreamError>> {
        Box::pin(async move {
            if !crate::people_upstream::valid_follow_username(username) {
                return Ok(BlocklistOutcome::Rejected);
            }
            let path = format!("{AUTH_BLOCKS_PATH}/{username}");
            let Ok(url) = flora_client_http::join_url(&self.base, &path) else {
                return Ok(BlocklistOutcome::Unavailable);
            };
            let response = self
                .client
                .request(method, &url)
                .header(reqwest::header::ACCEPT, "application/json")
                .bearer_auth(access_token)
                .send()
                .await
                .map_err(|_| AuthUpstreamError::Client)?;
            let status = response.status();
            let _ = read_capped(response, self.max_body_bytes)
                .await
                .ok_or(AuthUpstreamError::Client)?;
            Ok(classify_blocklist_mutation(status.as_u16()))
        })
    }
}

/// Bounds a client rate-limit key to 64 visible ASCII characters and turns it
/// into a header value; an unusable key is omitted (falls back to `anon`).
fn client_key_header(key: &str) -> Option<reqwest::header::HeaderValue> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || !trimmed.chars().all(|ch| ch.is_ascii_graphic())
    {
        return None;
    }
    reqwest::header::HeaderValue::from_str(trimmed).ok()
}

fn classify(status: u16, body: &[u8]) -> LoginOutcome {
    match status {
        200 => {
            if let Ok(response) = serde_json::from_slice::<LoginResponse>(body) {
                return LoginOutcome::Success(response);
            }
            if let Ok(challenge) = serde_json::from_slice::<TwoFactorChallengeResponse>(body)
                && challenge.requires_two_factor
            {
                return LoginOutcome::TwoFactor;
            }
            // A 200 that matches neither closed contract is an upstream defect,
            // not a credential verdict.
            LoginOutcome::Unavailable
        }
        400 | 401 | 403 => LoginOutcome::Rejected,
        // An upstream rate limit is not a credential verdict; the shell has its
        // own anonymous limit and reports this as a temporary outage.
        429 => LoginOutcome::Unavailable,
        _ => LoginOutcome::Unavailable,
    }
}

fn classify_viewer(status: u16, body: &[u8]) -> ViewerOutcome {
    match status {
        200 => serde_json::from_slice::<MeResponse>(body)
            .map(|viewer| ViewerOutcome::Viewer(Box::new(viewer)))
            .unwrap_or(ViewerOutcome::Unavailable),
        401 | 403 => ViewerOutcome::Unauthenticated,
        _ => ViewerOutcome::Unavailable,
    }
}

fn classify_security(status: u16, body: &[u8]) -> SecurityOutcome {
    match status {
        200 => serde_json::from_slice::<SecurityStatus>(body)
            .map(SecurityOutcome::Status)
            .unwrap_or(SecurityOutcome::Unavailable),
        401 | 403 => SecurityOutcome::Unauthenticated,
        _ => SecurityOutcome::Unavailable,
    }
}

fn classify_refresh(status: u16, body: &[u8]) -> RefreshOutcome {
    match status {
        200 => serde_json::from_slice::<LoginResponse>(body).map_or(
            // A 200 that breaks the closed pair contract is an upstream defect;
            // the session survives so a later attempt can succeed.
            RefreshOutcome::Unavailable,
            RefreshOutcome::Success,
        ),
        400 | 401 | 403 => RefreshOutcome::Rejected,
        _ => RefreshOutcome::Unavailable,
    }
}

fn classify_setup(status: u16, body: &[u8]) -> SetupOutcome {
    match status {
        200 => match serde_json::from_slice::<TwoFactorSetupResponse>(body) {
            Ok(setup) if valid_enrollment(&setup) => SetupOutcome::Setup(setup),
            // A 200 that breaks the closed contract or carries an unusable
            // secret is an upstream defect, not an enrolment.
            _ => SetupOutcome::Unavailable,
        },
        401 => SetupOutcome::Unauthenticated,
        400 | 403 | 409 | 422 => SetupOutcome::Rejected,
        _ => SetupOutcome::Unavailable,
    }
}

fn classify_account(status: u16) -> AccountOutcome {
    match status {
        200..=204 => AccountOutcome::Done,
        401 => AccountOutcome::Unauthenticated,
        400 | 403 | 409 | 422 => AccountOutcome::Rejected,
        _ => AccountOutcome::Unavailable,
    }
}

fn classify_privacy(status: u16, body: &[u8]) -> PrivacyOutcome {
    match status {
        200 => PrivacyOutcome::Loaded(body.to_vec()),
        400 | 422 => PrivacyOutcome::Rejected,
        401 => PrivacyOutcome::Unauthenticated,
        _ => PrivacyOutcome::Unavailable,
    }
}

fn classify_blocklist_list(status: u16, body: &[u8]) -> BlocklistOutcome {
    match status {
        200 => BlocklistOutcome::Loaded(body.to_vec()),
        401 => BlocklistOutcome::Unauthenticated,
        _ => BlocklistOutcome::Unavailable,
    }
}

fn classify_blocklist_mutation(status: u16) -> BlocklistOutcome {
    match status {
        200 | 201 | 204 => BlocklistOutcome::Done,
        404 => BlocklistOutcome::NotFound,
        400 | 403 | 409 | 422 => BlocklistOutcome::Rejected,
        401 => BlocklistOutcome::Unauthenticated,
        _ => BlocklistOutcome::Unavailable,
    }
}

fn classify_email_change_start(status: u16, body: &[u8]) -> EmailChangeStartOutcome {
    match status {
        200 => match serde_json::from_slice::<EmailChangeInitWire>(body) {
            Ok(init) if valid_flow_token(&init.change_token) => EmailChangeStartOutcome::Started {
                change_token: init.change_token,
                dev_verification_code: valid_dev_hint(init.dev_verification_code),
            },
            _ => EmailChangeStartOutcome::Unavailable,
        },
        409 => EmailChangeStartOutcome::EmailTaken,
        401 => EmailChangeStartOutcome::Unauthenticated,
        400 | 403 | 422 => EmailChangeStartOutcome::Rejected,
        _ => EmailChangeStartOutcome::Unavailable,
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmailChangeInitWire {
    change_token: String,
    #[serde(default)]
    dev_verification_code: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegisterInitWire {
    verification_token: String,
    #[serde(default)]
    dev_verification_code: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResetInitWire {
    reset_token: String,
    #[serde(default)]
    dev_verification_code: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResetVerifyWire {
    completion_token: String,
}

#[derive(serde::Deserialize)]
struct ResetCompleteWire {
    ok: bool,
}

#[derive(serde::Deserialize)]
struct ResetErrorWire {
    #[serde(default)]
    code: Option<String>,
}

/// A flow token travels through an unsigned hidden field: bound into the form
/// token, it must stay non-empty, bounded and an opaque identifier alphabet.
#[must_use]
pub fn valid_flow_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// A development code hint is rendered as text; keep it bounded and printable.
#[must_use]
pub fn valid_dev_hint(hint: Option<String>) -> Option<String> {
    hint.filter(|value| {
        !value.is_empty() && value.len() <= 64 && value.bytes().all(|byte| byte.is_ascii_graphic())
    })
}

/// Email input validation shared by the shell auth forms.
#[must_use]
pub fn valid_account_email(email: &str) -> bool {
    let email = email.trim();
    !email.is_empty()
        && email.len() <= 254
        && !email.chars().any(char::is_control)
        && !email.chars().any(char::is_whitespace)
        && email
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty())
}

fn classify_register(status: u16, body: &[u8]) -> RegisterOutcome {
    match status {
        200 => match serde_json::from_slice::<RegisterInitWire>(body) {
            Ok(init) if valid_flow_token(&init.verification_token) => RegisterOutcome::Started {
                verification_token: init.verification_token,
                dev_verification_code: valid_dev_hint(init.dev_verification_code),
            },
            _ => RegisterOutcome::Unavailable,
        },
        409 => RegisterOutcome::EmailTaken,
        400 | 422 => RegisterOutcome::Rejected,
        _ => RegisterOutcome::Unavailable,
    }
}

fn classify_register_verify(status: u16, body: &[u8]) -> RegisterVerifyOutcome {
    match status {
        200 => match classify(200, body) {
            LoginOutcome::Success(tokens) => RegisterVerifyOutcome::Verified(tokens),
            _ => RegisterVerifyOutcome::Unavailable,
        },
        401 | 403 => RegisterVerifyOutcome::InvalidCode,
        409 => RegisterVerifyOutcome::EmailTaken,
        400 | 404 | 410 => RegisterVerifyOutcome::Expired,
        _ => RegisterVerifyOutcome::Unavailable,
    }
}

fn classify_reset_start(status: u16, body: &[u8]) -> ResetStartOutcome {
    match status {
        200 => match serde_json::from_slice::<ResetInitWire>(body) {
            Ok(init) if valid_flow_token(&init.reset_token) => ResetStartOutcome::Started {
                reset_token: init.reset_token,
                dev_verification_code: valid_dev_hint(init.dev_verification_code),
            },
            _ => ResetStartOutcome::Unavailable,
        },
        400 | 422 => ResetStartOutcome::Rejected,
        429 => ResetStartOutcome::RateLimited,
        _ => ResetStartOutcome::Unavailable,
    }
}

fn classify_reset_verify(status: u16, body: &[u8]) -> ResetVerifyOutcome {
    match status {
        200 => match serde_json::from_slice::<ResetVerifyWire>(body) {
            Ok(verified) if valid_flow_token(&verified.completion_token) => {
                ResetVerifyOutcome::Verified {
                    completion_token: verified.completion_token,
                }
            }
            _ => ResetVerifyOutcome::Unavailable,
        },
        400 => ResetVerifyOutcome::InvalidCode,
        401 | 403 => {
            let expired = serde_json::from_slice::<ResetErrorWire>(body)
                .ok()
                .and_then(|wire| wire.code)
                .is_some_and(|code| code == "auth.password_reset.expired");
            if expired {
                ResetVerifyOutcome::Expired
            } else {
                ResetVerifyOutcome::InvalidCode
            }
        }
        _ => ResetVerifyOutcome::Unavailable,
    }
}

fn classify_reset_complete(status: u16, body: &[u8]) -> ResetCompleteOutcome {
    match status {
        200 => match serde_json::from_slice::<ResetCompleteWire>(body) {
            Ok(wire) if wire.ok => ResetCompleteOutcome::Done,
            Ok(_) => ResetCompleteOutcome::Rejected,
            Err(_) => ResetCompleteOutcome::Unavailable,
        },
        400 | 422 => ResetCompleteOutcome::Rejected,
        401 | 403 => ResetCompleteOutcome::Expired,
        _ => ResetCompleteOutcome::Unavailable,
    }
}

/// Whether an issued enrolment is safe to render: a bounded ASCII secret and a
/// bounded `otpauth://` URI without control characters.
fn valid_enrollment(setup: &TwoFactorSetupResponse) -> bool {
    let secret_ok = !setup.secret.is_empty()
        && setup.secret.len() <= 256
        && setup.secret.bytes().all(|byte| byte.is_ascii_graphic());
    let uri_ok = setup.otp_auth_uri.starts_with("otpauth://")
        && setup.otp_auth_uri.len() <= 2048
        && !setup.otp_auth_uri.chars().any(char::is_control);
    secret_ok && uri_ok
}

async fn read_capped(mut response: reqwest::Response, max_body_bytes: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len().saturating_add(chunk.len()) > max_body_bytes {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> LoginRequest {
        LoginRequest {
            email: Some("alice@example.com".to_string()),
            phone: None,
            password: Some("correct horse battery staple".to_string()),
            two_factor_code: None,
        }
    }

    #[test]
    fn success_and_two_factor_are_distinguished_by_contract_shape() {
        let tokens = br#"{"accessToken":"a","refreshToken":"r","expiresAt":"2026-11-23T10:00:00Z","tokenType":"Bearer","requiresProfileCompletion":false}"#;
        match classify(200, tokens) {
            LoginOutcome::Success(response) => {
                assert_eq!(response.access_token, "a");
                assert_eq!(response.refresh_token, "r");
                assert!(!response.requires_profile_completion);
            }
            other => panic!("expected success, got {other:?}"),
        }

        assert!(matches!(
            classify(200, br#"{"requiresTwoFactor":true,"error":null}"#),
            LoginOutcome::TwoFactor
        ));
    }

    #[test]
    fn credential_failures_and_upstream_faults_stay_distinct() {
        for status in [400, 401, 403] {
            assert!(matches!(
                classify(status, b"{\"error\":\"no\"}"),
                LoginOutcome::Rejected
            ));
        }
        assert!(matches!(classify(429, b""), LoginOutcome::Unavailable));
        assert!(matches!(classify(500, b""), LoginOutcome::Unavailable));
        assert!(matches!(classify(502, b"{}"), LoginOutcome::Unavailable));
        // A closed-contract violation is never reported as a credential verdict.
        assert!(matches!(classify(200, b"{}"), LoginOutcome::Unavailable));
        assert!(matches!(
            classify(200, b"not json"),
            LoginOutcome::Unavailable
        ));
        assert!(matches!(
            classify(200, br#"{"requiresTwoFactor":false,"error":null}"#),
            LoginOutcome::Unavailable
        ));
    }

    #[tokio::test]
    async fn transport_posts_json_and_keeps_the_response_capped() {
        use axum::routing::post;
        use axum::{Json, Router};

        let app = Router::new().route(
            AUTH_LOGIN_PATH,
            post(|Json(body): Json<LoginRequest>| async move {
                assert_eq!(body.email.as_deref(), Some("alice@example.com"));
                Json(serde_json::json!({
                    "accessToken": "a",
                    "refreshToken": "r",
                    "expiresAt": "2026-11-23T10:00:00Z",
                    "tokenType": "Bearer",
                    "requiresProfileCompletion": true,
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        match upstream.login(&request()).await.expect("login") {
            LoginOutcome::Success(response) => {
                assert!(response.requires_profile_completion);
                assert_eq!(response.token_type, "Bearer");
            }
            other => panic!("expected success, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn an_oversized_or_unreachable_response_is_unavailable() {
        use axum::Router;
        use axum::routing::post;

        let app = Router::new().route(AUTH_LOGIN_PATH, post(|| async { "x".repeat(1024) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}"))
            .expect("transport")
            .with_max_body_bytes(64);
        assert_eq!(
            upstream.login(&request()).await.expect_err("capped"),
            AuthUpstreamError::Client
        );

        // Nothing listens on the reserved TEST-NET address.
        let unreachable = ReqwestAuthUpstream::new("http://192.0.2.1:9").expect("transport");
        assert_eq!(
            unreachable
                .login(&request())
                .await
                .expect_err("unreachable"),
            AuthUpstreamError::Client
        );
    }

    #[test]
    fn viewer_verdicts_are_not_confused_with_upstream_faults() {
        let viewer = br#"{"userUuid":"7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d","username":"alice","displayName":"Alice","status":"","phone":"","email":"alice@example.org","followersCount":1,"followingCount":2,"accountBlocked":false}"#;
        match classify_viewer(200, viewer) {
            ViewerOutcome::Viewer(response) => {
                assert_eq!(response.username, "alice");
                assert_eq!(
                    response.user_uuid.as_str(),
                    "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d"
                );
                assert!(!response.account_blocked);
            }
            other => panic!("expected viewer, got {other:?}"),
        }
        for status in [401, 403] {
            assert!(matches!(
                classify_viewer(status, b"{}"),
                ViewerOutcome::Unauthenticated
            ));
        }
        for (status, body) in [
            (500, b"{}".as_slice()),
            (429, b"".as_slice()),
            (200, b"not json".as_slice()),
            (200, b"{}".as_slice()),
            (
                200,
                br#"{"userUuid":"7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d","username":"alice","displayName":"Alice","status":"","phone":"","email":"a@b.c","followersCount":1,"followingCount":2,"accountBlocked":false,"roles":[]}"#.as_slice(),
            ),
        ] {
            assert!(
                matches!(classify_viewer(status, body), ViewerOutcome::Unavailable),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn viewer_transport_sends_bearer_and_parses_the_closed_contract() {
        use axum::Router;
        use axum::http::HeaderMap;
        use axum::routing::get;

        let app = Router::new().route(
            AUTH_ME_PATH,
            get(|headers: HeaderMap| async move {
                assert_eq!(
                    headers
                        .get(axum::http::header::AUTHORIZATION)
                        .and_then(|value| value.to_str().ok()),
                    Some("Bearer access-1")
                );
                axum::Json(serde_json::json!({
                    "userUuid": "7b0c1a2d-3e4f-4a5b-8c9d-0e1f2a3b4c5d",
                    "username": "alice",
                    "displayName": "Alice",
                    "status": "",
                    "phone": "",
                    "email": "alice@example.org",
                    "followersCount": 1,
                    "followingCount": 2,
                    "accountBlocked": false,
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        match upstream.me("access-1").await.expect("viewer") {
            ViewerOutcome::Viewer(viewer) => {
                assert_eq!(viewer.username, "alice");
                assert_eq!(viewer.followers_count, 1);
            }
            other => panic!("expected viewer, got {other:?}"),
        }
    }

    #[test]
    fn security_verdicts_are_not_confused_with_upstream_faults() {
        let status = br#"{"twoFactorEnabled":true,"emailVerified":false,"phoneVerified":true,"requireNewDeviceApproval":false,"requireChatProtectionFromUntrustedDevices":false}"#;
        match classify_security(200, status) {
            SecurityOutcome::Status(status) => {
                assert!(status.two_factor_enabled);
                assert!(!status.email_verified);
                assert!(status.phone_verified);
            }
            other => panic!("expected status, got {other:?}"),
        }
        for status in [401, 403] {
            assert!(matches!(
                classify_security(status, b"{}"),
                SecurityOutcome::Unauthenticated
            ));
        }
        for (status, body) in [
            (500, b"{}".as_slice()),
            (429, b"".as_slice()),
            (200, b"not json".as_slice()),
            (200, b"{}".as_slice()),
            (200, br#"{"twoFactorEnabled":true}"#.as_slice()),
            (
                200,
                br#"{"twoFactorEnabled":true,"emailVerified":false,"phoneVerified":true,"requireNewDeviceApproval":false,"requireChatProtectionFromUntrustedDevices":false,"roles":[]}"#.as_slice(),
            ),
        ] {
            assert!(
                matches!(classify_security(status, body), SecurityOutcome::Unavailable),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn security_transport_sends_bearer_and_parses_the_closed_contract() {
        use axum::Router;
        use axum::http::{HeaderMap, StatusCode};
        use axum::response::IntoResponse;
        use axum::routing::get;

        let app = Router::new().route(
            AUTH_SECURITY_PATH,
            get(|headers: HeaderMap| async move {
                match headers
                    .get(axum::http::header::AUTHORIZATION)
                    .and_then(|value| value.to_str().ok())
                {
                    Some("Bearer access-1") => axum::Json(serde_json::json!({
                        "twoFactorEnabled": true,
                        "emailVerified": false,
                        "phoneVerified": true,
                        "requireNewDeviceApproval": false,
                        "requireChatProtectionFromUntrustedDevices": false,
                    }))
                    .into_response(),
                    Some("Bearer expired") => StatusCode::UNAUTHORIZED.into_response(),
                    _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        match upstream.security_status("access-1").await.expect("status") {
            SecurityOutcome::Status(status) => {
                assert!(status.two_factor_enabled);
                assert!(!status.email_verified);
                assert!(status.phone_verified);
            }
            other => panic!("expected status, got {other:?}"),
        }
        assert_eq!(
            upstream.security_status("expired").await.expect("expired"),
            SecurityOutcome::Unauthenticated
        );
        assert_eq!(
            upstream.security_status("broken").await.expect("broken"),
            SecurityOutcome::Unavailable
        );
    }

    #[test]
    fn refresh_verdicts_are_not_confused_with_upstream_faults() {
        let pair = br#"{"accessToken":"a2","refreshToken":"r2","expiresAt":"2026-11-23T10:00:00Z","tokenType":"Bearer","requiresProfileCompletion":false}"#;
        match classify_refresh(200, pair) {
            RefreshOutcome::Success(response) => {
                assert_eq!(response.access_token, "a2");
                assert_eq!(response.refresh_token, "r2");
            }
            other => panic!("expected rotation, got {other:?}"),
        }
        for status in [400, 401, 403] {
            assert!(matches!(
                classify_refresh(status, b"{\"error\":\"no\"}"),
                RefreshOutcome::Rejected
            ));
        }
        for status in [429, 500, 502, 503] {
            assert!(matches!(
                classify_refresh(status, b""),
                RefreshOutcome::Unavailable
            ));
        }
        // A 200 that breaks the closed pair contract is an upstream defect.
        assert!(matches!(
            classify_refresh(200, b"{}"),
            RefreshOutcome::Unavailable
        ));
        assert!(matches!(
            classify_refresh(200, b"not json"),
            RefreshOutcome::Unavailable
        ));
        assert!(matches!(
            classify_refresh(200, br#"{"requiresTwoFactor":true,"error":null}"#),
            RefreshOutcome::Unavailable
        ));
    }

    #[tokio::test]
    async fn refresh_posts_the_server_side_token_and_logout_sends_the_bearer() {
        use axum::routing::post;
        use axum::{Json, Router};

        let app = Router::new()
            .route(
                AUTH_REFRESH_PATH,
                post(|Json(body): Json<RefreshRequest>| async move {
                    assert_eq!(body.refresh_token.as_deref(), Some("r1"));
                    Json(serde_json::json!({
                        "accessToken": "a2",
                        "refreshToken": "r2",
                        "expiresAt": "2026-11-23T10:00:00Z",
                        "tokenType": "Bearer",
                        "requiresProfileCompletion": false,
                    }))
                }),
            )
            .route(
                AUTH_LOGOUT_PATH,
                post(|headers: axum::http::HeaderMap| async move {
                    assert_eq!(
                        headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer access-2")
                    );
                    axum::http::StatusCode::OK
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        let refresh = upstream
            .refresh(&RefreshRequest {
                refresh_token: Some("r1".to_string()),
            })
            .await
            .expect("refresh");
        match refresh {
            RefreshOutcome::Success(response) => assert_eq!(response.refresh_token, "r2"),
            other => panic!("expected rotation, got {other:?}"),
        }
        upstream.logout("access-2").await.expect("logout");
    }

    #[tokio::test]
    async fn scoped_anonymous_transports_forward_the_client_key_header() {
        use axum::routing::post;
        use axum::{Json, Router};

        let app = Router::new()
            .route(
                AUTH_LOGIN_PATH,
                post(
                    |headers: axum::http::HeaderMap, Json(_body): Json<LoginRequest>| async move {
                        assert_eq!(
                            headers
                                .get(AUTH_CLIENT_KEY_HEADER)
                                .and_then(|value| value.to_str().ok()),
                            Some("203.0.113.9")
                        );
                        Json(serde_json::json!({
                            "accessToken": "a",
                            "refreshToken": "r",
                            "expiresAt": "2026-11-23T10:00:00Z",
                            "tokenType": "Bearer",
                            "requiresProfileCompletion": false,
                        }))
                    },
                ),
            )
            .route(
                AUTH_REFRESH_PATH,
                post(
                    |headers: axum::http::HeaderMap, Json(_body): Json<RefreshRequest>| async move {
                        assert_eq!(
                            headers
                                .get(AUTH_CLIENT_KEY_HEADER)
                                .and_then(|value| value.to_str().ok()),
                            Some("session:abc123")
                        );
                        Json(serde_json::json!({
                            "accessToken": "a2",
                            "refreshToken": "r2",
                            "expiresAt": "2026-11-23T10:00:00Z",
                            "tokenType": "Bearer",
                            "requiresProfileCompletion": false,
                        }))
                    },
                ),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });
        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");

        assert!(matches!(
            upstream
                .login_scoped(&request(), "203.0.113.9")
                .await
                .expect("login"),
            LoginOutcome::Success(_)
        ));
        assert!(matches!(
            upstream
                .refresh_scoped(
                    &RefreshRequest {
                        refresh_token: Some("r1".into()),
                    },
                    "session:abc123",
                )
                .await
                .expect("refresh"),
            RefreshOutcome::Success(_)
        ));

        // Keys that do not fit the bounded header grammar are dropped, not sent.
        assert!(client_key_header("bad key\n").is_none());
        assert!(client_key_header(&"x".repeat(65)).is_none());
        assert!(client_key_header("203.0.113.9").is_some());
    }

    #[test]
    fn enrolment_outcomes_redact_the_secret_in_debug() {
        let setup = SetupOutcome::Setup(TwoFactorSetupResponse {
            secret: "JBSWY3DPEHPK3PXP".to_string(),
            otp_auth_uri: "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP".to_string(),
        });
        let debug = format!("{setup:?}");
        assert!(debug.contains("Setup"));
        assert!(!debug.contains("JBSWY3DPEHPK3PXP"));
        assert!(!debug.contains("otpauth"));
    }

    #[test]
    fn enrolment_contract_violations_are_not_rendered() {
        let valid = br#"{"secret":"JBSWY3DPEHPK3PXP","otpAuthUri":"otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP"}"#;
        match classify_setup(200, valid) {
            SetupOutcome::Setup(setup) => {
                assert_eq!(setup.secret, "JBSWY3DPEHPK3PXP");
                assert!(setup.otp_auth_uri.starts_with("otpauth://"));
            }
            other => panic!("expected setup, got {other:?}"),
        }
        for (body, label) in [
            (&b"{}"[..], "missing fields"),
            (b"not json", "not json"),
            (
                br#"{"secret":"JBSWY3DPEHPK3PXP","otpAuthUri":"https://example.com"}"#,
                "wrong scheme",
            ),
            (
                br#"{"secret":"JBSW Y3DP","otpAuthUri":"otpauth://totp/x"}"#,
                "secret with a space",
            ),
            (
                br#"{"secret":"JBSWY3DP","otpAuthUri":"otpauth://totp/x\u0007"}"#,
                "control character",
            ),
            (
                br#"{"secret":"","otpAuthUri":"otpauth://totp/x"}"#,
                "empty secret",
            ),
        ] {
            assert!(
                matches!(classify_setup(200, body), SetupOutcome::Unavailable),
                "{label} must be a contract violation"
            );
        }
        assert!(matches!(
            classify_setup(401, b""),
            SetupOutcome::Unauthenticated
        ));
        for status in [400, 403, 409, 422] {
            assert!(matches!(
                classify_setup(status, b"{}"),
                SetupOutcome::Rejected
            ));
        }
        for status in [429, 500, 502, 503] {
            assert!(matches!(
                classify_setup(status, b""),
                SetupOutcome::Unavailable
            ));
        }
    }

    #[test]
    fn account_mutation_statuses_are_three_way() {
        for status in [200, 201, 202, 204] {
            assert_eq!(classify_account(status), AccountOutcome::Done);
        }
        assert_eq!(classify_account(401), AccountOutcome::Unauthenticated);
        for status in [400, 403, 409, 422] {
            assert_eq!(classify_account(status), AccountOutcome::Rejected);
        }
        for status in [404, 429, 500, 502, 503] {
            assert_eq!(classify_account(status), AccountOutcome::Unavailable);
        }
    }

    #[tokio::test]
    async fn two_factor_transport_sends_bearer_json_and_the_delete_verb() {
        use axum::routing::{delete, post};
        use axum::{Json, Router};

        let app = Router::new()
            .route(
                AUTH_TWO_FACTOR_SETUP_PATH,
                post(|headers: axum::http::HeaderMap, Json(body): Json<TwoFactorPasswordRequest>| async move {
                    assert_eq!(
                        headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer access-2")
                    );
                    assert_eq!(body.password.as_deref(), Some("secret"));
                    Json(serde_json::json!({
                        "secret": "JBSWY3DPEHPK3PXP",
                        "otpAuthUri": "otpauth://totp/Flora:alice?secret=JBSWY3DPEHPK3PXP",
                    }))
                }),
            )
            .route(
                AUTH_TWO_FACTOR_ENABLE_PATH,
                post(|headers: axum::http::HeaderMap, Json(body): Json<TwoFactorCodeRequest>| async move {
                    assert_eq!(
                        headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer access-2")
                    );
                    assert_eq!(body.code.as_deref(), Some("123456"));
                    axum::http::StatusCode::NO_CONTENT
                }),
            )
            .route(
                AUTH_TWO_FACTOR_PATH,
                delete(|headers: axum::http::HeaderMap, Json(body): Json<DisableTwoFactorRequest>| async move {
                    assert_eq!(
                        headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer access-2")
                    );
                    assert_eq!(body.password.as_deref(), Some("secret"));
                    assert_eq!(body.code.as_deref(), Some("123456"));
                    axum::http::StatusCode::NO_CONTENT
                }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        match upstream
            .begin_two_factor_setup(
                "access-2",
                &TwoFactorPasswordRequest {
                    password: Some("secret".to_string()),
                },
            )
            .await
            .expect("setup")
        {
            SetupOutcome::Setup(setup) => assert_eq!(setup.secret, "JBSWY3DPEHPK3PXP"),
            other => panic!("expected setup, got {other:?}"),
        }
        assert_eq!(
            upstream
                .enable_two_factor(
                    "access-2",
                    &TwoFactorCodeRequest {
                        code: Some("123456".to_string()),
                    },
                )
                .await
                .expect("enable"),
            AccountOutcome::Done
        );
        assert_eq!(
            upstream
                .disable_two_factor(
                    "access-2",
                    &DisableTwoFactorRequest {
                        password: Some("secret".to_string()),
                        code: Some("123456".to_string()),
                    },
                )
                .await
                .expect("disable"),
            AccountOutcome::Done
        );
    }

    #[tokio::test]
    async fn profile_update_patches_json_with_bearer_and_classifies_statuses() {
        use axum::Router;
        use axum::http::StatusCode;
        use axum::response::IntoResponse;
        use axum::routing::patch;

        let app = Router::new().route(
            AUTH_PROFILE_PATH,
            patch(
                |headers: axum::http::HeaderMap, body: axum::Json<serde_json::Value>| async move {
                    assert_eq!(
                        headers
                            .get(axum::http::header::AUTHORIZATION)
                            .and_then(|value| value.to_str().ok()),
                        Some("Bearer access-3")
                    );
                    assert_eq!(body["displayName"], "Alice");
                    if body["username"] == "detailed" {
                        assert_eq!(body["status"], "Building things");
                        assert_eq!(body["birthDate"], "1984-08-17");
                    }
                    match body["username"].as_str() {
                        Some("detailed") => StatusCode::NO_CONTENT.into_response(),
                        Some("taken") => (StatusCode::CONFLICT, "taken").into_response(),
                        Some("bad") => (StatusCode::BAD_REQUEST, "bad").into_response(),
                        Some("expired") => (StatusCode::UNAUTHORIZED, "expired").into_response(),
                        Some("broken") => {
                            (StatusCode::INTERNAL_SERVER_ERROR, "boom").into_response()
                        }
                        _ => StatusCode::NO_CONTENT.into_response(),
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        assert_eq!(
            upstream
                .update_profile(
                    "access-3",
                    &ProfileUpdate {
                        display_name: "Alice",
                        username: "alice",
                        status: None,
                        birth_date: None,
                    },
                )
                .await
                .expect("update"),
            AccountOutcome::Done
        );
        assert_eq!(
            upstream
                .update_profile(
                    "access-3",
                    &ProfileUpdate {
                        display_name: "Alice",
                        username: "detailed",
                        status: Some("Building things"),
                        birth_date: Some("1984-08-17"),
                    },
                )
                .await
                .expect("update"),
            AccountOutcome::Done,
            "status and birthDate travel only when supplied"
        );
        for (username, expected) in [
            ("taken", AccountOutcome::Rejected),
            ("bad", AccountOutcome::Rejected),
            ("expired", AccountOutcome::Unauthenticated),
            ("broken", AccountOutcome::Unavailable),
        ] {
            assert_eq!(
                upstream
                    .update_profile(
                        "access-3",
                        &ProfileUpdate {
                            display_name: "Alice",
                            username,
                            status: None,
                            birth_date: None,
                        },
                    )
                    .await
                    .expect("update"),
                expected,
                "{username}"
            );
        }
    }

    #[tokio::test]
    async fn logout_treats_an_already_dead_upstream_session_as_done() {
        use axum::Router;
        use axum::http::StatusCode;
        use axum::routing::post;

        let app = Router::new().route(
            AUTH_LOGOUT_PATH,
            post(|| async { (StatusCode::UNAUTHORIZED, "unauthorized") }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        upstream.logout("expired").await.expect("already gone");

        // A real upstream fault is reported, not silently treated as revoked.
        let failing = Router::new().route(
            AUTH_LOGOUT_PATH,
            post(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "boom") }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, failing).await.expect("serve") });
        let failing = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        assert_eq!(
            failing.logout("access").await.expect_err("upstream fault"),
            AuthUpstreamError::Client
        );

        let unreachable = ReqwestAuthUpstream::new("http://192.0.2.1:9").expect("transport");
        assert_eq!(
            unreachable.logout("access").await.expect_err("unreachable"),
            AuthUpstreamError::Client
        );
    }

    #[test]
    fn register_and_reset_classifiers_follow_the_closed_contract() {
        match classify_register(
            200,
            br#"{"verificationToken":"v-token","expiresAt":"2026-11-23T10:00:00Z","devVerificationCode":"123456"}"#,
        ) {
            RegisterOutcome::Started {
                verification_token,
                dev_verification_code,
            } => {
                assert_eq!(verification_token, "v-token");
                assert_eq!(dev_verification_code.as_deref(), Some("123456"));
            }
            other => panic!("expected started, got {other:?}"),
        }
        assert_eq!(
            classify_register(200, br#"{"verificationToken":""}"#),
            RegisterOutcome::Unavailable
        );
        assert_eq!(
            classify_register(200, b"not json"),
            RegisterOutcome::Unavailable
        );
        assert_eq!(classify_register(409, b"{}"), RegisterOutcome::EmailTaken);
        assert_eq!(classify_register(400, b"{}"), RegisterOutcome::Rejected);
        assert_eq!(classify_register(500, b"{}"), RegisterOutcome::Unavailable);

        let tokens = br#"{"accessToken":"a","refreshToken":"r","expiresAt":"2026-11-23T10:00:00Z","tokenType":"Bearer","requiresProfileCompletion":true}"#;
        assert!(matches!(
            classify_register_verify(200, tokens),
            RegisterVerifyOutcome::Verified(response) if response.requires_profile_completion
        ));
        assert!(matches!(
            classify_register_verify(200, b"{}"),
            RegisterVerifyOutcome::Unavailable
        ));
        assert!(matches!(
            classify_register_verify(401, b"{}"),
            RegisterVerifyOutcome::InvalidCode
        ));
        assert!(matches!(
            classify_register_verify(400, b"{}"),
            RegisterVerifyOutcome::Expired
        ));
        assert!(matches!(
            classify_register_verify(409, b"{}"),
            RegisterVerifyOutcome::EmailTaken
        ));

        assert!(matches!(
            classify_reset_start(200, br#"{"resetToken":"r-token","expiresAt":"x"}"#),
            ResetStartOutcome::Started { reset_token, .. } if reset_token == "r-token"
        ));
        assert_eq!(
            classify_reset_start(429, b"{}"),
            ResetStartOutcome::RateLimited
        );
        assert_eq!(
            classify_reset_start(400, b"{}"),
            ResetStartOutcome::Rejected
        );
        assert!(matches!(
            classify_reset_verify(200, br#"{"completionToken":"c-token","expiresAt":"x"}"#),
            ResetVerifyOutcome::Verified { completion_token } if completion_token == "c-token"
        ));
        assert!(matches!(
            classify_reset_verify(
                401,
                br#"{"error":"expired","code":"auth.password_reset.expired"}"#
            ),
            ResetVerifyOutcome::Expired
        ));
        assert!(matches!(
            classify_reset_verify(
                401,
                br#"{"error":"bad","code":"auth.password_reset.invalid_code"}"#
            ),
            ResetVerifyOutcome::InvalidCode
        ));
        assert!(matches!(
            classify_reset_verify(400, b"{}"),
            ResetVerifyOutcome::InvalidCode
        ));
        assert_eq!(
            classify_reset_complete(200, br#"{"ok":true}"#),
            ResetCompleteOutcome::Done
        );
        assert_eq!(
            classify_reset_complete(200, br#"{"ok":false}"#),
            ResetCompleteOutcome::Rejected
        );
        assert_eq!(
            classify_reset_complete(400, b"{}"),
            ResetCompleteOutcome::Rejected
        );
        assert_eq!(
            classify_reset_complete(401, b"{}"),
            ResetCompleteOutcome::Expired
        );
    }

    #[tokio::test]
    async fn registration_and_reset_transports_post_the_closed_json_bodies() {
        use axum::Router;
        use axum::routing::post;

        let app = Router::new()
            .route(
                AUTH_REGISTER_PATH,
                post(
                    |axum::Json(body): axum::Json<serde_json::Value>| async move {
                        assert_eq!(body["email"], "alice@example.com");
                        assert_eq!(body["password"], "secret-pass");
                        axum::Json(serde_json::json!({
                            "verificationToken": "v-token",
                            "expiresAt": "2026-11-23T10:00:00Z",
                            "devVerificationCode": "123456"
                        }))
                    },
                ),
            )
            .route(
                AUTH_VERIFY_REGISTRATION_PATH,
                post(
                    |axum::Json(body): axum::Json<serde_json::Value>| async move {
                        assert_eq!(body["verificationToken"], "v-token");
                        assert_eq!(body["code"], "123456");
                        axum::Json(serde_json::json!({
                            "accessToken": "a",
                            "refreshToken": "r",
                            "expiresAt": "2026-11-23T10:00:00Z",
                            "tokenType": "Bearer",
                            "requiresProfileCompletion": true
                        }))
                    },
                ),
            )
            .route(
                AUTH_CANCEL_REGISTRATION_PATH,
                post(
                    |axum::Json(body): axum::Json<serde_json::Value>| async move {
                        assert_eq!(body["verificationToken"], "v-token");
                        axum::http::StatusCode::OK
                    },
                ),
            )
            .route(
                AUTH_PASSWORD_RESET_START_PATH,
                post(
                    |axum::Json(body): axum::Json<serde_json::Value>| async move {
                        assert_eq!(body["email"], "alice@example.com");
                        axum::Json(serde_json::json!({
                            "resetToken": "r-token",
                            "expiresAt": "2026-11-23T10:00:00Z"
                        }))
                    },
                ),
            )
            .route(
                AUTH_PASSWORD_RESET_VERIFY_PATH,
                post(
                    |axum::Json(body): axum::Json<serde_json::Value>| async move {
                        assert_eq!(body["resetToken"], "r-token");
                        assert_eq!(body["code"], "654321");
                        axum::Json(serde_json::json!({
                            "completionToken": "c-token",
                            "expiresAt": "2026-11-23T10:00:00Z"
                        }))
                    },
                ),
            )
            .route(
                AUTH_PASSWORD_RESET_COMPLETE_PATH,
                post(
                    |axum::Json(body): axum::Json<serde_json::Value>| async move {
                        assert_eq!(body["completionToken"], "c-token");
                        assert_eq!(body["newPassword"], "new-secret");
                        axum::Json(serde_json::json!({ "ok": true }))
                    },
                ),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        assert_eq!(
            upstream
                .register("alice@example.com", "secret-pass")
                .await
                .expect("register"),
            RegisterOutcome::Started {
                verification_token: "v-token".to_string(),
                dev_verification_code: Some("123456".to_string()),
            }
        );
        assert!(matches!(
            upstream
                .verify_registration("v-token", "123456")
                .await
                .expect("verify"),
            RegisterVerifyOutcome::Verified(tokens) if tokens.requires_profile_completion
        ));
        upstream
            .cancel_registration("v-token")
            .await
            .expect("cancel");
        assert_eq!(
            upstream
                .password_reset_start("alice@example.com")
                .await
                .expect("start"),
            ResetStartOutcome::Started {
                reset_token: "r-token".to_string(),
                dev_verification_code: None,
            }
        );
        assert_eq!(
            upstream
                .password_reset_verify("r-token", "654321")
                .await
                .expect("verify reset"),
            ResetVerifyOutcome::Verified {
                completion_token: "c-token".to_string(),
            }
        );
        assert_eq!(
            upstream
                .password_reset_complete("c-token", "new-secret")
                .await
                .expect("complete"),
            ResetCompleteOutcome::Done
        );
    }

    #[test]
    fn email_change_start_classifier_is_closed() {
        assert_eq!(
            classify_email_change_start(
                200,
                br#"{"changeToken":"change-1","expiresAt":"2026-11-23T10:00:00Z","devVerificationCode":"123456"}"#,
            ),
            EmailChangeStartOutcome::Started {
                change_token: "change-1".to_string(),
                dev_verification_code: Some("123456".to_string()),
            }
        );
        for (body, label) in [
            (
                br#"{"changeToken":"","expiresAt":"x"}"#.as_slice(),
                "empty token",
            ),
            (
                br#"{"changeToken":"bad token","expiresAt":"x"}"#.as_slice(),
                "token with a space",
            ),
            (
                br#"{"changeToken":"bad:token","expiresAt":"x"}"#.as_slice(),
                "token with a colon",
            ),
            (br#"{}"#.as_slice(), "missing token"),
        ] {
            assert!(
                matches!(
                    classify_email_change_start(200, body),
                    EmailChangeStartOutcome::Unavailable
                ),
                "{label} must be a contract violation"
            );
        }
        assert_eq!(
            classify_email_change_start(409, b"{}"),
            EmailChangeStartOutcome::EmailTaken
        );
        assert_eq!(
            classify_email_change_start(401, b""),
            EmailChangeStartOutcome::Unauthenticated
        );
        for status in [400, 403, 422] {
            assert_eq!(
                classify_email_change_start(status, b"{}"),
                EmailChangeStartOutcome::Rejected
            );
        }
        for status in [404, 429, 500, 502, 503] {
            assert_eq!(
                classify_email_change_start(status, b""),
                EmailChangeStartOutcome::Unavailable
            );
        }
    }

    #[test]
    fn shared_auth_input_validators_are_tight() {
        assert!(valid_account_email("alice@example.com"));
        assert!(!valid_account_email("not-an-email"));
        assert!(!valid_account_email("a b@example.com"));
        assert!(!valid_account_email(""));
        assert!(valid_flow_token("0b6f2f8e-6b1f-4f7e-9e53-2a1f5c0d9e11"));
        assert!(!valid_flow_token("with:colon"));
        assert!(!valid_flow_token(""));
    }

    #[tokio::test]
    async fn account_security_transports_patch_and_post_closed_bodies() {
        use axum::routing::{patch, post};
        use axum::{Json, Router};

        let app = Router::new()
            .route(
                AUTH_CHANGE_PASSWORD_PATH,
                patch(
                    |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        assert_eq!(
                            headers
                                .get(axum::http::header::AUTHORIZATION)
                                .and_then(|v| v.to_str().ok()),
                            Some("Bearer access-3")
                        );
                        assert_eq!(body["currentPassword"], "old-secret");
                        assert_eq!(body["newPassword"], "new-secret");
                        axum::Json(serde_json::json!({ "message": "ok" }))
                    },
                ),
            )
            .route(
                AUTH_DELETE_ACCOUNT_PATH,
                post(
                    |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        assert_eq!(
                            headers
                                .get(axum::http::header::AUTHORIZATION)
                                .and_then(|v| v.to_str().ok()),
                            Some("Bearer access-3")
                        );
                        assert_eq!(body["password"], "old-secret");
                        axum::Json(serde_json::json!({ "message": "ok" }))
                    },
                ),
            )
            .route(
                AUTH_EMAIL_CHANGE_PATH,
                post(
                    |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        assert_eq!(
                            headers
                                .get(axum::http::header::AUTHORIZATION)
                                .and_then(|v| v.to_str().ok()),
                            Some("Bearer access-3")
                        );
                        assert_eq!(body["password"], "old-secret");
                        assert_eq!(body["newEmail"], "new@example.com");
                        axum::Json(serde_json::json!({
                            "changeToken": "change-token-1",
                            "expiresAt": "2026-11-23T10:00:00Z",
                            "devVerificationCode": "777777"
                        }))
                    },
                ),
            )
            .route(
                AUTH_EMAIL_CONFIRM_PATH,
                post(
                    |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        assert_eq!(
                            headers
                                .get(axum::http::header::AUTHORIZATION)
                                .and_then(|v| v.to_str().ok()),
                            Some("Bearer access-3")
                        );
                        assert_eq!(body["changeToken"], "change-token-1");
                        assert_eq!(body["code"], "777777");
                        axum::Json(serde_json::json!({ "email": "new@example.com", "message": "ok" }))
                    },
                ),
            )
            .route(
                AUTH_PHONE_CHANGE_PATH,
                patch(
                    |headers: axum::http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        assert_eq!(
                            headers
                                .get(axum::http::header::AUTHORIZATION)
                                .and_then(|v| v.to_str().ok()),
                            Some("Bearer access-3")
                        );
                        assert_eq!(body["password"], "old-secret");
                        assert_eq!(body["phone"], "+79000000000");
                        axum::Json(serde_json::json!({ "message": "ok" }))
                    },
                ),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

        let upstream = ReqwestAuthUpstream::new(&format!("http://{address}")).expect("transport");
        assert_eq!(
            upstream
                .change_password("access-3", "old-secret", "new-secret")
                .await
                .expect("password"),
            AccountOutcome::Done
        );
        assert_eq!(
            upstream
                .delete_account("access-3", "old-secret")
                .await
                .expect("delete"),
            AccountOutcome::Done
        );
        assert_eq!(
            upstream
                .begin_email_change("access-3", "old-secret", "new@example.com")
                .await
                .expect("begin email"),
            EmailChangeStartOutcome::Started {
                change_token: "change-token-1".to_string(),
                dev_verification_code: Some("777777".to_string()),
            }
        );
        assert_eq!(
            upstream
                .confirm_email_change("access-3", "change-token-1", "777777")
                .await
                .expect("confirm email"),
            AccountOutcome::Done
        );
        assert_eq!(
            upstream
                .change_phone("access-3", "old-secret", "+79000000000")
                .await
                .expect("phone"),
            AccountOutcome::Done
        );
    }
}
