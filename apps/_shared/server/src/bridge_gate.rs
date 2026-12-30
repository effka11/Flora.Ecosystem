//! Shell control-plane bridge endpoints (`origin_bridge.md` §2).
//!
//! [`issue_ticket`] is a same-origin, session-bound mutation for the shell page:
//! it returns the one-time ticket the page passes to the messaging origin via
//! `postMessage`. [`exchange`] is the CORS-gated endpoint the messaging origin
//! calls with that ticket; it consumes the ticket atomically and returns the
//! short-lived bridge token. Neither endpoint carries cookies into the messaging
//! origin, and the ticket never travels in a URL.

use std::net::SocketAddr;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::auth_upstream::ViewerOutcome;
use crate::bridge_ticket::{
    BridgeTicketError, BridgeTicketRequest, apply_bridge_exchange_headers,
    consume_bridge_ticket_for_origin, issue_bridge_ticket,
};
use crate::bridge_token::{BridgeTokenRequest, issue_bridge_token, verify_bridge_token};
use crate::cookies::read_cookie;
use crate::csrf;
use crate::epoch_check::ShellState;
use crate::headers::is_same_origin_request;
use crate::service_jwt::unix_now;
use crate::session_guard::{self, AccessTokenOutcome};
use crate::shell_contract::{
    BridgeExchangeRequest, BridgeTicket, BridgeTicketGrant, BridgeTicketGrantOrigin,
    BridgeTicketGrantTicket, BridgeToken,
};

/// Shell path that mints a one-time messaging ticket.
pub const BRIDGE_TICKET_PATH: &str = "/api/bridge/ticket";

/// Shell path that exchanges a ticket for a bridge token.
pub const BRIDGE_EXCHANGE_PATH: &str = "/api/bridge/exchange";

/// Preflight cache lifetime for the bridge endpoints, seconds.
pub const BRIDGE_PREFLIGHT_MAX_AGE_SECONDS: &str = "600";

/// Request headers accepted by the exchange preflight.
pub const BRIDGE_EXCHANGE_ALLOW_HEADERS: &str = "content-type";

/// Request headers accepted by the epoch-check proxy preflight.
pub const BRIDGE_PROXY_ALLOW_HEADERS: &str = "authorization, content-type";

/// Request headers accepted by the messaging proxy preflight.
///
/// The list is the messaging-origin contract: `authorization` carries the
/// bridge token, the rest are client data headers the upstream understands.
pub const MESSAGING_PROXY_ALLOW_HEADERS: &str = "accept, accept-language, authorization, content-type, if-match, if-none-match, if-range, last-event-id, range, user-agent, x-flora-client, x-request-id";

/// Methods accepted by the messaging proxy.
pub const MESSAGING_PROXY_ALLOW_METHODS: &str = "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS";

/// `POST /api/bridge/ticket`: same-origin shell page, live session.
///
/// The response is a [`BridgeTicketGrant`]: only the ticket, its origin and its
/// expiry. No session or user id is exposed to the page.
pub async fn issue_ticket(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if !is_same_origin_request(&state.policy, &headers) {
        return json_error(StatusCode::FORBIDDEN, "cross-origin ticket issuance", None);
    }
    if let Err(error) = csrf::verify(&state.policy, &headers) {
        return json_error(StatusCode::FORBIDDEN, &format!("csrf: {error}"), None);
    }
    if !state
        .bridge_rate
        .allow(crate::headers::client_ip(&headers, addr.ip()))
    {
        return rate_limited(None);
    }

    let cookie_header = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok());
    let Some(session_id) = read_cookie(cookie_header, &state.policy.session_cookie) else {
        return json_error(StatusCode::UNAUTHORIZED, "authentication required", None);
    };
    let Some(origin) = state.policy.messaging_origin.clone() else {
        return json_error(StatusCode::NOT_FOUND, "bridge is not configured", None);
    };
    let Some(store) = &state.replay else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "bridge store unavailable",
            None,
        );
    };
    let access_token = match session_guard::access_token(&state, session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            state.sessions.remove_session(session_id);
            return json_error(StatusCode::UNAUTHORIZED, "session is not active", None);
        }
        AccessTokenOutcome::Unavailable => {
            return json_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "session refresh unavailable",
                None,
            );
        }
    };
    let Some(auth) = &state.auth else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "auth upstream unavailable",
            None,
        );
    };
    let viewer = match auth.me(&access_token).await {
        Ok(ViewerOutcome::Viewer(viewer)) => viewer,
        Ok(ViewerOutcome::Unauthenticated) => {
            state.sessions.remove_session(session_id);
            return json_error(StatusCode::UNAUTHORIZED, "session is not active", None);
        }
        Ok(ViewerOutcome::Unavailable) | Err(_) => {
            return json_error(StatusCode::SERVICE_UNAVAILABLE, "viewer unavailable", None);
        }
    };
    let request = BridgeTicketRequest {
        user_id: viewer.user_uuid.clone(),
        session_id: session_id.to_string(),
        origin,
    };
    for _ in 0..2 {
        let mut random = [0_u8; crate::bridge_ticket::BRIDGE_TICKET_BYTES];
        if getrandom::fill(&mut random).is_err() {
            return json_error(StatusCode::SERVICE_UNAVAILABLE, "ticket entropy", None);
        }
        match issue_bridge_ticket(store.as_ref(), &request, unix_now(), random).await {
            Ok(ticket) => return grant_response(ticket),
            Err(BridgeTicketError::Collision) => {}
            Err(_) => {
                return json_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "bridge store unavailable",
                    None,
                );
            }
        }
    }
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "bridge ticket collision",
        None,
    )
}

