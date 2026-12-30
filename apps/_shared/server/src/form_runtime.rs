//! Shell form flow: single-use tokens, idempotency and the anonymous rate limit
//! (`form_token_contract_draft.md` §3, P0-D11).
//!
//! [`FormRuntime`] binds a [`ReplayStore`] to the submission gate and the
//! anonymous limiter so a route handler runs the recorded order once:
//! idempotency lookup → atomic consume → execute → completed result. The store
//! is a port: the in-memory adapter is single-node/dev, Redis is the shared
//! deployment store.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;

use crate::form_rate_limit::{
    FormRateDecision, FormRateLimitConfig, FormRateLimitConfigError, FormRateLimiter,
};
use crate::form_token::{
    FormAdmission, FormGateError, FormSubmissionGate, FormSubmissionHandle, VerifiedFormToken,
};
use crate::replay_store::{ReplayStore, ReplayStoreError};

/// Boxed form-flow future.
pub type FormFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Object-safe form flow used by [`crate::ShellState`].
pub trait FormFlowPort: Send + Sync {
    /// Idempotency lookup + atomic consume.
    fn begin<'a>(
        &'a self,
        token: &'a VerifiedFormToken,
        now: i64,
    ) -> FormFuture<'a, Result<FormAdmission, FormGateError>>;

    /// Stores the completed status/digest for the replay window.
    fn complete<'a>(
        &'a self,
        handle: &'a FormSubmissionHandle,
        status: u16,
        digest: &'a str,
        now: i64,
    ) -> FormFuture<'a, Result<(), FormGateError>>;

    /// Counts one anonymous attempt for `ip` + `route`.
    fn check_rate<'a>(
        &'a self,
        ip: IpAddr,
        route: &'a str,
        now: i64,
    ) -> FormFuture<'a, FormRateDecision>;
}

/// Submission gate + anonymous limiter over one replay store.
pub struct FormRuntime<S: ReplayStore> {
    store: Arc<S>,
    gate: FormSubmissionGate<S>,
    limiter: FormRateLimiter<S>,
}

impl<S: ReplayStore> FormRuntime<S> {
    /// Wires the gate and the limiter to one store.
    ///
    /// # Errors
    ///
    /// Returns [`FormRateLimitConfigError`] for a zero limit.
    pub fn new(
        store: Arc<S>,
        config: FormRateLimitConfig,
    ) -> Result<Self, FormRateLimitConfigError> {
        let gate = FormSubmissionGate::new(Arc::clone(&store));
        let limiter = FormRateLimiter::new(Arc::clone(&store), config)?;
        Ok(Self {
            store,
            gate,
            limiter,
        })
    }

    /// Underlying store (tests/inspection).
    #[must_use]
    pub fn store(&self) -> &Arc<S> {
        &self.store
    }
}

impl<S: ReplayStore + 'static> FormFlowPort for FormRuntime<S> {
    fn begin<'a>(
        &'a self,
        token: &'a VerifiedFormToken,
        now: i64,
    ) -> FormFuture<'a, Result<FormAdmission, FormGateError>> {
        Box::pin(self.gate.begin(token, now))
    }

    fn complete<'a>(
        &'a self,
        handle: &'a FormSubmissionHandle,
        status: u16,
        digest: &'a str,
        now: i64,
    ) -> FormFuture<'a, Result<(), FormGateError>> {
        Box::pin(self.gate.complete(handle, status, digest, now))
    }

    fn check_rate<'a>(
        &'a self,
        ip: IpAddr,
        route: &'a str,
        now: i64,
    ) -> FormFuture<'a, FormRateDecision> {
        Box::pin(self.limiter.check(ip, route, now))
    }
}

impl<S: ReplayStore> std::fmt::Debug for FormRuntime<S> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FormRuntime")
            .field("limiter", &self.limiter)
            .finish_non_exhaustive()
    }
}

