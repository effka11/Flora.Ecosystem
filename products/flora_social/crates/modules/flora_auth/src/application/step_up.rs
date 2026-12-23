//! Fresh re-authentication that issues the opaque `stepUpToken` (D29).
//!
//! The token format and the secret stay inside Auth; Messaging consumes the
//! token only through `flora_auth_contracts::StepUpTokenVerifier`. Issuance
//! repeats the login credential checks (password only while two-factor
//! authentication is disabled) without touching sessions or the
//! login-failure counter: a step-up proves freshness, it does not create a
//! session.

use std::sync::Arc;

use flora_auth_contracts::BoxFuture;
use flora_auth_contracts::StepUpTokenError;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::infrastructure::password::verify_password;
use crate::infrastructure::repo::{AuthRepo, SecurityAccountRow};
use crate::infrastructure::step_up::{HmacStepUpTokenVerifier, STEP_UP_TOKEN_TTL_SECONDS};

/// Credential snapshot needed to prove a fresh re-authentication.
///
/// The port keeps [`StepUpService`] independent of the database handle; the
/// production implementation is [`AuthRepo`].
pub trait StepUpCredentialSource: Send + Sync {
    fn security_account(
        &self,
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<SecurityAccountRow>, String>>;
}

impl StepUpCredentialSource for AuthRepo {
    fn security_account(
        &self,
        user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<SecurityAccountRow>, String>> {
        Box::pin(async move {
            self.get_security_account(user_uuid)
                .await
                .map_err(|error| error.to_string())
        })
    }
}

/// Issuance failure. `Internal` carries diagnostics only — never the password,
/// the TOTP code or a token.
#[derive(Debug)]
pub enum StepUpError {
    InvalidRequest,
    InvalidCredentials,
    TwoFactorRequired,
    InvalidTwoFactorCode,
    Unavailable,
    Internal(String),
}

/// A freshly issued opaque token and its remaining freshness window.
pub struct IssuedStepUp {
    pub token: String,
    pub expires_in_seconds: i64,
}

pub struct StepUpService {
    credentials: Arc<dyn StepUpCredentialSource>,
    issuer: Arc<HmacStepUpTokenVerifier>,
}

impl StepUpService {
    pub fn new(
        credentials: Arc<dyn StepUpCredentialSource>,
        issuer: Arc<HmacStepUpTokenVerifier>,
    ) -> Self {
        Self {
            credentials,
            issuer,
        }
    }

    /// Verify the password, then issue a token. Two-factor authentication is
    /// disabled until the feature is reworked, so a stored 2FA flag is ignored.
    pub async fn issue(
        &self,
        user_uuid: Uuid,
        password: &str,
    ) -> Result<IssuedStepUp, StepUpError> {
        if password.trim().is_empty() {
            return Err(StepUpError::InvalidRequest);
        }

        let account = self
            .credentials
            .security_account(user_uuid)
            .await
            .map_err(StepUpError::Internal)?
            .ok_or(StepUpError::InvalidCredentials)?;

        let password_owned = password.to_string();
        let password_hash = account.password_hash.clone();
        let password_ok =
            tokio::task::spawn_blocking(move || verify_password(&password_owned, &password_hash))
                .await
                .map_err(|error| StepUpError::Internal(error.to_string()))?;
        if !password_ok {
            return Err(StepUpError::InvalidCredentials);
        }

        let token = self
            .issuer
            .issue(user_uuid, OffsetDateTime::now_utc())
            .map_err(|error| match error {
                StepUpTokenError::Unavailable => StepUpError::Unavailable,
                other => StepUpError::Internal(format!("step-up token issuance failed: {other:?}")),
            })?;

        Ok(IssuedStepUp {
            token,
            expires_in_seconds: STEP_UP_TOKEN_TTL_SECONDS,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use flora_auth_contracts::StepUpTokenVerifier;

    use super::*;
    use crate::infrastructure::password::hash_password;

    const PASSWORD: &str = "correct-horse-battery-staple";
    const SECRET: &str = "step-up-issuance-test-secret";

    fn user() -> Uuid {
        Uuid::from_u128(0x5e9)
    }

    fn other_user() -> Uuid {
        Uuid::from_u128(0xaaa)
    }

    /// Argon2 hashing is intentionally expensive; the whole test module shares
    /// one hash.
    fn password_hash() -> &'static str {
        static HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        HASH.get_or_init(|| hash_password(PASSWORD))
    }

    fn account() -> SecurityAccountRow {
        SecurityAccountRow {
            password_hash: password_hash().to_string(),
            email: Some("user@example.com".into()),
            username: "user".into(),
            phone: "+10000000000".into(),
            phone_verified: true,
            two_factor_enabled: false,
            two_factor_secret: None,
        }
    }

    struct FakeCredentials {
        row: Option<SecurityAccountRow>,
    }

    impl StepUpCredentialSource for FakeCredentials {
        fn security_account(
            &self,
            _user_uuid: Uuid,
        ) -> BoxFuture<'_, Result<Option<SecurityAccountRow>, String>> {
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    fn service(row: Option<SecurityAccountRow>) -> StepUpService {
        StepUpService::new(
            Arc::new(FakeCredentials { row }),
            Arc::new(HmacStepUpTokenVerifier::new(SECRET).expect("step-up secret")),
        )
    }

    async fn issue_error(service: &StepUpService, password: &str) -> StepUpError {
        match service.issue(user(), password).await {
            Ok(_) => panic!("expected step-up issuance to fail"),
            Err(error) => error,
        }
    }

    #[tokio::test]
    async fn issues_a_fresh_token_without_two_factor() {
        let service = service(Some(account()));
        let issued = service.issue(user(), PASSWORD).await.expect("issue");

        assert!(issued.token.starts_with("fs2s1."));
        assert_eq!(issued.expires_in_seconds, STEP_UP_TOKEN_TTL_SECONDS);
        assert_eq!(issued.expires_in_seconds, 300);

        // The same verifier Messaging consumes accepts the token for its user
        // and rejects it for another one.
        let verifier = HmacStepUpTokenVerifier::new(SECRET).expect("verifier");
        assert!(
            verifier
                .verify_step_up_token(user(), &issued.token)
                .await
                .is_ok()
        );
        assert_eq!(
            verifier
                .verify_step_up_token(other_user(), &issued.token)
                .await,
            Err(StepUpTokenError::UserMismatch)
        );
    }

    #[tokio::test]
    async fn stored_two_factor_flag_does_not_gate_issuance() {
        let service = service(Some(SecurityAccountRow {
            two_factor_enabled: true,
            two_factor_secret: Some("sealed-secret".into()),
            ..account()
        }));
        let issued = service.issue(user(), PASSWORD).await.expect("issue");

        assert!(issued.token.starts_with("fs2s1."));
    }

    #[tokio::test]
    async fn empty_password_is_rejected_before_credentials_are_loaded() {
        let service = service(None);
        let error = issue_error(&service, "   ").await;
        assert!(matches!(error, StepUpError::InvalidRequest));
    }

    #[tokio::test]
    async fn missing_account_is_invalid_credentials() {
        let service = service(None);
        let error = issue_error(&service, PASSWORD).await;
        assert!(matches!(error, StepUpError::InvalidCredentials));
    }

    #[tokio::test]
    async fn wrong_password_is_invalid_credentials() {
        let service = service(Some(account()));
        let error = issue_error(&service, "not-the-password").await;
        assert!(matches!(error, StepUpError::InvalidCredentials));
    }
}
