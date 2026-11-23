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

use std::time::Duration;

use flora_client_api_contracts::{
    LoginRequest, LoginResponse, RefreshRequest, TwoFactorChallengeResponse,
};

use crate::epoch_check::BoxFuture;

/// Login path on `flora-api` (anonymous public route).
pub const AUTH_LOGIN_PATH: &str = "/api/auth/login";

/// Refresh path on `flora-api` (anonymous public route; the refresh token is
/// the credential and never leaves the shell).
pub const AUTH_REFRESH_PATH: &str = "/api/auth/refresh";

/// Logout path on `flora-api` (Bearer access token revokes the session).
pub const AUTH_LOGOUT_PATH: &str = "/api/auth/logout";

/// Upstream request timeout.
pub const AUTH_UPSTREAM_TIMEOUT_SECONDS: u64 = 5;

/// Maximum accepted auth response body.
pub const AUTH_UPSTREAM_MAX_BODY_BYTES: usize = 64 * 1024;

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
}

/// `reqwest` auth transport.
#[derive(Debug, Clone)]
pub struct ReqwestAuthUpstream {
    client: reqwest::Client,
    login_url: String,
    refresh_url: String,
    logout_url: String,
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
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(AUTH_UPSTREAM_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| AuthUpstreamError::Client)?;
        Ok(Self {
            client,
            login_url,
            refresh_url,
            logout_url,
            max_body_bytes: AUTH_UPSTREAM_MAX_BODY_BYTES,
        })
    }

    /// Overrides the response body cap (tests).
    #[must_use]
    pub fn with_max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes.max(1);
        self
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
}
