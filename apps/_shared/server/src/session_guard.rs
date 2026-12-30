#![forbid(unsafe_code)]
//! Authenticated session resolution for shell-owned routes (P6-1).
//!
//! The browser holds one opaque `__Host-` cookie; this module turns it into an
//! access token for `flora-api` and owns the only refresh path:
//!
//! 1. a live access token with more than [`ACCESS_TOKEN_REFRESH_SKEW_SECONDS`]
//!    left is used as is (no upstream call);
//! 2. an expired or missing access token is rotated with the refresh token the
//!    shell keeps server-side; the rotated pair replaces the old one only when
//!    the old refresh token is still current (compare-and-swap in the store), so
//!    two concurrent requests cannot install the same family twice;
//! 3. `400/401/403` from the refresh endpoint removes the session — the browser
//!    is signed out, including when the token family was revoked;
//! 4. upstream unavailability or a contract violation keeps the session and
//!    answers `Unavailable`: the route fails closed without inventing data.
//!
//! There is no second token store and no browser-side refresh: the cookie never
//! carries token material, and a Redis-backed [`SessionStore`] can replace the
//! in-memory registry without changing this contract.
//!
//! Concurrent resolves are safe by construction: the store's compare-and-swap
//! admits exactly one winner, and `flora-api`'s replay-safe refresh protocol
//! answers a duplicate within its grace window with the same pair instead of
//! revoking the family. No per-session lock is needed.

use std::sync::Arc;

use flora_client_api_contracts::RefreshRequest;

use crate::auth_upstream::{AuthUpstream, RefreshOutcome};
use crate::epoch_check::{SessionStore, ShellState};
use crate::service_jwt::unix_now;
use crate::sessions::SessionTokens;

/// Access tokens are refreshed this many seconds before their advertised
/// expiry, so a request that lands on a slow upstream does not present an
/// already-expired token.
pub const ACCESS_TOKEN_REFRESH_SKEW_SECONDS: i64 = 30;

/// Result of resolving a session id into an access token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessTokenOutcome {
    /// A usable access token.
    Token(String),
    /// No live session, or the refresh token was rejected: cookie must be
    /// cleared and the browser sent to `/login`.
    Unauthenticated,
    /// The session exists but its token cannot be produced right now; the
    /// route fails closed (`503`) and keeps the session for a retry.
    Unavailable,
}

/// Whether a live session record exists (the signed-in check for pages).
#[must_use]
pub fn session_is_live(state: &ShellState, session_id: &str) -> bool {
    state.sessions.tokens(session_id).is_some()
}

/// Session store plus auth upstream: everything [`access_token`] needs.
///
/// Long-lived tasks (the SSE upstream subscription) outlive one request, so they
/// hold this pair instead of the whole shell state.
#[derive(Clone)]
pub struct TokenResolver {
    sessions: Arc<dyn SessionStore>,
    auth: Option<Arc<dyn AuthUpstream>>,
}

impl TokenResolver {
    /// Resolver over explicit ports.
    #[must_use]
    pub fn new(sessions: Arc<dyn SessionStore>, auth: Option<Arc<dyn AuthUpstream>>) -> Self {
        Self { sessions, auth }
    }

    /// Resolver over the ports of a live shell.
    #[must_use]
    pub fn from_state(state: &ShellState) -> Self {
        Self {
            sessions: Arc::clone(&state.sessions),
            auth: state.auth.clone(),
        }
    }

