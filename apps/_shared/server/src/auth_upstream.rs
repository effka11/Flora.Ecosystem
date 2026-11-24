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
}

/// `reqwest` auth transport.
#[derive(Debug, Clone)]
pub struct ReqwestAuthUpstream {
    client: reqwest::Client,
    login_url: String,
    refresh_url: String,
    logout_url: String,
    me_url: String,
    two_factor_setup_url: String,
    two_factor_enable_url: String,
    two_factor_url: String,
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
        let two_factor_setup_url = flora_client_http::join_url(base, AUTH_TWO_FACTOR_SETUP_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let two_factor_enable_url = flora_client_http::join_url(base, AUTH_TWO_FACTOR_ENABLE_PATH)
            .map_err(|_| AuthUpstreamError::InvalidUrl)?;
        let two_factor_url = flora_client_http::join_url(base, AUTH_TWO_FACTOR_PATH)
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
            me_url,
            two_factor_setup_url,
            two_factor_enable_url,
            two_factor_url,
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