/// Builds a single-node runtime over the in-memory store.
///
/// # Errors
///
/// Returns [`FormRateLimitConfigError`] for a zero limit.
pub fn memory_form_runtime(
    config: FormRateLimitConfig,
) -> Result<Arc<dyn FormFlowPort>, FormRateLimitConfigError> {
    let store = Arc::new(crate::replay_store::InMemoryReplayStore::new());
    Ok(Arc::new(FormRuntime::new(store, config)?))
}

/// Connects to Redis and builds the shared runtime.
///
/// # Errors
///
/// Returns [`ReplayStoreError`] when Redis is unreachable and
/// [`FormRateLimitConfigError`] for a zero limit.
pub async fn redis_form_runtime(
    url: &str,
    config: FormRateLimitConfig,
) -> Result<Arc<dyn FormFlowPort>, RedisFormRuntimeError> {
    let store = Arc::new(crate::replay_store::RedisReplayStore::connect(url).await?);
    Ok(Arc::new(FormRuntime::new(store, config)?))
}

/// Redis runtime build failure.
#[derive(Debug, thiserror::Error)]
pub enum RedisFormRuntimeError {
    /// The replay store could not be built.
    #[error(transparent)]
    Store(#[from] ReplayStoreError),
    /// The limiter configuration is invalid.
    #[error(transparent)]
    Limit(#[from] FormRateLimitConfigError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form_token::{FormTokenBinding, FormTokenRequest, issue_form_token};
    use crate::token_ring::KeyRing;
    use ed25519_dalek::SigningKey;

    fn ring() -> KeyRing {
        KeyRing::new("form-kid", SigningKey::from_bytes(&[3_u8; 32])).expect("ring")
    }

    fn token(now: i64) -> VerifiedFormToken {
        let binding = FormTokenBinding {
            form_id: "login".to_string(),
            route_scope: "login".to_string(),
            origin: "https://social.flora-s.net".to_string(),
            session_id: None,
            account_id: None,
        };
        let (value, _) = issue_form_token(
            &ring(),
            &FormTokenRequest {
                binding: binding.clone(),
                ttl_seconds: 1800,
            },
            now,
        )
        .expect("issue");
        crate::form_token::verify_form_token(&ring(), &value, now + 4, &binding).expect("verify")
    }

    fn runtime() -> FormRuntime<crate::replay_store::InMemoryReplayStore> {
        FormRuntime::new(
            Arc::new(crate::replay_store::InMemoryReplayStore::new()),
            FormRateLimitConfig {
                per_minute: 10,
                per_day: 100,
            },
        )
        .expect("runtime")
    }

    #[tokio::test]
    async fn one_token_executes_once_and_replays_the_result_window() {
        let runtime = runtime();
        let now = 1_000;
        let token = token(now);
        let admission = runtime.begin(&token, now + 4).await.expect("begin");
        let FormAdmission::Proceed(handle) = admission else {
            panic!("expected proceed, got {admission:?}");
        };
        assert!(matches!(
            runtime.begin(&token, now + 4).await.expect("second"),
            FormAdmission::InFlight { .. }
        ));
        runtime
            .complete(&handle, 303, "digest", now + 4)
            .await
            .expect("complete");
        assert!(matches!(
            runtime.begin(&token, now + 4).await.expect("cached"),
            FormAdmission::Cached(_)
        ));
    }

    #[tokio::test]
    async fn the_anonymous_limit_counts_per_ip_and_route() {
        let runtime = runtime();
        let ip: IpAddr = "203.0.113.7".parse().expect("ip");
        for _ in 0..10 {
            assert_eq!(
                runtime.check_rate(ip, "login", 1_000).await,
                FormRateDecision::Allow
            );
        }
        assert!(matches!(
            runtime.check_rate(ip, "login", 1_000).await,
            FormRateDecision::Limited { .. }
        ));
        assert_eq!(
            runtime.check_rate(ip, "rules", 1_000).await,
            FormRateDecision::Allow
        );
    }
}
