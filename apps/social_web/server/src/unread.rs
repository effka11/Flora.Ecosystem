#![forbid(unsafe_code)]
//! `GET /api/unread`: the same-origin sidebar badge refresh.
//!
//! The shell renders both unread counters server-side on every signed-in page;
//! the live script (`notifications_live.js`) calls this route after realtime
//! signals on `GET /api/events` and on a slow interval, then repaints the
//! badges in place. The session cookie is the only credential; the response is
//! `private, no-store`, varies on the cookie and carries no CORS headers, so a
//! cross-origin page can neither read it nor reuse a cached copy.
//!
//! Fail closed: a foreign origin is `403`, a capped refresh is `429` with
//! `Retry-After`, a missing or dead session is `401` (a dead session is
//! removed), and an unconfigured or unavailable counter upstream is `503`.

use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use flora_shell::epoch_check::ShellState;
use flora_shell::headers::{client_ip, is_same_origin_request};
use flora_shell::render::{COOKIE_VARY, PRIVATE_CACHE_CONTROL};
use flora_shell::session_guard::{self, AccessTokenOutcome};

use crate::routes::session_cookie;

/// Same-origin path of the sidebar badge counters.
pub const UNREAD_PATH: &str = "/api/unread";

/// `Retry-After` on a capped refresh, seconds.
pub const UNREAD_RETRY_AFTER_SECONDS: u64 = 60;

/// GET `/api/unread`: `{ "messages": N, "notifications": M }` for the viewer.
pub async fn data(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !is_same_origin_request(&state.policy, &headers) {
        return error_response(StatusCode::FORBIDDEN, "refresh is not same-origin");
    }
    // Badge refreshes share the notifications data-plane bucket: both are
    // small same-origin per-client reads driven by the same realtime signals.
    if !state
        .notifications_rate
        .allow(client_ip(&headers, addr.ip()))
    {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "refresh rate limit");
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }
    let Some(session_id) = session_cookie(&state, &headers) else {
        return error_response(StatusCode::UNAUTHORIZED, "session cookie is missing");
    };
    let token = match session_guard::access_token(&state, &session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            state.sessions.remove_session(&session_id);
            return error_response(StatusCode::UNAUTHORIZED, "session is not active");
        }
        AccessTokenOutcome::Unavailable => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "unread counters are unavailable",
            );
        }
    };
    let Some(unread) = state.unread.as_ref() else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "unread counters are not configured",
        );
    };
    let counts = unread.counts(&token).await;
    let body = serde_json::json!({
        "messages": counts.messages,
        "notifications": counts.notifications,
    })
    .to_string();
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::OK;
    insert(
        &mut response,
        header::CONTENT_TYPE,
        "application/json; charset=utf-8",
    );
    apply_data_plane_headers(&mut response);
    response
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let body = serde_json::json!({ "error": message }).to_string();
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    insert(
        &mut response,
        header::CONTENT_TYPE,
        "application/json; charset=utf-8",
    );
    apply_data_plane_headers(&mut response);
    response
}

