#![forbid(unsafe_code)]
//! Tier 1 logout action (P6-1): the shell-owned session teardown.
//!
//! Logout is a same-origin, CSRF-checked `POST`; it is not a page and carries
//! no render state. The local session is always dropped and both `__Host-`
//! cookies are cleared, even when `flora-api` cannot be reached: a browser
//! logout must not be blocked by an unavailable upstream. Upstream revocation
//! is attempted first with the current access token (refreshed when needed) and
//! is best effort — an already-dead upstream session is treated as done.
//!
//! The response is a `303` to `/login`; the idempotent path (no session cookie)
//! still clears cookies so a stale browser cannot keep a dead session id.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use flora_shell::cookies::{clear_csrf_cookie, clear_refresh_cookie, read_cookie};
use flora_shell::csrf;
use flora_shell::headers::is_same_origin_request;
use flora_shell::no_js_form::{FORM_CSRF_FIELD, submitted_field};
use flora_shell::session_guard::{AccessTokenOutcome, access_token};
use flora_shell::{CLEAR_SITE_DATA, ShellState};

/// Same-origin action path.
pub const LOGOUT_ACTION: &str = "/logout";

/// Where a completed logout lands.
pub const LOGOUT_SUCCESS_LOCATION: &str = "/login";

/// `POST /logout`.
pub async fn submit(State(state): State<ShellState>, headers: HeaderMap, body: Bytes) -> Response {
    if !is_same_origin_request(&state.policy, &headers) {
        return forbidden();
    }
    if !logout_csrf(&state, &headers, &body) {
        return forbidden();
    }

    if let Some(session_id) = session_id(&state, &headers) {
        // Revoke upstream while the local tokens still exist. A refresh may be
        // needed when the access token expired; its failure does not block the
        // local logout.
        if let AccessTokenOutcome::Token(token) = access_token(&state, &session_id).await
            && let Some(auth) = &state.auth
        {
            let _ = auth.logout(&token).await;
        }
        state.sessions.remove_session(&session_id);
        state.account_passwords.forget(&session_id);
    }

    redirect_to_login(&state)
}

/// Accepts either the hydrated `x-flora-csrf` header or the no-JS hidden field.
fn logout_csrf(state: &ShellState, headers: &HeaderMap, body: &[u8]) -> bool {
    if headers.contains_key(state.policy.csrf_header.as_str()) {
        return csrf::verify(&state.policy, headers).is_ok();
    }
    let submitted = submitted_field(body, FORM_CSRF_FIELD).ok().flatten();
    csrf::verify_form_field(&state.policy, headers, submitted.as_deref()).is_ok()
}

fn session_id(state: &ShellState, headers: &HeaderMap) -> Option<String> {
    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())?;
    read_cookie(Some(cookie_header), &state.policy.session_cookie).map(str::to_string)
}

fn redirect_to_login(state: &ShellState) -> Response {
    let Ok(session_cookie) = clear_refresh_cookie(&state.policy) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = StatusCode::SEE_OTHER.into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::LOCATION,
        HeaderValue::from_static(LOGOUT_SUCCESS_LOCATION),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::HeaderName::from_static("clear-site-data"),
        HeaderValue::from_static(CLEAR_SITE_DATA),
    );
    if let Ok(value) = HeaderValue::from_str(&session_cookie) {
        headers.append(header::SET_COOKIE, value);
    }
    if let Ok(cookie) = clear_csrf_cookie(&state.policy)
        && let Ok(value) = HeaderValue::from_str(&cookie)
    {
        headers.append(header::SET_COOKIE, value);
    }
    response
}