/// `POST /api/bridge/exchange`: CORS-gated ticket exchange.
pub async fn exchange(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(origin) = cors_origin(&state, &headers) else {
        return json_error(StatusCode::FORBIDDEN, "bridge origin is not allowed", None);
    };
    if !state
        .bridge_rate
        .allow(crate::headers::client_ip(&headers, addr.ip()))
    {
        return rate_limited(Some(&origin));
    }
    let request: BridgeExchangeRequest = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(_) => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "malformed exchange request",
                Some(&origin),
            );
        }
    };
    let Some(store) = &state.replay else {
        return json_error(
            StatusCode::UNAUTHORIZED,
            "bridge store unavailable",
            Some(&origin),
        );
    };
    let ticket = match consume_bridge_ticket_for_origin(
        store.as_ref(),
        request.ticket.as_str(),
        unix_now(),
        &origin,
    )
    .await
    {
        Ok(ticket) => ticket,
        Err(_) => {
            return json_error(
                StatusCode::UNAUTHORIZED,
                "bridge ticket is not accepted",
                Some(&origin),
            );
        }
    };
    let token_request = BridgeTokenRequest {
        user_id: ticket.user_id.as_str().to_string(),
        session_id: ticket.session_id.as_str().to_string(),
        origin: origin.clone(),
    };
    for _ in 0..2 {
        let mut random = [0_u8; crate::bridge_token::BRIDGE_TOKEN_BYTES];
        if getrandom::fill(&mut random).is_err() {
            return json_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "token entropy",
                Some(&origin),
            );
        }
        match issue_bridge_token(store.as_ref(), &token_request, unix_now(), random).await {
            Ok(token) => return token_response(token, &origin),
            Err(crate::bridge_token::BridgeTokenError::Collision) => {}
            Err(_) => {
                return json_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "bridge store unavailable",
                    Some(&origin),
                );
            }
        }
    }
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "bridge token collision",
        Some(&origin),
    )
}

/// `OPTIONS /api/bridge/exchange`: allow-listed preflight.
pub async fn exchange_preflight(State(state): State<ShellState>, headers: HeaderMap) -> Response {
    preflight(&state, &headers, BRIDGE_EXCHANGE_ALLOW_HEADERS)
}

/// `OPTIONS /api/fscp/epoch-check`: allow-listed preflight for the messaging
/// origin only.
pub async fn epoch_check_preflight(
    State(state): State<ShellState>,
    headers: HeaderMap,
) -> Response {
    preflight(&state, &headers, BRIDGE_PROXY_ALLOW_HEADERS)
}