fn apply_data_plane_headers(response: &mut Response) {
    insert(response, header::CACHE_CONTROL, PRIVATE_CACHE_CONTROL);
    insert(response, header::VARY, COOKIE_VARY);
    insert(response, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
}

fn insert(response: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        response.headers_mut().insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use flora_shell::epoch_check::BoxFuture;
    use flora_shell::{
        MemorySessions, ReqwestEpochUpstream, SessionTokens, ShellPolicy, UnreadCounts,
        UnreadUpstream, UpstreamKeyRing, service_jwt::unix_now,
    };
    use tower::ServiceExt;

    use super::*;
    use crate::routes::{RouteFlags, app_with};

    struct StubUnread(UnreadCounts);

    impl UnreadUpstream for StubUnread {
        fn counts<'a>(&'a self, _access_token: &'a str) -> BoxFuture<'a, UnreadCounts> {
            let counts = self.0;
            Box::pin(async move { counts })
        }
    }

    fn state(upstream: Option<UnreadCounts>, limit: Option<u32>) -> ShellState {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() + 600,
            },
        );
        let mut policy = ShellPolicy::social();
        if let Some(limit) = limit {
            policy.notifications_limit_per_minute = limit;
        }
        let state = ShellState::new(
            policy,
            sessions,
            Arc::new(ReqwestEpochUpstream::new("http://127.0.0.1:9").expect("base")),
            Arc::new(
                UpstreamKeyRing::new("kid", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
            ),
        );
        match upstream {
            Some(counts) => state.with_unread(Arc::new(StubUnread(counts))),
            None => state,
        }
    }

    fn app(upstream: Option<UnreadCounts>, limit: Option<u32>) -> axum::Router {
        app_with(RouteFlags::all()).with_state(state(upstream, limit))
    }

    fn get(cookie: Option<&str>, fetch_site: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder().uri(UNREAD_PATH);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        if let Some(site) = fetch_site {
            builder = builder.header("sec-fetch-site", site);
        }
        builder
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::empty())
            .expect("request")
    }

    const SESSION: &str = "__Host-flora_refresh=session-1";

    fn header_value(response: &Response, name: header::HeaderName) -> Option<&str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    async fn body_text(response: Response) -> String {
        let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    #[tokio::test]
    async fn a_signed_in_refresh_returns_both_counters_with_private_headers() {
        let response = app(
            Some(UnreadCounts {
                messages: 3,
                notifications: 5,
            }),
            None,
        )
        .oneshot(get(Some(SESSION), Some("same-origin")))
        .await
        .expect("refresh");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, header::CACHE_CONTROL),
            Some(PRIVATE_CACHE_CONTROL)
        );
        assert_eq!(header_value(&response, header::VARY), Some(COOKIE_VARY));
        assert_eq!(
            header_value(&response, header::X_CONTENT_TYPE_OPTIONS),
            Some("nosniff")
        );
        assert!(
            header_value(&response, header::CONTENT_TYPE)
                .is_some_and(|value| value.starts_with("application/json"))
        );
        let body = body_text(response).await;
        assert_eq!(body, r#"{"messages":3,"notifications":5}"#);
    }

    #[tokio::test]
    async fn cross_origin_and_missing_sessions_are_rejected() {
        let router = app(Some(UnreadCounts::default()), None);
        let missing_origin = router
            .clone()
            .oneshot(get(Some(SESSION), None))
            .await
            .expect("refresh");
        assert_eq!(missing_origin.status(), StatusCode::FORBIDDEN);
        let cross_site = router
            .clone()
            .oneshot(get(Some(SESSION), Some("cross-site")))
            .await
            .expect("refresh");
        assert_eq!(cross_site.status(), StatusCode::FORBIDDEN);
        let anonymous = router
            .oneshot(get(None, Some("same-origin")))
            .await
            .expect("refresh");
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn a_dead_session_is_401_and_removed() {
        let state = state(Some(UnreadCounts::default()), None);
        let app = app_with(RouteFlags::all()).with_state(state.clone());
        let response = app
            .oneshot(get(
                Some("__Host-flora_refresh=dead-session"),
                Some("same-origin"),
            ))
            .await
            .expect("refresh");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(state.sessions.tokens("dead-session").is_none());
    }

    #[tokio::test]
    async fn an_unconfigured_upstream_is_unavailable() {
        let response = app(None, None)
            .oneshot(get(Some(SESSION), Some("same-origin")))
            .await
            .expect("refresh");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn a_capped_refresh_is_429_with_retry_after() {
        let router = app(Some(UnreadCounts::default()), Some(2));
        for _ in 0..2 {
            let ok = router
                .clone()
                .oneshot(get(Some(SESSION), Some("same-origin")))
                .await
                .expect("refresh");
            assert_eq!(ok.status(), StatusCode::OK);
        }
        let capped = router
            .oneshot(get(Some(SESSION), Some("same-origin")))
            .await
            .expect("refresh");
        assert_eq!(capped.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(header_value(&capped, header::RETRY_AFTER), Some("60"));
    }
}
