//! Bootstrap step-up gate (D29, feature `fcs2`).
//!
//! Messaging вызывает только `flora_auth_contracts::StepUpTokenVerifier`; Auth
//! выпускает и проверяет opaque `stepUpToken`, секрет Auth в Messaging не
//! попадает. Отсутствие порта — fail-closed: любой bootstrap получит
//! `messaging.e2e.epochs.step_up_required` (403).

use std::sync::Arc;

use flora_auth_contracts::StepUpTokenVerifier;
use flora_messaging_contracts::FscpV2ErrorCode;
use uuid::Uuid;

/// Проверка `stepUpToken` для `POST epochs` (wiring в handler — `FCS2-3a-2b`).
pub struct StepUpGate {
    verifier: Option<Arc<dyn StepUpTokenVerifier>>,
}

impl StepUpGate {
    /// `None` — Auth-порт не сконфигурирован; gate остаётся fail-closed.
    #[must_use]
    pub fn new(verifier: Option<Arc<dyn StepUpTokenVerifier>>) -> Self {
        Self { verifier }
    }

    /// `Ok(())` — свежий step-up этого пользователя подтверждён.
    /// Любой иной исход — `epochs.step_up_required` (§3.5/D29).
    pub async fn require_step_up(
        &self,
        user_uuid: Uuid,
        token: Option<&str>,
    ) -> Result<(), FscpV2ErrorCode> {
        let Some(token) = token.map(str::trim).filter(|token| !token.is_empty()) else {
            return Err(FscpV2ErrorCode::EpochsStepUpRequired);
        };
        let Some(verifier) = self.verifier.as_ref() else {
            return Err(FscpV2ErrorCode::EpochsStepUpRequired);
        };
        match verifier.verify_step_up_token(user_uuid, token).await {
            Ok(verified) if verified.user_uuid == user_uuid => Ok(()),
            _ => Err(FscpV2ErrorCode::EpochsStepUpRequired),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flora_auth_contracts::{BoxFuture, StepUpTokenError, VerifiedStepUpToken};

    struct StubVerifier {
        result: Result<VerifiedStepUpToken, StepUpTokenError>,
    }

    impl StepUpTokenVerifier for StubVerifier {
        fn verify_step_up_token<'a>(
            &'a self,
            _user_uuid: Uuid,
            _token: &'a str,
        ) -> BoxFuture<'a, Result<VerifiedStepUpToken, StepUpTokenError>> {
            let result = self.result;
            Box::pin(async move { result })
        }
    }

    fn user() -> Uuid {
        Uuid::from_u128(11)
    }

    fn gate(result: Result<VerifiedStepUpToken, StepUpTokenError>) -> StepUpGate {
        StepUpGate::new(Some(Arc::new(StubVerifier { result })))
    }

    #[tokio::test]
    async fn missing_or_unconfigured_token_is_step_up_required() {
        let gate = gate(Ok(VerifiedStepUpToken { user_uuid: user() }));
        assert_eq!(
            gate.require_step_up(user(), None).await,
            Err(FscpV2ErrorCode::EpochsStepUpRequired)
        );
        assert_eq!(
            gate.require_step_up(user(), Some("   ")).await,
            Err(FscpV2ErrorCode::EpochsStepUpRequired)
        );
        assert_eq!(
            StepUpGate::new(None)
                .require_step_up(user(), Some("token"))
                .await,
            Err(FscpV2ErrorCode::EpochsStepUpRequired)
        );
    }

    #[tokio::test]
    async fn valid_token_for_the_same_user_passes() {
        let gate = gate(Ok(VerifiedStepUpToken { user_uuid: user() }));
        assert_eq!(gate.require_step_up(user(), Some("token")).await, Ok(()));
    }

    #[tokio::test]
    async fn token_for_another_user_is_step_up_required() {
        let gate = gate(Ok(VerifiedStepUpToken {
            user_uuid: Uuid::from_u128(12),
        }));
        assert_eq!(
            gate.require_step_up(user(), Some("token")).await,
            Err(FscpV2ErrorCode::EpochsStepUpRequired)
        );
    }

    #[tokio::test]
    async fn every_verifier_error_collapses_to_step_up_required() {
        for error in [
            StepUpTokenError::Missing,
            StepUpTokenError::Malformed,
            StepUpTokenError::Expired,
            StepUpTokenError::UserMismatch,
            StepUpTokenError::Unavailable,
        ] {
            let gate = gate(Err(error));
            assert_eq!(
                gate.require_step_up(user(), Some("token")).await,
                Err(FscpV2ErrorCode::EpochsStepUpRequired),
                "{error:?}"
            );
        }
    }
}
