//! Fresh account-recovery session verifier (§3.7, D41).
//!
//! Auth owns the session: the v1 account-recovery flow (email OTP → password
//! reset complete) promotes its one-shot completion grant into this session, so
//! the same token verifies `POST .../epochs` while the account is `locked`.
//! Messaging consumes the port and never reads Auth's storage.
//!
//! The port is fail-closed: a missing row or a foreign `userUuid` is `Invalid`,
//! a past expiry is `Expired`, and a storage error is `Unavailable` (503).

use std::sync::Arc;

use flora_auth_contracts::{
    AccountRecoverySessionError, AccountRecoverySessionVerifier, BoxFuture,
    VerifiedAccountRecoverySession,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::infrastructure::repo::AuthRepo;

/// Classify one stored session. Pure: unit tests pin the boundary.
///
/// # Errors
///
/// [`AccountRecoverySessionError::Expired`] when `expires_at <= now`. `Invalid`
/// and `Unavailable` are decided by the caller from the lookup result.
pub fn classify_account_recovery_session(
    session: (Uuid, OffsetDateTime),
    now: OffsetDateTime,
) -> Result<VerifiedAccountRecoverySession, AccountRecoverySessionError> {
    let (user_uuid, expires_at) = session;
    if expires_at <= now {
        return Err(AccountRecoverySessionError::Expired);
    }
    Ok(VerifiedAccountRecoverySession { user_uuid })
}

/// `AccountRecoverySessionVerifier` over the Auth store.
pub struct PgAccountRecoverySessionVerifier {
    repo: Arc<AuthRepo>,
}

impl PgAccountRecoverySessionVerifier {
    /// Wrap the Auth repository (the only reader of the session store).
    #[must_use]
    pub fn new(repo: Arc<AuthRepo>) -> Self {
        Self { repo }
    }
}

impl core::fmt::Debug for PgAccountRecoverySessionVerifier {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("PgAccountRecoverySessionVerifier")
    }
}

impl AccountRecoverySessionVerifier for PgAccountRecoverySessionVerifier {
    fn verify_account_recovery_session<'a>(
        &'a self,
        user_uuid: Uuid,
        session_id: Uuid,
    ) -> BoxFuture<'a, Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>> {
        Box::pin(async move {
            let stored = self
                .repo
                .get_account_recovery_session(session_id, user_uuid)
                .await
                .map_err(|_| AccountRecoverySessionError::Unavailable)?;
            let Some(expires_at) = stored else {
                return Err(AccountRecoverySessionError::Invalid);
            };
            classify_account_recovery_session((user_uuid, expires_at), OffsetDateTime::now_utc())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn user() -> Uuid {
        Uuid::from_u128(0x1111)
    }

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + seconds).expect("timestamp")
    }

    #[test]
    fn a_live_session_verifies_for_its_user() {
        let verified = classify_account_recovery_session((user(), at(60)), at(0)).expect("valid");
        assert_eq!(verified.user_uuid, user());
        // The boundary is inclusive on expiry: `expires_at == now` is already
        // expired, so a session never outlives its instant.
        assert_eq!(
            classify_account_recovery_session((user(), at(0)), at(0)),
            Err(AccountRecoverySessionError::Expired)
        );
    }

    #[test]
    fn an_expired_session_is_reported_not_accepted() {
        assert_eq!(
            classify_account_recovery_session((user(), at(0)), at(1)),
            Err(AccountRecoverySessionError::Expired)
        );
        assert_eq!(
            classify_account_recovery_session((user(), at(-1)), at(0)),
            Err(AccountRecoverySessionError::Expired)
        );
    }

    #[test]
    fn the_classifier_keeps_the_stored_user() {
        let other = Uuid::from_u128(0x2222);
        let verified = classify_account_recovery_session(
            (other, at(Duration::minutes(15).whole_seconds())),
            at(0),
        )
        .expect("valid");
        assert_eq!(verified.user_uuid, other);
    }
}
