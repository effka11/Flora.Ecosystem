//! Контракты модуля Verification — DTO и trait-порты без бизнес-логики (architecture.md §2.2).

use std::future::Future;
use std::pin::Pin;

use time::OffsetDateTime;
use uuid::Uuid;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// `VerificationChallengeKind.EmailRegistration`.
pub const KIND_EMAIL_REGISTRATION: i32 = 0;
/// `VerificationChallengeKind.EmailChange`.
pub const KIND_EMAIL_CHANGE: i32 = 1;
/// `VerificationChallengeKind.EmailPasswordReset`.
pub const KIND_EMAIL_PASSWORD_RESET: i32 = 2;
/// Email confirmation of switching new-device approval off.
pub const KIND_NEW_DEVICE_APPROVAL_DISABLE: i32 = 3;
/// Email confirmation of switching new-device approval on.
pub const KIND_NEW_DEVICE_APPROVAL_ENABLE: i32 = 4;
/// Email confirmation of switching chat protection from untrusted devices off.
pub const KIND_CHAT_PROTECTION_DISABLE: i32 = 5;
/// Email confirmation of switching chat protection from untrusted devices on.
pub const KIND_CHAT_PROTECTION_ENABLE: i32 = 6;
/// Email confirmation of trusting a previously untrusted device.
pub const KIND_DEVICE_TRUST: i32 = 7;
/// Email confirmation of unblocking a blocked device.
pub const KIND_DEVICE_UNBLOCK: i32 = 8;
/// Email confirmation of changing the password and revoking other sessions.
pub const KIND_PASSWORD_CHANGE_SESSIONS: i32 = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ChallengeValidateStatus {
    Success = 0,
    NotFound = 1,
    Expired = 2,
    CodeMismatch = 3,
}

#[derive(Debug, Clone)]
pub struct ChallengeBeginResult {
    pub token: Uuid,
    pub expires_at_utc: OffsetDateTime,
    pub dev_code: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ChallengeValidateResult {
    pub status: ChallengeValidateStatus,
    pub kind: Option<i32>,
    pub target: Option<String>,
    pub subject_user_uuid: Option<Uuid>,
}

impl ChallengeValidateResult {
    pub fn success(&self) -> bool {
        self.status == ChallengeValidateStatus::Success
    }
}

/// Порт `IVerificationChallengeService` — Auth и др. вызывают только через contracts.
pub trait VerificationChallengePort: Send + Sync {
    fn begin(
        &self,
        kind: i32,
        target: &str,
        subject_user_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<ChallengeBeginResult, String>>;

    fn validate(
        &self,
        token: Uuid,
        code_plain: &str,
    ) -> BoxFuture<'_, Result<ChallengeValidateResult, String>>;

    fn cancel(&self, token: Uuid) -> BoxFuture<'_, Result<(), String>>;
}