/// `POST /api/fscp/account-password`: bridge-authorized sign-in password
/// handoff to the messaging origin.
///
/// The shell login form proves the account password server-side; the messaging
/// origin receives it once behind a live bridge token so a fresh browser can
/// restore the account key backup without asking the user again. A missing,
/// expired or logged-out handoff answers `404` and the chat stays quiet.
pub async fn account_password(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let Some(origin) = cors_origin(&state, &headers) else {
        return messaging_error(StatusCode::FORBIDDEN, "bridge origin is not allowed", None);
    };
    if !state
        .messaging_rate
        .allow(crate::headers::client_ip(&headers, addr.ip()))
    {
        let mut response = messaging_error(
            StatusCode::TOO_MANY_REQUESTS,
            "account password rate limit",
            Some(&origin),
        );
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }
    let Some(token) = bearer_token(&headers) else {
        return messaging_error(
            StatusCode::UNAUTHORIZED,
            "bridge token required",
            Some(&origin),
        );
    };
    let Some(store) = &state.replay else {
        return messaging_error(
            StatusCode::UNAUTHORIZED,
            "bridge store unavailable",
            Some(&origin),
        );
    };
    let Ok(binding) = verify_bridge_token(store.as_ref(), token, unix_now(), &origin).await else {
        return messaging_error(
            StatusCode::UNAUTHORIZED,
            "bridge token is not accepted",
            Some(&origin),
        );
    };
    let Some(password) = state.account_passwords.peek(&binding.session_id) else {
        return messaging_error(
            StatusCode::NOT_FOUND,
            "no account password is waiting",
            Some(&origin),
        );
    };
    let mut response = Json(serde_json::json!({ "password": password })).into_response();
    apply_messaging_cors(&mut response, &origin);
    no_store(response)
}

/// `OPTIONS /api/fscp/account-password`: allow-listed preflight for the
/// messaging origin only.
pub async fn account_password_preflight(
    State(state): State<ShellState>,
    headers: HeaderMap,
) -> Response {
    preflight(&state, &headers, BRIDGE_PROXY_ALLOW_HEADERS)
}

/// The messaging origin the request comes from, if the policy allows it.
#[must_use]
pub fn messaging_origin_of(state: &ShellState, headers: &HeaderMap) -> Option<String> {
    cors_origin(state, headers)
}

/// Whether the request carries a `Bearer` token; returns the value.
#[must_use]
pub fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty())
}

/// `OPTIONS /api/messaging/*`: allow-listed preflight for the messaging origin
/// only.
#[must_use]
pub fn messaging_preflight(state: &ShellState, headers: &HeaderMap) -> Response {
    let Some(origin) = cors_origin(state, headers) else {
        return json_error(StatusCode::FORBIDDEN, "bridge origin is not allowed", None);
    };
    if let Err(message) = check_messaging_preflight(headers) {
        return json_error(StatusCode::FORBIDDEN, message, Some(&origin));
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    apply_messaging_cors(&mut response, &origin);
    response.headers_mut().insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static(BRIDGE_PREFLIGHT_MAX_AGE_SECONDS),
    );
    response
}

fn check_messaging_preflight(headers: &HeaderMap) -> Result<(), &'static str> {
    let method = headers
        .get(header::ACCESS_CONTROL_REQUEST_METHOD)
        .and_then(|value| value.to_str().ok());
    let Some(method) = method else {
        return Err("preflight method is missing");
    };
    if !MESSAGING_PROXY_ALLOW_METHODS
        .split(',')
        .any(|allowed| allowed.trim().eq_ignore_ascii_case(method))
    {
        return Err("preflight method is not allowed");
    }
    if let Some(requested) = headers
        .get(header::ACCESS_CONTROL_REQUEST_HEADERS)
        .and_then(|value| value.to_str().ok())
    {
        for name in requested
            .split(',')
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            if !MESSAGING_PROXY_ALLOW_HEADERS
                .split(',')
                .any(|allowed| allowed.trim().eq_ignore_ascii_case(name))
            {
                return Err("preflight header is not allowed");
            }
        }
    }
    Ok(())
}

/// Adds the messaging-proxy CORS headers (methods and header allow-list) to a
/// response. Credentials are never allowed: the messaging origin holds a
/// bridge token, not a shell cookie.
pub fn apply_messaging_cors(response: &mut Response, origin: &str) {
    insert_cors(
        response,
        origin,
        MESSAGING_PROXY_ALLOW_HEADERS,
        MESSAGING_PROXY_ALLOW_METHODS,
    );
}