fn forbidden() -> Response {
    let mut response = StatusCode::FORBIDDEN.into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::Router;
    use axum::http::Request;
    use axum::routing::post;
    use ed25519_dalek::SigningKey;
    use flora_client_api_contracts::{LoginRequest, RefreshRequest};
    use flora_shell::auth_upstream::{LoginOutcome, RefreshOutcome};
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::{
        AuthUpstream, AuthUpstreamError, MemorySessions, ReqwestEpochUpstream, SessionTokens,
        ShellPolicy, UpstreamKeyRing, service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;

    struct StubAuth {
        revoke: Mutex<Vec<String>>,
        outcome: Result<(), AuthUpstreamError>,
    }

    impl StubAuth {
        fn ok() -> Arc<Self> {
            Arc::new(Self {
                revoke: Mutex::new(Vec::new()),
                outcome: Ok(()),
            })
        }

        fn failing() -> Arc<Self> {
            Arc::new(Self {
                revoke: Mutex::new(Vec::new()),
                outcome: Err(AuthUpstreamError::Client),
            })
        }

        fn revoked(&self) -> Vec<String> {
            self.revoke.lock().expect("revoke").clone()
        }
    }

    impl AuthUpstream for StubAuth {
        fn login<'a>(
            &'a self,
            _request: &'a LoginRequest,
        ) -> BoxFuture<'a, Result<LoginOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(LoginOutcome::Unavailable) })
        }

        fn refresh<'a>(
            &'a self,
            _request: &'a RefreshRequest,
        ) -> BoxFuture<'a, Result<RefreshOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(RefreshOutcome::Rejected) })
        }

        fn logout<'a>(
            &'a self,
            access_token: &'a str,
        ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
            self.revoke
                .lock()
                .expect("revoke")
                .push(access_token.to_string());
            let outcome = self.outcome;
            Box::pin(async move { outcome })
        }
    }

    fn state(auth: Arc<StubAuth>) -> (ShellState, Arc<MemorySessions>) {
        let sessions = Arc::new(MemorySessions::new());
        let keys = Arc::new(
            UpstreamKeyRing::new("logout-kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let upstream = Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base"));
        let state = ShellState::new(ShellPolicy::social(), sessions.clone(), upstream, keys)
            .with_auth(auth);
        (state, sessions)
    }

    fn app(state: ShellState) -> Router {
        Router::new()
            .route(LOGOUT_ACTION, post(submit))
            .with_state(state)
    }

    fn live_session(sessions: &MemorySessions) -> String {
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        "session-1".to_string()
    }

    fn request(
        cookie: Option<&str>,
        origin: Option<&str>,
        body: &str,
    ) -> Request<axum::body::Body> {
        let mut builder = Request::builder()
            .method("POST")
            .uri(LOGOUT_ACTION)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        builder
            .body(axum::body::Body::from(body.to_string()))
            .expect("request")
    }

    fn set_cookies(response: &Response) -> Vec<String> {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .map(str::to_string)
            .collect()
    }

    #[tokio::test]
    async fn a_valid_logout_drops_the_session_and_clears_both_cookies() {
        let auth = StubAuth::ok();
        let (state, sessions) = state(auth.clone());
        state.account_passwords.remember("session-1", "secret");
        let account_passwords = state.account_passwords.clone();
        live_session(&sessions);
        let app = app(state);

        let response = app
            .oneshot(request(
                Some("__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1"),
                Some("https://social.flora-s.net"),
                "__flora_csrf=csrf-1",
            ))
            .await
            .expect("logout");

        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response
                .headers()
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok()),
            Some(LOGOUT_SUCCESS_LOCATION)
        );
        assert_eq!(
            response
                .headers()
                .get(header::HeaderName::from_static("clear-site-data"))
                .and_then(|value| value.to_str().ok()),
            Some(CLEAR_SITE_DATA)
        );
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        let cookies = set_cookies(&response);
        assert!(
            cookies
                .iter()
                .any(|cookie| cookie.starts_with("__Host-flora_refresh=;")
                    && cookie.contains("Max-Age=0")),
            "{cookies:?}"
        );
        assert!(
            cookies
                .iter()
                .any(|cookie| cookie.starts_with("__Host-flora_csrf=;")
                    && cookie.contains("Max-Age=0")),
            "{cookies:?}"
        );
        assert!(sessions.tokens("session-1").is_none());
        assert_eq!(account_passwords.peek("session-1"), None);
        assert_eq!(auth.revoked(), vec!["access-1".to_string()]);
    }

    #[tokio::test]
    async fn the_hydrated_csrf_header_is_accepted_too() {
        let auth = StubAuth::ok();
        let (state, sessions) = state(auth);
        live_session(&sessions);
        let app = app(state);

        let mut request = request(
            Some("__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1"),
            Some("https://social.flora-s.net"),
            "",
        );
        request.headers_mut().insert(
            header::HeaderName::from_static("x-flora-csrf"),
            HeaderValue::from_static("csrf-1"),
        );
        let response = app.oneshot(request).await.expect("logout");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert!(sessions.tokens("session-1").is_none());
    }

    #[tokio::test]
    async fn cross_origin_and_bad_csrf_never_touch_the_session() {
        let auth = StubAuth::ok();
        let (state, sessions) = state(auth);
        live_session(&sessions);
        let app = app(state);

        let cross = app
            .clone()
            .oneshot(request(
                Some("__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1"),
                Some("https://evil.example"),
                "__flora_csrf=csrf-1",
            ))
            .await
            .expect("cross-origin");
        assert_eq!(cross.status(), StatusCode::FORBIDDEN);

        let missing = app
            .clone()
            .oneshot(request(
                Some("__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1"),
                Some("https://social.flora-s.net"),
                "__flora_csrf=other",
            ))
            .await
            .expect("bad csrf");
        assert_eq!(missing.status(), StatusCode::FORBIDDEN);

        let no_origin = app
            .oneshot(request(
                Some("__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1"),
                None,
                "__flora_csrf=csrf-1",
            ))
            .await
            .expect("no origin");
        assert_eq!(no_origin.status(), StatusCode::FORBIDDEN);

        assert!(sessions.tokens("session-1").is_some());
    }

    #[tokio::test]
    async fn an_unavailable_upstream_still_logs_the_browser_out() {
        let auth = StubAuth::failing();
        let (state, sessions) = state(auth);
        live_session(&sessions);
        let app = app(state);

        let response = app
            .oneshot(request(
                Some("__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1"),
                Some("https://social.flora-s.net"),
                "__flora_csrf=csrf-1",
            ))
            .await
            .expect("logout");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert!(sessions.tokens("session-1").is_none());
    }

    #[tokio::test]
    async fn a_logout_without_a_session_is_idempotent() {
        let auth = StubAuth::ok();
        let (state, _sessions) = state(auth);
        let app = app(state);

        let response = app
            .oneshot(request(
                Some("__Host-flora_csrf=csrf-1"),
                Some("https://social.flora-s.net"),
                "__flora_csrf=csrf-1",
            ))
            .await
            .expect("logout");
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(set_cookies(&response).len(), 2);
    }
}