    /// Resolves a session into an access token, refreshing it when needed.
    pub async fn access_token(&self, session_id: &str) -> AccessTokenOutcome {
        let Some(tokens) = self.sessions.tokens(session_id) else {
            return AccessTokenOutcome::Unauthenticated;
        };
        let now = unix_now();
        if usable(&tokens, now) {
            return AccessTokenOutcome::Token(tokens.access_token);
        }
        if tokens.refresh_token.is_empty() {
            return AccessTokenOutcome::Unauthenticated;
        }
        let Some(auth) = &self.auth else {
            return AccessTokenOutcome::Unavailable;
        };

        let request = RefreshRequest {
            refresh_token: Some(tokens.refresh_token.clone()),
        };
        let client_key = session_rate_key(session_id);
        match auth.refresh_scoped(&request, &client_key).await {
            Ok(RefreshOutcome::Success(response)) => {
                let Some(expires_at) = parse_expires_at(&response.expires_at) else {
                    // A closed-contract pair without a usable expiry cannot be
                    // stored: the next request would present an unknown-lifetime
                    // token. Keep the session and fail closed.
                    return AccessTokenOutcome::Unavailable;
                };
                let rotated = SessionTokens {
                    access_token: response.access_token,
                    refresh_token: response.refresh_token,
                    expires_at,
                };
                if self.sessions.rotate_if_current(
                    session_id,
                    &tokens.refresh_token,
                    rotated.clone(),
                ) {
                    return AccessTokenOutcome::Token(rotated.access_token);
                }
                // Another request rotated first. Its pair is often younger than
                // this response; use it instead of overwriting it.
                self.current_token_or_signed_out(session_id, &tokens.refresh_token)
            }
            Ok(RefreshOutcome::Rejected) => {
                // A concurrent rotation may have won the race; the rejection then
                // belongs to the stale token, not to this session.
                if self
                    .sessions
                    .tokens(session_id)
                    .is_some_and(|current| current.refresh_token != tokens.refresh_token)
                {
                    return self.current_token_or_signed_out(session_id, &tokens.refresh_token);
                }
                self.sessions.remove_session(session_id);
                AccessTokenOutcome::Unauthenticated
            }
            Ok(RefreshOutcome::Unavailable) | Err(_) => AccessTokenOutcome::Unavailable,
        }
    }

    /// Current access token after a lost rotation race; the caller's refresh
    /// token is stale, so only a different fresh stored pair proves a winner.
    fn current_token_or_signed_out(
        &self,
        session_id: &str,
        used_refresh: &str,
    ) -> AccessTokenOutcome {
        match self.sessions.tokens(session_id) {
            Some(current)
                if current.refresh_token != used_refresh && !current.access_token.is_empty() =>
            {
                AccessTokenOutcome::Token(current.access_token)
            }
            _ => AccessTokenOutcome::Unauthenticated,
        }
    }
}

/// Resolves a session into an access token, refreshing it when needed.
pub async fn access_token(state: &ShellState, session_id: &str) -> AccessTokenOutcome {
    TokenResolver::from_state(state)
        .access_token(session_id)
        .await
}

/// Stable rate-limit key for the background refresh of a shell session.
///
/// It is not PII: a truncated SHA-256 of the opaque session id, so each
/// session gets its own `flora-api` anonymous-refresh bucket instead of one
/// shared `anon` bucket across every viewer of the shell.
fn session_rate_key(session_id: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(session_id.as_bytes());
    format!("session:{}", data_encoding::HEXLOWER.encode(&digest[..8]))
}

/// Parses the generated `LoginResponse.expiresAt` (RFC 3339, UTC).
#[must_use]
pub fn parse_expires_at(raw: &str) -> Option<i64> {
    time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|value| value.unix_timestamp())
}