/// Adds the allow-listed CORS headers to a response.
pub fn apply_cors(response: &mut Response, origin: &str, allow_headers: &str) {
    insert_cors(response, origin, allow_headers, "POST, OPTIONS");
}

fn insert_cors(response: &mut Response, origin: &str, allow_headers: &str, allow_methods: &str) {
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Ok(value) = HeaderValue::from_str(allow_headers) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, value);
    }
    if let Ok(value) = HeaderValue::from_str(allow_methods) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, value);
    }
}

fn preflight(state: &ShellState, headers: &HeaderMap, allow_headers: &str) -> Response {
    let Some(origin) = cors_origin(state, headers) else {
        return json_error(StatusCode::FORBIDDEN, "bridge origin is not allowed", None);
    };
    if headers
        .get(header::ACCESS_CONTROL_REQUEST_METHOD)
        .and_then(|value| value.to_str().ok())
        != Some(Method::POST.as_str())
    {
        return json_error(
            StatusCode::FORBIDDEN,
            "preflight method is not allowed",
            Some(&origin),
        );
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    apply_cors(&mut response, &origin, allow_headers);
    response.headers_mut().insert(
        header::ACCESS_CONTROL_MAX_AGE,
        HeaderValue::from_static(BRIDGE_PREFLIGHT_MAX_AGE_SECONDS),
    );
    response
}

fn cors_origin(state: &ShellState, headers: &HeaderMap) -> Option<String> {
    let allowed = state.policy.messaging_origin.as_deref()?;
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())?;
    if normalize(origin) == normalize(allowed) {
        Some(allowed.trim_end_matches('/').to_string())
    } else {
        None
    }
}

fn normalize(value: &str) -> String {
    value.trim_end_matches('/').to_ascii_lowercase()
}

fn grant_response(ticket: BridgeTicket) -> Response {
    let origin = match BridgeTicketGrantOrigin::try_from(ticket.origin.as_str().to_string()) {
        Ok(origin) => origin,
        Err(_) => {
            return json_error(StatusCode::SERVICE_UNAVAILABLE, "ticket origin", None);
        }
    };
    let issued = match BridgeTicketGrantTicket::try_from(ticket.ticket.as_str().to_string()) {
        Ok(issued) => issued,
        Err(_) => {
            return json_error(StatusCode::SERVICE_UNAVAILABLE, "ticket grant", None);
        }
    };
    let grant = BridgeTicketGrant {
        exp: ticket.exp,
        origin,
        ticket: issued,
    };
    no_store(Json(grant).into_response())
}

fn token_response(token: BridgeToken, origin: &str) -> Response {
    let mut response = Json(token).into_response();
    apply_bridge_exchange_headers(response.headers_mut());
    apply_cors(&mut response, origin, BRIDGE_EXCHANGE_ALLOW_HEADERS);
    response
}

fn json_error(status: StatusCode, message: &str, origin: Option<&str>) -> Response {
    let mut response = (status, Json(serde_json::json!({ "error": message }))).into_response();
    if let Some(origin) = origin {
        apply_cors(&mut response, origin, BRIDGE_EXCHANGE_ALLOW_HEADERS);
    }
    no_store(response)
}

fn messaging_error(status: StatusCode, message: &str, origin: Option<&str>) -> Response {
    let mut response = (status, Json(serde_json::json!({ "error": message }))).into_response();
    if let Some(origin) = origin {
        apply_messaging_cors(&mut response, origin);
    }
    no_store(response)
}

