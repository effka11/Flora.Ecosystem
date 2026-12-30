//! Fresh account-recovery session gate for the `locked` epoch paths (§3.7, D41).
//!
//! Messaging calls only `flora_auth_contracts::AccountRecoverySessionVerifier`;
//! Auth owns the session and its store. The gate runs **before** the account
//! FSM branch and before any write:
//!
//! - valid session of this user → proceed;
//! - unknown/foreign (`Invalid`) or expired (`Expired`) → `403`
//!   `messaging.e2e.epochs.step_up_required` (a fresh Auth-issued recovery proof
//!   is required; §16 has a single code for "come back with a fresh proof");
//! - verifier missing or store unreachable (`Unavailable`) → `503`, fail-closed.

use std::sync::Arc;

use flora_auth_contracts::{AccountRecoverySessionError, AccountRecoverySessionVerifier};
use flora_messaging_contracts::FscpV2ErrorCode;
use uuid::Uuid;

use crate::application::fscp_v2::error::FscpV2LifecycleReject;

/// Gate for `accountRecoverySessionId` on the `locked` `POST epochs` branch.
pub struct RecoverySessionGate {
    verifier: Option<Arc<dyn AccountRecoverySessionVerifier>>,
}

impl RecoverySessionGate {
    /// `None` — the Auth port is not configured; the gate stays fail-closed (503).
    #[must_use]
    pub fn new(verifier: Option<Arc<dyn AccountRecoverySessionVerifier>>) -> Self {
        Self { verifier }
    }

    /// `Ok(())` — Auth confirmed a fresh recovery of this user.
    ///
    /// # Errors
    ///
    /// `403 epochs.step_up_required` for an `Invalid`/`Expired`/foreign session and
    /// `503` for a missing port or an unreachable store.
    pub async fn require(
        &self,
        user_uuid: Uuid,
        session_id: Uuid,
    ) -> Result<(), FscpV2LifecycleReject> {
        let Some(verifier) = self.verifier.as_ref() else {
            return Err(FscpV2LifecycleReject::Unavailable(
                "account recovery session verifier is not configured".into(),
            ));
        };
        match verifier
            .verify_account_recovery_session(user_uuid, session_id)
            .await
        {
            Ok(verified) if verified.user_uuid == user_uuid => Ok(()),
            Ok(_) => Err(FscpV2LifecycleReject::Code(
                FscpV2ErrorCode::EpochsStepUpRequired,
            )),
            Err(AccountRecoverySessionError::Invalid | AccountRecoverySessionError::Expired) => {
                Err(FscpV2LifecycleReject::Code(
                    FscpV2ErrorCode::EpochsStepUpRequired,
                ))
            }
            Err(AccountRecoverySessionError::Unavailable) => {
                Err(FscpV2LifecycleReject::Unavailable(
                    "account recovery session store is unavailable".into(),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flora_auth_contracts::{BoxFuture, VerifiedAccountRecoverySession};

    struct StubVerifier {
        result: Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>,
    }

    impl AccountRecoverySessionVerifier for StubVerifier {
        fn verify_account_recovery_session<'a>(
            &'a self,
            _user_uuid: Uuid,
            _session_id: Uuid,
        ) -> BoxFuture<'a, Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>>
        {
            let result = self.result;
            Box::pin(async move { result })
        }
    }

    fn user() -> Uuid {
        Uuid::from_u128(11)
    }

    fn gate(
        result: Result<VerifiedAccountRecoverySession, AccountRecoverySessionError>,
    ) -> RecoverySessionGate {
        RecoverySessionGate::new(Some(Arc::new(StubVerifier { result })))
    }

    #[tokio::test]
    async fn a_valid_session_of_this_user_passes() {
        let gate = gate(Ok(VerifiedAccountRecoverySession { user_uuid: user() }));
        assert_eq!(gate.require(user(), Uuid::from_u128(21)).await, Ok(()));
    }

    #[tokio::test]
    async fn unknown_expired_or_foreign_sessions_are_forbidden() {
        for error in [
            AccountRecoverySessionError::Invalid,
            AccountRecoverySessionError::Expired,
        ] {
            assert_eq!(
                gate(Err(error))
                    .require(user(), Uuid::from_u128(21))
                    .await
                    .map_err(|reject| reject.code()),
                Err(Some(FscpV2ErrorCode::EpochsStepUpRequired)),
                "{error:?}"
            );
        }
        // A verifier that resolves another account is a contract violation and
        // must not pass this user's rotation.
        assert_eq!(
            gate(Ok(VerifiedAccountRecoverySession {
                user_uuid: Uuid::from_u128(12),
            }))
            .require(user(), Uuid::from_u128(21))
            .await
            .map_err(|reject| reject.code()),
            Err(Some(FscpV2ErrorCode::EpochsStepUpRequired))
        );
    }

    #[tokio::test]
    async fn an_unconfigured_or_unavailable_verifier_is_service_unavailable() {
        assert_eq!(
            RecoverySessionGate::new(None)
                .require(user(), Uuid::from_u128(21))
                .await
                .map_err(|reject| reject.status()),
            Err(503)
        );
        assert_eq!(
            gate(Err(AccountRecoverySessionError::Unavailable))
                .require(user(), Uuid::from_u128(21))
                .await
                .map_err(|reject| reject.status()),
            Err(503)
        );
    }
}