fn usable(tokens: &SessionTokens, now: i64) -> bool {
    !tokens.access_token.is_empty()
        && tokens.expires_at > 0
        && tokens.expires_at > now.saturating_add(ACCESS_TOKEN_REFRESH_SKEW_SECONDS)
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::auth_upstream::{AuthUpstream, AuthUpstreamError, LoginOutcome};
    use crate::epoch_check::{BoxFuture, ReqwestEpochUpstream, SessionStore};
    use crate::policy::ShellPolicy;
    use crate::sessions::MemorySessions;
    use crate::upstream_context::UpstreamKeyRing;

    struct StubAuth {
        outcome: RefreshOutcome,
        calls: Mutex<u32>,
    }

    impl StubAuth {
        fn new(outcome: RefreshOutcome) -> Arc<Self> {
            Arc::new(Self {
                outcome,
                calls: Mutex::new(0),
            })
        }

        fn calls(&self) -> u32 {
            *self.calls.lock().expect("calls")
        }
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a flora_client_api_contracts::LoginRequest,
        ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a RefreshRequest,
        ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
            *self.calls.lock().expect("calls") += 1;
            let outcome = self.outcome.clone();
            Box::pin(async move { Ok(outcome) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn rotated(access: &str, refresh: &str, in_seconds: i64) -> RefreshOutcome {
        let expires_at = time::OffsetDateTime::from_unix_timestamp(unix_now() + in_seconds)
            .expect("timestamp")
            .format(&time::format_description::well_known::Rfc3339)
            .expect("format");
        RefreshOutcome::Success(flora_client_api_contracts::LoginResponse {
            access_token: access.to_string(),
            refresh_token: refresh.to_string(),
            expires_at,
            token_type: "Bearer".to_string(),
            requires_profile_completion: false,
        })
    }

    fn shell(sessions: Arc<dyn SessionStore>, auth: Option<Arc<StubAuth>>) -> ShellState {
        let keys = Arc::new(
            UpstreamKeyRing::new("guard-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let state = ShellState::new(ShellPolicy::social(), sessions, upstream, keys);
        match auth {
            Some(auth) => state.with_auth(auth),
            None => state,
        }
    }

    fn sessions_with(tokens: SessionTokens) -> (Arc<MemorySessions>, String) {
        let sessions = Arc::new(MemorySessions::new());
        let id = sessions.insert_new(tokens);
        (sessions, id)
    }

    fn expired_pair() -> SessionTokens {
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: unix_now() - 1,
        }
    }

    fn live_pair(access: &str, refresh: &str) -> SessionTokens {
        SessionTokens {
            access_token: access.to_string(),
            refresh_token: refresh.to_string(),
            expires_at: unix_now() + 600,
        }
    }

    #[test]
    fn expiry_parser_accepts_rfc3339_only() {
        assert_eq!(parse_expires_at("1970-01-01T00:01:40Z"), Some(100));
        assert_eq!(parse_expires_at("1970-01-01T00:01:40+00:00"), Some(100));
        assert_eq!(parse_expires_at("1970-01-01T01:01:40+01:00"), Some(100));
        for invalid in ["", "100", "yesterday", "2026-13-40T99:00:00Z"] {
            assert_eq!(parse_expires_at(invalid), None, "{invalid:?}");
        }
    }

    #[tokio::test]
    async fn a_fresh_access_token_is_used_without_refreshing() {
        let (sessions, id) = sessions_with(live_pair("access-1", "refresh-1"));
        let auth = StubAuth::new(rotated("access-2", "refresh-2", 600));
        let state = shell(sessions, Some(auth.clone()));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Token("access-1".to_string())
        );
        assert_eq!(auth.calls(), 0);
        assert!(session_is_live(&state, &id));
    }

    #[tokio::test]
    async fn an_expiring_token_is_rotated_and_the_store_is_replaced() {
        let (sessions, id) = sessions_with(SessionTokens {
            expires_at: unix_now() + 5,
            ..expired_pair()
        });
        let auth = StubAuth::new(rotated("access-2", "refresh-2", 600));
        let state = shell(sessions.clone(), Some(auth.clone()));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Token("access-2".to_string())
        );
        assert_eq!(auth.calls(), 1);
        let stored = sessions.tokens(&id).expect("rotated session");
        assert_eq!(stored.access_token, "access-2");
        assert_eq!(stored.refresh_token, "refresh-2");
        assert!(stored.expires_at > unix_now());
    }

    #[tokio::test]
    async fn a_rejected_refresh_signs_the_session_out() {
        let (sessions, id) = sessions_with(expired_pair());
        let auth = StubAuth::new(RefreshOutcome::Rejected);
        let state = shell(sessions.clone(), Some(auth));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Unauthenticated
        );
        assert!(sessions.tokens(&id).is_none());
        assert!(!session_is_live(&state, &id));
        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Unauthenticated
        );
    }

    #[tokio::test]
    async fn an_unavailable_upstream_keeps_the_session_for_a_retry() {
        let (sessions, id) = sessions_with(expired_pair());
        let auth = StubAuth::new(RefreshOutcome::Unavailable);
        let state = shell(sessions.clone(), Some(auth));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Unavailable
        );
        assert!(sessions.tokens(&id).is_some());
    }

    #[tokio::test]
    async fn a_pair_without_a_usable_expiry_is_not_stored() {
        let (sessions, id) = sessions_with(expired_pair());
        let auth = StubAuth::new(RefreshOutcome::Success(
            flora_client_api_contracts::LoginResponse {
                access_token: "access-2".to_string(),
                refresh_token: "refresh-2".to_string(),
                expires_at: "not a date".to_string(),
                token_type: "Bearer".to_string(),
                requires_profile_completion: false,
            },
        ));
        let state = shell(sessions.clone(), Some(auth));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Unavailable
        );
        assert_eq!(
            sessions.tokens(&id).map(|tokens| tokens.access_token),
            Some("access-1".to_string())
        );
    }

    #[tokio::test]
    async fn a_seeded_session_without_refresh_is_usable_until_its_expiry() {
        let (sessions, id) = sessions_with(SessionTokens {
            access_token: "dev-access".to_string(),
            refresh_token: String::new(),
            expires_at: unix_now() + 600,
        });
        let auth = StubAuth::new(RefreshOutcome::Rejected);
        let state = shell(sessions, Some(auth.clone()));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Token("dev-access".to_string())
        );
        assert_eq!(auth.calls(), 0);
    }

    #[tokio::test]
    async fn a_session_without_refresh_material_is_not_guessed() {
        let (sessions, id) = sessions_with(SessionTokens {
            access_token: String::new(),
            refresh_token: String::new(),
            expires_at: 0,
        });
        let auth = StubAuth::new(rotated("access-2", "refresh-2", 600));
        let state = shell(sessions, Some(auth.clone()));

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Unauthenticated
        );
        assert_eq!(auth.calls(), 0);
        assert_eq!(
            access_token(&state, "missing").await,
            AccessTokenOutcome::Unauthenticated
        );
    }

    #[tokio::test]
    async fn a_shell_without_an_auth_upstream_fails_closed() {
        let (sessions, id) = sessions_with(expired_pair());
        let state = shell(sessions, None);

        assert_eq!(
            access_token(&state, &id).await,
            AccessTokenOutcome::Unavailable
        );
    }

    /// Store that loses the CAS: another writer installs its pair during the
    /// compare-and-swap, exactly like two concurrent requests.
    struct LoserStore {
        current: Mutex<SessionTokens>,
        removed: Mutex<bool>,
    }

    impl SessionStore for LoserStore {
        fn tokens(&self, _session_id: &str) -> Option<SessionTokens> {
            Some(self.current.lock().expect("current").clone())
        }

        fn rotate_if_current(
            &self,
            _session_id: &str,
            _current_refresh: &str,
            _tokens: SessionTokens,
        ) -> bool {
            *self.current.lock().expect("current") = live_pair("access-winner", "refresh-winner");
            false
        }

        fn remove_session(&self, _session_id: &str) -> bool {
            *self.removed.lock().expect("removed") = true;
            false
        }
    }

    #[tokio::test]
    async fn a_lost_rotation_race_uses_the_winning_pair() {
        let store = Arc::new(LoserStore {
            current: Mutex::new(expired_pair()),
            removed: Mutex::new(false),
        });
        let auth = StubAuth::new(rotated("access-2", "refresh-2", 600));
        let state = shell(store.clone(), Some(auth));

        assert_eq!(
            access_token(&state, "session-1").await,
            AccessTokenOutcome::Token("access-winner".to_string())
        );
        assert!(!*store.removed.lock().expect("removed"));
    }

    /// Store whose pair changes between the guard's first read and the
    /// rejected-refresh re-read: the stale rejection must not sign out the
    /// session that another request rotated.
    struct RotatedDuringRefreshStore {
        reads: Mutex<u32>,
        removed: Mutex<bool>,
    }

    impl SessionStore for RotatedDuringRefreshStore {
        fn tokens(&self, _session_id: &str) -> Option<SessionTokens> {
            let mut reads = self.reads.lock().expect("reads");
            *reads += 1;
            if *reads == 1 {
                Some(expired_pair())
            } else {
                Some(live_pair("access-winner", "refresh-winner"))
            }
        }

        fn rotate_if_current(
            &self,
            _session_id: &str,
            _current_refresh: &str,
            _tokens: SessionTokens,
        ) -> bool {
            false
        }

        fn remove_session(&self, _session_id: &str) -> bool {
            *self.removed.lock().expect("removed") = true;
            false
        }
    }

    #[tokio::test]
    async fn a_stale_refresh_rejection_does_not_kill_a_rotated_session() {
        let store = Arc::new(RotatedDuringRefreshStore {
            reads: Mutex::new(0),
            removed: Mutex::new(false),
        });
        let auth = StubAuth::new(RefreshOutcome::Rejected);
        let state = shell(store.clone(), Some(auth));

        assert_eq!(
            access_token(&state, "session-1").await,
            AccessTokenOutcome::Token("access-winner".to_string())
        );
        assert!(!*store.removed.lock().expect("removed"));
    }
}