fn rate_limited(origin: Option<&str>) -> Response {
    let mut response = json_error(StatusCode::TOO_MANY_REQUESTS, "bridge rate limit", origin);
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::auth_upstream::{
        AuthUpstream, AuthUpstreamError, LoginOutcome, RefreshOutcome, ViewerOutcome,
    };
    use crate::epoch_check::{
        BoxFuture, EpochCheckResponse, EpochCheckUpstream, SessionStore, UpstreamError,
        public_router,
    };
    use crate::policy::ShellPolicy;
    use crate::replay_store::InMemoryReplayStore;
    use crate::sessions::SessionTokens;
    use crate::upstream_context::UpstreamKeyRing;
    use flora_client_api_contracts::{LoginRequest, RefreshRequest};

    const SHELL_ORIGIN: &str = "https://social.flora-s.net";
    const MESSAGING_ORIGIN: &str = "https://messaging.flora-s.net";

    struct TestSessions;

    impl SessionStore for TestSessions {
        fn access_token(&self, session_id: &str) -> Option<String> {
            (session_id == "session-1").then(|| "access-1".to_string())
        }

        fn tokens(&self, session_id: &str) -> Option<SessionTokens> {
            (session_id == "session-1").then(|| SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: String::new(),
                expires_at: unix_now() + 600,
            })
        }
    }

    struct TestAuth {
        viewer: bool,
    }

    impl AuthUpstream for TestAuth {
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
            Box::pin(async { Ok(RefreshOutcome::Unavailable) })
        }

        fn logout<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn me<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
            let viewer = self.viewer.then(|| {
                serde_json::from_value(serde_json::json!({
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
                .expect("viewer")
            });
            Box::pin(async move {
                Ok(viewer.map_or(ViewerOutcome::Unauthenticated, |viewer| {
                    ViewerOutcome::Viewer(Box::new(viewer))
                }))
            })
        }
    }

    #[derive(Default)]
    struct TestUpstream {
        seen: Mutex<Vec<(String, Vec<u8>)>>,
    }

    impl EpochCheckUpstream for TestUpstream {
        fn check<'a>(
            &'a self,
            access_token: &'a str,
            body: &'a [u8],
        ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .expect("lock")
                    .push((access_token.to_string(), body.to_vec()));
                Ok(EpochCheckResponse {
                    status: 200,
                    body: br#"{"ok":true}"#.to_vec(),
                    content_type: Some("application/json".to_string()),
                    retry_after: None,
                })
            })
        }
    }

    fn state(viewer: bool) -> (ShellState, Arc<TestUpstream>) {
        let upstream = Arc::new(TestUpstream::default());
        let policy = ShellPolicy::social();
        let keys = Arc::new(
            UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        let state = ShellState::new(policy, Arc::new(TestSessions), upstream.clone(), keys)
            .with_auth(Arc::new(TestAuth { viewer }))
            .with_replay(Arc::new(InMemoryReplayStore::new()));
        (state, upstream)
    }

    fn connect_info() -> ConnectInfo<SocketAddr> {
        ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000)))
    }

    fn ticket_request() -> axum::http::request::Builder {
        Request::builder()
            .method("POST")
            .uri(BRIDGE_TICKET_PATH)
            .header("origin", SHELL_ORIGIN)
            .header(
                "cookie",
                "__Host-flora_csrf=abc; __Host-flora_refresh=session-1",
            )
            .header("x-flora-csrf", "abc")
            .extension(connect_info())
    }

    fn exchange_request(ticket: &str) -> axum::http::Request<Body> {
        Request::builder()
            .method("POST")
            .uri(BRIDGE_EXCHANGE_PATH)
            .header("origin", MESSAGING_ORIGIN)
            .header("content-type", "application/json")
            .extension(connect_info())
            .body(Body::from(
                serde_json::json!({ "ticket": ticket }).to_string(),
            ))
            .expect("exchange request")
    }

    async fn response_body(response: Response) -> (StatusCode, HeaderMap, Vec<u8>) {
        let status = response.status();
        let headers = response.headers().clone();
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes()
            .to_vec();
        (status, headers, body)
    }

    async fn grant(state: ShellState) -> crate::shell_contract::BridgeTicketGrant {
        let request = ticket_request().body(Body::empty()).expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        let (status, headers, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers.get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        serde_json::from_slice(&body).expect("grant")
    }

    #[tokio::test]
    async fn ticket_issue_is_same_origin_csrf_and_session_bound() {
        let (state, _) = state(true);
        let router = public_router(state);

        let cross_origin = Request::builder()
            .method("POST")
            .uri(BRIDGE_TICKET_PATH)
            .header("origin", "https://evil.example")
            .header(
                "cookie",
                "__Host-flora_csrf=abc; __Host-flora_refresh=session-1",
            )
            .header("x-flora-csrf", "abc")
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router
            .clone()
            .oneshot(cross_origin)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let no_csrf = Request::builder()
            .method("POST")
            .uri(BRIDGE_TICKET_PATH)
            .header("origin", SHELL_ORIGIN)
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(no_csrf).await.expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let no_session = Request::builder()
            .method("POST")
            .uri(BRIDGE_TICKET_PATH)
            .header("origin", SHELL_ORIGIN)
            .header("cookie", "__Host-flora_csrf=abc")
            .header("x-flora-csrf", "abc")
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(no_session).await.expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn ticket_grant_carries_no_session_or_user_id() {
        let (state, _) = state(true);
        let issued = grant(state).await;
        assert_eq!(issued.origin.as_str(), MESSAGING_ORIGIN);
        assert_eq!(issued.ticket.as_str().len(), 32);
        let json: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&issued).expect("serde")).expect("json");
        let keys = json
            .as_object()
            .expect("object")
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(keys, vec!["exp", "origin", "ticket"]);
    }

    #[tokio::test]
    async fn exchange_is_cors_gated_and_the_ticket_is_single_use() {
        let (state, _) = state(true);
        let router = public_router(state);
        let issued = {
            let request = ticket_request().body(Body::empty()).expect("request");
            let response = router.clone().oneshot(request).await.expect("response");
            let (status, _, body) = response_body(response).await;
            assert_eq!(status, StatusCode::OK);
            serde_json::from_slice::<crate::shell_contract::BridgeTicketGrant>(&body)
                .expect("grant")
        };

        let wrong_origin = Request::builder()
            .method("POST")
            .uri(BRIDGE_EXCHANGE_PATH)
            .header("origin", "https://evil.example")
            .header("content-type", "application/json")
            .extension(connect_info())
            .body(Body::from(
                serde_json::json!({ "ticket": issued.ticket.as_str() }).to_string(),
            ))
            .expect("request");
        let response = router
            .clone()
            .oneshot(wrong_origin)
            .await
            .expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(headers.get("access-control-allow-origin").is_none());

        let response = router
            .clone()
            .oneshot(exchange_request(issued.ticket.as_str()))
            .await
            .expect("response");
        let (status, headers, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(MESSAGING_ORIGIN)
        );
        assert!(headers.get("access-control-allow-credentials").is_none());
        assert_eq!(
            headers.get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let token: crate::shell_contract::BridgeToken =
            serde_json::from_slice(&body).expect("bridge token");
        assert_eq!(token.aud.as_str(), "messaging");

        let replay = router
            .clone()
            .oneshot(exchange_request(issued.ticket.as_str()))
            .await
            .expect("response");
        let (status, headers, _) = response_body(replay).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            headers
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(MESSAGING_ORIGIN)
        );
    }

    #[tokio::test]
    async fn preflight_is_allow_listed() {
        let (state, _) = state(true);
        let router = public_router(state);

        let allowed = Request::builder()
            .method("OPTIONS")
            .uri(BRIDGE_EXCHANGE_PATH)
            .header("origin", MESSAGING_ORIGIN)
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", "content-type")
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(allowed).await.expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            headers
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(MESSAGING_ORIGIN)
        );
        assert_eq!(
            headers
                .get("access-control-allow-headers")
                .and_then(|v| v.to_str().ok()),
            Some(BRIDGE_EXCHANGE_ALLOW_HEADERS)
        );

        let foreign = Request::builder()
            .method("OPTIONS")
            .uri(BRIDGE_EXCHANGE_PATH)
            .header("origin", "https://evil.example")
            .header("access-control-request-method", "POST")
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(foreign).await.expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn account_password_handoff_is_bridge_gated_and_short_lived() {
        let (state, _) = state(true);
        let passwords = state.account_passwords.clone();
        let router = public_router(state);
        let issued = {
            let request = ticket_request().body(Body::empty()).expect("request");
            let response = router.clone().oneshot(request).await.expect("response");
            let (_, _, body) = response_body(response).await;
            serde_json::from_slice::<crate::shell_contract::BridgeTicketGrant>(&body)
                .expect("grant")
        };
        let response = router
            .clone()
            .oneshot(exchange_request(issued.ticket.as_str()))
            .await
            .expect("response");
        let (_, _, body) = response_body(response).await;
        let token: crate::shell_contract::BridgeToken =
            serde_json::from_slice(&body).expect("bridge token");

        let handoff = |bearer: Option<&str>, origin: &str| {
            let mut builder = Request::builder()
                .method("POST")
                .uri(crate::bridge_token::BRIDGE_ACCOUNT_PASSWORD_PATH)
                .header("origin", origin)
                .extension(connect_info());
            if let Some(token) = bearer {
                builder = builder.header("authorization", format!("Bearer {token}"));
            }
            builder.body(Body::empty()).expect("request")
        };

        let response = router
            .clone()
            .oneshot(handoff(None, MESSAGING_ORIGIN))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let response = router
            .clone()
            .oneshot(handoff(Some(token.token.as_str()), "https://evil.example"))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let response = router
            .clone()
            .oneshot(handoff(Some(token.token.as_str()), MESSAGING_ORIGIN))
            .await
            .expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            headers
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(MESSAGING_ORIGIN)
        );

        passwords.remember("session-1", "  Secret-Pass 1 ");
        let response = router
            .clone()
            .oneshot(handoff(Some(token.token.as_str()), MESSAGING_ORIGIN))
            .await
            .expect("response");
        let (status, headers, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers.get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(json["password"], "  Secret-Pass 1 ");

        let preflight = Request::builder()
            .method("OPTIONS")
            .uri(crate::bridge_token::BRIDGE_ACCOUNT_PASSWORD_PATH)
            .header("origin", MESSAGING_ORIGIN)
            .header("access-control-request-method", "POST")
            .header("access-control-request-headers", "authorization")
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(preflight).await.expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            headers
                .get("access-control-allow-headers")
                .and_then(|v| v.to_str().ok()),
            Some(BRIDGE_PROXY_ALLOW_HEADERS)
        );

        passwords.forget("session-1");
        let response = router
            .oneshot(handoff(Some(token.token.as_str()), MESSAGING_ORIGIN))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn epoch_check_accepts_the_bridge_token_and_fails_closed_without_session() {
        let (state, upstream) = state(true);
        let router = public_router(state);
        let issued = {
            let request = ticket_request().body(Body::empty()).expect("request");
            let response = router.clone().oneshot(request).await.expect("response");
            let (_, _, body) = response_body(response).await;
            serde_json::from_slice::<crate::shell_contract::BridgeTicketGrant>(&body)
                .expect("grant")
        };
        let response = router
            .clone()
            .oneshot(exchange_request(issued.ticket.as_str()))
            .await
            .expect("response");
        let (_, _, body) = response_body(response).await;
        let token: crate::shell_contract::BridgeToken =
            serde_json::from_slice(&body).expect("bridge token");

        let epoch_check = Request::builder()
            .method("POST")
            .uri(crate::bridge_token::BRIDGE_EPOCH_CHECK_PATH)
            .header("origin", MESSAGING_ORIGIN)
            .header("authorization", format!("Bearer {}", token.token.as_str()))
            .header("content-type", "application/json")
            .extension(connect_info())
            .body(Body::from(r#"{"epoch":1}"#))
            .expect("request");
        let response = router.clone().oneshot(epoch_check).await.expect("response");
        let (status, headers, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, br#"{"ok":true}"#);
        assert_eq!(
            headers
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some(MESSAGING_ORIGIN)
        );
        assert_eq!(
            *upstream.seen.lock().expect("lock"),
            vec![("access-1".to_string(), br#"{"epoch":1}"#.to_vec())]
        );

        let no_token = Request::builder()
            .method("POST")
            .uri(crate::bridge_token::BRIDGE_EPOCH_CHECK_PATH)
            .header("origin", MESSAGING_ORIGIN)
            .extension(connect_info())
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(no_token).await.expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn bridge_routes_are_not_mounted_without_a_messaging_origin_or_store() {
        let (mut state, _) = state(true);
        state.policy = Arc::new(ShellPolicy::gov());
        let request = ticket_request().body(Body::empty()).expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        let (state, _) = state_of_social_without_store();
        let request = ticket_request().body(Body::empty()).expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    fn state_of_social_without_store() -> (ShellState, Arc<TestUpstream>) {
        let upstream = Arc::new(TestUpstream::default());
        let keys = Arc::new(
            UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        (
            ShellState::new(
                ShellPolicy::social(),
                Arc::new(TestSessions),
                upstream.clone(),
                keys,
            ),
            upstream,
        )
    }
}
