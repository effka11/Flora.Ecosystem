//! Messaging-origin → `flora-api` proxy (`origin_bridge.md` §2 item 4).
//!
//! The messaging origin has no shell cookie and no refresh token: it presents a
//! short-lived [`crate::bridge_token`] to this proxy, and the shell resolves the
//! live session access token server-side. The bridge token never reaches
//! `flora-api`, and `flora-api` stays browser-free: it only sees the access
//! Bearer from the shell.
//!
//! The proxy is an allow-list, not a tunnel: it matches only
//! `/api/messaging/*`, forwards a small request-header set (never `Cookie`,
//! CSRF, identity or forwarding headers), replaces `Authorization` with the
//! access Bearer, and returns a small response-header set (never `Set-Cookie`,
//! `Location` or CORS headers from upstream). Bodies stream in both directions
//! so multipart uploads (37 MiB upstream limit) and long responses are not
//! buffered or capped by the shell.
//!
//! Fail closed: a missing/expired/foreign token is `401`, an unreachable
//! upstream is `502`, a missing access token is `503`, and a session refusal
//! removes the session exactly like the other guarded routes.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::bridge_gate::{
    apply_messaging_cors, bearer_token, messaging_origin_of, messaging_preflight,
};
use crate::bridge_token::{BRIDGE_MESSAGING_PREFIX, bridge_scope_allows, verify_bridge_token};
use crate::epoch_check::ShellState;
use crate::service_jwt::unix_now;
use crate::session_guard::{self, AccessTokenOutcome};

/// Connect timeout for one proxy hop. There is no total/read timeout: large
/// uploads and long downloads must not be cut by the shell.
pub const MESSAGING_PROXY_CONNECT_TIMEOUT_SECONDS: u64 = 5;

/// Request headers copied from the messaging origin to `flora-api`.
///
/// `authorization` is deliberately absent: it carries the bridge token and is
/// replaced with the session access Bearer. `cookie`, CSRF, `host`, `origin`
/// and every `x-forwarded-*` header stay at the shell.
pub const MESSAGING_PROXY_REQUEST_HEADERS: &[&str] = &[
    "accept",
    "accept-language",
    "content-type",
    "if-match",
    "if-none-match",
    "if-range",
    "last-event-id",
    "range",
    "user-agent",
    "x-flora-client",
    "x-request-id",
];

/// Response headers copied from `flora-api` back to the messaging origin.
///
/// `set-cookie`, `location`, CSP, HSTS and `access-control-*` are never part of
/// this list: cookies and CORS belong to the shell.
pub const MESSAGING_PROXY_RESPONSE_HEADERS: &[&str] = &[
    "accept-ranges",
    "cache-control",
    "content-disposition",
    "content-length",
    "content-range",
    "content-type",
    "etag",
    "last-modified",
    "retry-after",
    "x-request-id",
];

/// Bridge-token capability check plus path normalisation guard.
///
/// The URL parser resolves dot segments (`..`, `.%2e`, `%2e%2e`) and treats a
/// raw backslash as a slash, so a path that passes a plain prefix check could
/// escape `/api/messaging/*` inside the upstream URL builder. Such paths are
/// rejected before any token or upstream work happens.
#[must_use]
pub fn is_forwardable_path(path: &str) -> bool {
    let in_scope = path.starts_with(BRIDGE_MESSAGING_PREFIX)
        || crate::bridge_token::bridge_e2e_public_key_path(path);
    if !in_scope || !bridge_scope_allows(path) {
        return false;
    }
    if path.chars().any(|ch| ch.is_control() || ch == '\\') {
        return false;
    }
    path.split('?')
        .next()
        .unwrap_or(path)
        .split('/')
        .all(|segment| {
            let lowered = segment.to_ascii_lowercase();
            !is_dot_segment(&lowered) && !lowered.contains("%2f") && !lowered.contains("%5c")
        })
}

fn is_dot_segment(lowered: &str) -> bool {
    matches!(lowered, "." | ".." | "%2e" | ".%2e" | "%2e." | "%2e%2e")
}

/// Proxy configuration failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MessagingProxyError {
    /// The configured base is not an absolute `http(s)` origin.
    #[error("messaging upstream base is invalid")]
    InvalidBase,
    /// The request path is outside the bridge scope.
    #[error("messaging proxy path is not allowed")]
    PathNotAllowed,
    /// The upstream request failed (connect, timeout, transport).
    #[error("messaging upstream is unavailable")]
    Unavailable,
}

/// `reqwest`-backed messaging proxy for one `flora-api` base.
#[derive(Clone)]
pub struct MessagingProxy {
    client: reqwest::Client,
    base: String,
}

impl std::fmt::Debug for MessagingProxy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MessagingProxy")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl MessagingProxy {
    /// Builds the proxy for one `flora-api` base.
    ///
    /// # Errors
    ///
    /// Returns [`MessagingProxyError::InvalidBase`] for a non-absolute base, a
    /// base with a path/query, or a client that cannot be created.
    pub fn new(base: &str) -> Result<Self, MessagingProxyError> {
        let base = normalize_base(base).ok_or(MessagingProxyError::InvalidBase)?;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(MESSAGING_PROXY_CONNECT_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| MessagingProxyError::InvalidBase)?;
        Ok(Self { client, base })
    }

    /// Forwards one request with the session access token.
    ///
    /// # Errors
    ///
    /// Returns [`MessagingProxyError::PathNotAllowed`] when the path escapes
    /// the bridge scope and [`MessagingProxyError::Unavailable`] when the
    /// upstream call fails.
    pub async fn forward(
        &self,
        access_token: &str,
        peer: IpAddr,
        request: Request,
    ) -> Result<Response, MessagingProxyError> {
        let method = request.method().clone();
        let target = request
            .uri()
            .path_and_query()
            .map_or("/", axum::http::uri::PathAndQuery::as_str)
            .to_string();
        if !is_forwardable_path(&target) {
            return Err(MessagingProxyError::PathNotAllowed);
        }
        let mut headers = forward_request_headers(request.headers());
        let authorization = HeaderValue::from_str(&format!("Bearer {access_token}"))
            .map_err(|_| MessagingProxyError::Unavailable)?;
        headers.insert(header::AUTHORIZATION, authorization);
        let client_ip = client_ip(request.headers(), peer);
        let peer_header = HeaderValue::from_str(&client_ip.to_string())
            .map_err(|_| MessagingProxyError::Unavailable)?;
        headers.insert(HeaderName::from_static("x-forwarded-for"), peer_header);

        let url = format!("{}{target}", self.base);
        let mut builder = self.client.request(method.clone(), url).headers(headers);
        if !matches!(method, Method::GET | Method::HEAD) {
            builder = builder.body(reqwest::Body::wrap_stream(
                request.into_body().into_data_stream(),
            ));
        }
        let upstream = builder
            .send()
            .await
            .map_err(|_| MessagingProxyError::Unavailable)?;
        Ok(proxy_response(upstream))
    }
}

pub(crate) fn normalize_base(raw: &str) -> Option<String> {
    let trimmed = raw.trim_end_matches('/');
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
        || trimmed.contains('#')
    {
        return None;
    }
    let uri: axum::http::Uri = trimmed.parse().ok()?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || uri.authority().is_none() {
        return None;
    }
    if !matches!(uri.path(), "" | "/") || uri.query().is_some() {
        return None;
    }
    Some(trimmed.to_string())
}

/// Client address the upstream rate limiters should see.
///
/// The shell is behind nginx, which overwrites `X-Real-IP`; the browser cannot
/// forge it in that topology. When the header is absent or unparsable the
/// direct peer is used, and a client-supplied `X-Forwarded-For` chain is only
/// consulted for its rightmost parsable hop (the same rule as the TypeScript
/// proxy). Raw forwarding headers are never copied to the upstream.
fn client_ip(headers: &HeaderMap, peer: IpAddr) -> IpAddr {
    if let Some(real) = headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<IpAddr>().ok())
    {
        return real;
    }
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|chain| {
            chain
                .split(',')
                .map(str::trim)
                .filter_map(|hop| hop.parse::<IpAddr>().ok())
                .next_back()
        })
        .unwrap_or(peer)
}

fn forward_request_headers(incoming: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    for name in MESSAGING_PROXY_REQUEST_HEADERS {
        let header_name = HeaderName::from_static(name);
        for value in incoming.get_all(*name) {
            out.append(header_name.clone(), value.clone());
        }
    }
    out
}

fn proxy_response(upstream: reqwest::Response) -> Response {
    let status = upstream.status();
    let headers = upstream.headers().clone();
    let mut response = Response::new(Body::from_stream(upstream.bytes_stream()));
    *response.status_mut() = status;
    let out = response.headers_mut();
    for name in MESSAGING_PROXY_RESPONSE_HEADERS {
        let header_name = HeaderName::from_static(name);
        for value in headers.get_all(*name) {
            out.append(header_name.clone(), value.clone());
        }
    }
    if !out.contains_key(header::CACHE_CONTROL) {
        out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

/// `ANY /api/messaging/{*path}`: bridge-authenticated upstream proxy.
pub async fn forward(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    request: Request,
) -> Response {
    let Some(origin) = messaging_origin_of(&state, request.headers()) else {
        return proxy_error(StatusCode::FORBIDDEN, "bridge origin is not allowed", None);
    };
    if request.method() == Method::OPTIONS {
        return messaging_preflight(&state, request.headers());
    }
    if !state.messaging_rate.allow(addr.ip()) {
        return rate_limited(&origin);
    }
    if !is_forwardable_path(request.uri().path()) {
        return proxy_error(StatusCode::FORBIDDEN, "bridge scope", Some(&origin));
    }
    let Some(token) = bearer_token(request.headers()) else {
        return proxy_error(
            StatusCode::UNAUTHORIZED,
            "bridge token required",
            Some(&origin),
        );
    };
    let Some(store) = &state.replay else {
        return proxy_error(
            StatusCode::UNAUTHORIZED,
            "bridge store unavailable",
            Some(&origin),
        );
    };
    let Ok(binding) = verify_bridge_token(store.as_ref(), token, unix_now(), &origin).await else {
        return proxy_error(
            StatusCode::UNAUTHORIZED,
            "bridge token is not accepted",
            Some(&origin),
        );
    };
    let access_token = match session_guard::access_token(&state, &binding.session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            return proxy_error(
                StatusCode::UNAUTHORIZED,
                "session is not active",
                Some(&origin),
            );
        }
        AccessTokenOutcome::Unavailable => {
            return proxy_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "session refresh unavailable",
                Some(&origin),
            );
        }
    };
    let Some(proxy) = &state.messaging else {
        return proxy_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "messaging proxy is not configured",
            Some(&origin),
        );
    };
    let mut response = match proxy.forward(&access_token, addr.ip(), request).await {
        Ok(response) => response,
        Err(MessagingProxyError::PathNotAllowed) => {
            return proxy_error(StatusCode::FORBIDDEN, "bridge scope", Some(&origin));
        }
        Err(_) => {
            return proxy_error(
                StatusCode::BAD_GATEWAY,
                "flora-api upstream unavailable",
                Some(&origin),
            );
        }
    };
    apply_messaging_cors(&mut response, &origin);
    response
}

fn proxy_error(status: StatusCode, message: &str, origin: Option<&str>) -> Response {
    let mut response = (status, axum::Json(json!({ "error": message }))).into_response();
    if let Some(origin) = origin {
        apply_messaging_cors(&mut response, origin);
    }
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn rate_limited(origin: &str) -> Response {
    let mut response = proxy_error(
        StatusCode::TOO_MANY_REQUESTS,
        "messaging proxy rate limit",
        Some(origin),
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use axum::Router;
    use axum::routing::{any, get, post};
    use ed25519_dalek::SigningKey;
    use http_body_util::BodyExt;
    use tokio_stream::wrappers::ReceiverStream;
    use tower::ServiceExt;

    use super::*;
    use crate::auth_upstream::{
        AuthUpstream, AuthUpstreamError, LoginOutcome, RefreshOutcome, ViewerOutcome,
    };
    use crate::bridge_gate::MESSAGING_PROXY_ALLOW_HEADERS;
    use crate::bridge_token::{BridgeTokenRequest, issue_bridge_token};
    use crate::epoch_check::{
        BoxFuture, EpochCheckResponse, EpochCheckUpstream, UpstreamError, public_router,
    };
    use crate::policy::ShellPolicy;
    use crate::replay_store::{InMemoryReplayStore, ReplayStore};
    use crate::sessions::{MemorySessions, SessionTokens};
    use crate::upstream_context::UpstreamKeyRing;
    use flora_client_api_contracts::{LoginRequest, RefreshRequest};

    const MESSAGING_ORIGIN: &str = "https://messaging.flora-s.net";

    struct NoEpochUpstream;

    impl EpochCheckUpstream for NoEpochUpstream {
        fn check<'a>(
            &'a self,
            _access_token: &'a str,
            _body: &'a [u8],
        ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
            Box::pin(async { Err(UpstreamError::Unavailable) })
        }
    }

    struct RejectedAuth;

    impl AuthUpstream for RejectedAuth {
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
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<(), AuthUpstreamError>> {
            Box::pin(async { Ok(()) })
        }

        fn me<'a>(
            &'a self,
            _access_token: &'a str,
        ) -> BoxFuture<'a, Result<ViewerOutcome, AuthUpstreamError>> {
            Box::pin(async { Ok(ViewerOutcome::Unauthenticated) })
        }
    }

    async fn echo(request: axum::extract::Request) -> axum::Json<serde_json::Value> {
        let headers = request.headers();
        let header = |name: &str| {
            headers
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_string()
        };
        let method = request.method().to_string();
        let uri = request.uri().to_string();
        let authorization = header("authorization");
        let client = header("x-flora-client");
        let xff = header("x-forwarded-for");
        let cookie = headers.get("cookie").is_some();
        let csrf = headers.get("x-flora-csrf").is_some();
        let body_len = request
            .into_body()
            .collect()
            .await
            .map(|body| body.to_bytes().len())
            .unwrap_or_default();
        axum::Json(json!({
            "method": method,
            "uri": uri,
            "authorization": authorization,
            "client": client,
            "xff": xff,
            "cookie": cookie,
            "csrf": csrf,
            "bodyLen": body_len,
        }))
    }

    async fn upload(request: axum::extract::Request) -> axum::Json<serde_json::Value> {
        let received = request
            .into_body()
            .collect()
            .await
            .map(|body| body.to_bytes().len())
            .unwrap_or_default();
        axum::Json(json!({ "received": received }))
    }

    async fn stream() -> Response {
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<bytes::Bytes, std::io::Error>>(2);
        tokio::spawn(async move {
            tx.send(Ok(bytes::Bytes::from_static(b"first"))).await.ok();
            // Longer than the test threshold: a buffering proxy would deliver
            // the first frame only after this pause.
            tokio::time::sleep(Duration::from_millis(800)).await;
            tx.send(Ok(bytes::Bytes::from_static(b"second"))).await.ok();
        });
        Response::builder()
            .header(header::CONTENT_TYPE, "text/plain")
            .body(Body::from_stream(ReceiverStream::new(rx)))
            .expect("stream response")
    }

    async fn headers_route() -> Response {
        Response::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::SET_COOKIE, "__Host-flora_refresh=leak")
            .header(header::LOCATION, "https://evil.example")
            .header("access-control-allow-origin", "*")
            .header("x-request-id", "req-1")
            .body(Body::from(r#"{"ok":true}"#))
            .expect("headers response")
    }

    async fn spawn_stub() -> SocketAddr {
        let app = Router::new()
            .route("/api/messaging/echo", any(echo))
            .route("/api/messaging/upload", post(upload))
            .route("/api/messaging/stream", get(stream))
            .route("/api/messaging/headers", get(headers_route))
            .route(
                "/api/messaging/teapot",
                get(|| async { StatusCode::IM_A_TEAPOT }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("stub addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        addr
    }

    fn keys() -> Arc<UpstreamKeyRing> {
        Arc::new(UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"))
    }

    fn live_sessions() -> Arc<MemorySessions> {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "access-1".to_string(),
                refresh_token: String::new(),
                expires_at: unix_now() + 600,
            },
        );
        sessions
    }

    fn stale_sessions() -> Arc<MemorySessions> {
        let sessions = Arc::new(MemorySessions::new());
        sessions.insert_with_id(
            "session-1",
            SessionTokens {
                access_token: "old-access".to_string(),
                refresh_token: "refresh-1".to_string(),
                expires_at: unix_now() - 10,
            },
        );
        sessions
    }

    fn proxy_state(
        policy: ShellPolicy,
        sessions: Arc<MemorySessions>,
        replay: Arc<dyn ReplayStore>,
        base: &str,
    ) -> ShellState {
        ShellState::new(policy, sessions, Arc::new(NoEpochUpstream), keys())
            .with_replay(replay)
            .with_messaging(Arc::new(MessagingProxy::new(base).expect("proxy")))
    }

    async fn state_with_proxy(addr: SocketAddr) -> (ShellState, Arc<dyn ReplayStore>) {
        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let state = proxy_state(
            ShellPolicy::social(),
            live_sessions(),
            replay.clone(),
            &format!("http://{addr}"),
        );
        (state, replay)
    }

    async fn token_for(replay: &Arc<dyn ReplayStore>, now: i64, random: u8) -> String {
        issue_bridge_token(
            replay.as_ref(),
            &BridgeTokenRequest {
                user_id: "user-1".to_string(),
                session_id: "session-1".to_string(),
                origin: MESSAGING_ORIGIN.to_string(),
            },
            now,
            [random; crate::bridge_token::BRIDGE_TOKEN_BYTES],
        )
        .await
        .expect("bridge token")
        .token
        .as_str()
        .to_string()
    }

    fn proxy_request(
        method: Method,
        uri: &str,
        token: Option<&str>,
    ) -> axum::http::request::Builder {
        let mut builder = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::ORIGIN, MESSAGING_ORIGIN)
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5000))));
        if let Some(token) = token {
            builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
        }
        builder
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

    fn header_of<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
        headers.get(name).and_then(|value| value.to_str().ok())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn request_is_forwarded_with_the_session_bearer_and_cors() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x11).await;

        let request = proxy_request(Method::GET, "/api/messaging/echo?cursor=abc", Some(&token))
            .header("cookie", "__Host-flora_refresh=leak")
            .header("x-flora-csrf", "leak")
            .header("x-flora-client", "web/1.0")
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        let (status, headers, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        let echo: serde_json::Value = serde_json::from_slice(&body).expect("echo json");
        assert_eq!(echo["method"], "GET");
        assert_eq!(echo["uri"], "/api/messaging/echo?cursor=abc");
        assert_eq!(echo["authorization"], "Bearer access-1");
        assert_eq!(echo["client"], "web/1.0");
        assert_eq!(echo["xff"], "127.0.0.1");
        assert_eq!(echo["cookie"], false);
        assert_eq!(echo["csrf"], false);
        assert_eq!(echo["bodyLen"], 0);
        assert_eq!(
            header_of(&headers, "access-control-allow-origin"),
            Some(MESSAGING_ORIGIN)
        );
        assert!(headers.get("access-control-allow-credentials").is_none());
        assert_eq!(
            header_of(&headers, "access-control-allow-methods"),
            Some(crate::bridge_gate::MESSAGING_PROXY_ALLOW_METHODS)
        );
        assert_eq!(header_of(&headers, "cache-control"), Some("no-store"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn delete_bodies_and_head_requests_are_forwarded() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x12).await;
        let router = public_router(state);

        let request = proxy_request(Method::DELETE, "/api/messaging/echo", Some(&token))
            .body(Body::from("x"))
            .expect("request");
        let response = router.clone().oneshot(request).await.expect("response");
        let (status, _, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        let echo: serde_json::Value = serde_json::from_slice(&body).expect("echo json");
        assert_eq!(echo["method"], "DELETE");
        assert_eq!(echo["bodyLen"], 1);

        let request = proxy_request(Method::HEAD, "/api/messaging/teapot", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(request).await.expect("response");
        assert_eq!(response.status(), StatusCode::IM_A_TEAPOT);
        assert!(
            response
                .into_body()
                .collect()
                .await
                .expect("body")
                .to_bytes()
                .is_empty()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn large_uploads_stream_through_the_shell() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x13).await;
        // 2 MiB: far beyond the 64 KiB shell extractor limit, below the 37 MiB
        // messaging body limit; the proxy must not buffer or truncate it.
        let payload = vec![7_u8; 2 * 1024 * 1024];
        let request = proxy_request(Method::POST, "/api/messaging/upload", Some(&token))
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .body(Body::from(payload))
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        let (status, _, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        let upload: serde_json::Value = serde_json::from_slice(&body).expect("upload json");
        assert_eq!(upload["received"], 2 * 1024 * 1024);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn responses_stream_without_buffering() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x14).await;
        let request = proxy_request(Method::GET, "/api/messaging/stream", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(response.headers(), "content-type"),
            Some("text/plain")
        );

        let mut body = response.into_body();
        let started = Instant::now();
        let first = body
            .frame()
            .await
            .expect("first frame")
            .expect("first frame ok")
            .into_data()
            .expect("first data");
        let first_at = started.elapsed();
        assert_eq!(&first[..], b"first");
        assert!(
            first_at < Duration::from_millis(400),
            "first frame arrived too late ({first_at:?}) — looks buffered"
        );
        let rest = body.collect().await.expect("rest").to_bytes();
        assert!(rest.ends_with(b"second"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn upstream_headers_are_allow_listed() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x15).await;
        let request = proxy_request(Method::GET, "/api/messaging/headers", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        let (status, headers, body) = response_body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, br#"{"ok":true}"#);
        assert_eq!(
            header_of(&headers, "content-type"),
            Some("application/json")
        );
        assert_eq!(header_of(&headers, "x-request-id"), Some("req-1"));
        assert!(headers.get(header::SET_COOKIE.as_str()).is_none());
        assert!(headers.get(header::LOCATION.as_str()).is_none());
        assert_eq!(
            header_of(&headers, "access-control-allow-origin"),
            Some(MESSAGING_ORIGIN)
        );
        assert_eq!(header_of(&headers, "cache-control"), Some("no-store"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn foreign_or_missing_origins_are_rejected_without_cors() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x16).await;
        let router = public_router(state);

        let mut foreign = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        foreign.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        let response = router.clone().oneshot(foreign).await.expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(headers.get("access-control-allow-origin").is_none());

        let mut missing = axum::http::Request::builder()
            .method(Method::GET)
            .uri("/api/messaging/echo")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5000))))
            .body(Body::empty())
            .expect("request");
        missing.headers_mut().remove(header::ORIGIN);
        let response = router.oneshot(missing).await.expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn preflight_is_an_allow_list() {
        let addr = spawn_stub().await;
        let (state, _) = state_with_proxy(addr).await;
        let router = public_router(state);

        let allowed = axum::http::Request::builder()
            .method(Method::OPTIONS)
            .uri("/api/messaging/conversations")
            .header(header::ORIGIN, MESSAGING_ORIGIN)
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
            .header(
                header::ACCESS_CONTROL_REQUEST_HEADERS,
                "authorization, content-type, x-flora-client",
            )
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5000))))
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(allowed).await.expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            header_of(&headers, "access-control-allow-headers"),
            Some(MESSAGING_PROXY_ALLOW_HEADERS)
        );
        assert_eq!(
            header_of(&headers, "access-control-allow-methods"),
            Some(crate::bridge_gate::MESSAGING_PROXY_ALLOW_METHODS)
        );
        assert!(headers.get("access-control-allow-credentials").is_none());

        for (method, request_headers) in [
            ("TRACE", None),
            ("POST", Some("x-evil")),
            ("POST", Some("cookie")),
        ] {
            let mut builder = axum::http::Request::builder()
                .method(Method::OPTIONS)
                .uri("/api/messaging/conversations")
                .header(header::ORIGIN, MESSAGING_ORIGIN)
                .header(header::ACCESS_CONTROL_REQUEST_METHOD, method)
                .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 5000))));
            if let Some(request_headers) = request_headers {
                builder = builder.header(header::ACCESS_CONTROL_REQUEST_HEADERS, request_headers);
            }
            let request = builder.body(Body::empty()).expect("request");
            let response = router.clone().oneshot(request).await.expect("response");
            assert_eq!(
                response.status(),
                StatusCode::FORBIDDEN,
                "{method} {request_headers:?}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn bridge_token_failures_fail_closed() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let valid = token_for(&replay, unix_now(), 0x17).await;
        let expired = token_for(&replay, unix_now() - 400, 0x18).await;
        let router = public_router(state);

        // The fixture itself is accepted, so the failures below are real.
        let accepted = proxy_request(Method::GET, "/api/messaging/echo", Some(&valid))
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(accepted).await.expect("response");
        assert_eq!(response.status(), StatusCode::OK);

        let missing = proxy_request(Method::GET, "/api/messaging/echo", None)
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(missing).await.expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            header_of(&headers, "access-control-allow-origin"),
            Some(MESSAGING_ORIGIN)
        );

        for token in ["short", expired.as_str()] {
            let request = proxy_request(Method::GET, "/api/messaging/echo", Some(token))
                .body(Body::empty())
                .expect("request");
            let response = router.clone().oneshot(request).await.expect("response");
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }

        let foreign = issue_bridge_token(
            replay.as_ref(),
            &BridgeTokenRequest {
                user_id: "user-1".to_string(),
                session_id: "session-1".to_string(),
                origin: "https://evil.example".to_string(),
            },
            unix_now(),
            [0x19; crate::bridge_token::BRIDGE_TOKEN_BYTES],
        )
        .await
        .expect("foreign token");
        let request = proxy_request(
            Method::GET,
            "/api/messaging/echo",
            Some(foreign.token.as_str()),
        )
        .body(Body::empty())
        .expect("request");
        let response = router.oneshot(request).await.expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn paths_that_escape_the_scope_are_rejected() {
        let addr = spawn_stub().await;
        let (state, replay) = state_with_proxy(addr).await;
        let token = token_for(&replay, unix_now(), 0x1a).await;
        let router = public_router(state);

        for uri in [
            "/api/messaging/../auth/me",
            "/api/messaging/%2e%2e/auth/me",
            "/api/messaging/..%2fauth",
        ] {
            let request = proxy_request(Method::GET, uri, Some(&token))
                .body(Body::empty())
                .expect("request");
            let response = router.clone().oneshot(request).await.expect("response");
            assert_eq!(response.status(), StatusCode::FORBIDDEN, "{uri}");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn session_refusal_and_unavailability_fail_closed() {
        let addr = spawn_stub().await;
        let base = format!("http://{addr}");

        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let token = token_for(&replay, unix_now(), 0x1b).await;
        let state = proxy_state(
            ShellPolicy::social(),
            Arc::new(MemorySessions::new()),
            replay,
            &base,
        );
        let request = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let token = token_for(&replay, unix_now(), 0x1c).await;
        let state = proxy_state(ShellPolicy::social(), stale_sessions(), replay, &base);
        let request = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let token = token_for(&replay, unix_now(), 0x1d).await;
        let sessions = stale_sessions();
        let state = proxy_state(ShellPolicy::social(), sessions.clone(), replay, &base)
            .with_auth(Arc::new(RejectedAuth));
        let request = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(
            sessions.tokens("session-1").is_none(),
            "a rejected refresh must drop the session"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_proxy_has_its_own_rate_limit() {
        let addr = spawn_stub().await;
        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let token = token_for(&replay, unix_now(), 0x1e).await;
        let mut policy = ShellPolicy::social();
        policy.messaging_proxy_limit_per_minute = 1;
        let state = proxy_state(policy, live_sessions(), replay, &format!("http://{addr}"));
        let router = public_router(state);

        let allowed = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(allowed).await.expect("response");
        assert_eq!(response.status(), StatusCode::OK);

        let limited = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(limited).await.expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(header_of(&headers, "retry-after"), Some("60"));
        assert_eq!(
            header_of(&headers, "access-control-allow-origin"),
            Some(MESSAGING_ORIGIN)
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dead_upstream_is_a_bad_gateway() {
        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let token = token_for(&replay, unix_now(), 0x1f).await;
        let state = proxy_state(
            ShellPolicy::social(),
            live_sessions(),
            replay,
            "http://127.0.0.1:1",
        );
        let request = proxy_request(Method::GET, "/api/messaging/echo", Some(&token))
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        let (status, headers, _) = response_body(response).await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(
            header_of(&headers, "access-control-allow-origin"),
            Some(MESSAGING_ORIGIN)
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_proxy_is_not_mounted_without_its_configuration() {
        let addr = spawn_stub().await;
        let base = format!("http://{addr}");

        // Bridge configured, proxy absent: no route at all.
        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let state = ShellState::new(
            ShellPolicy::social(),
            live_sessions(),
            Arc::new(NoEpochUpstream),
            keys(),
        )
        .with_replay(replay);
        let request = proxy_request(Method::GET, "/api/messaging/echo", None)
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        // Gov has no messaging origin: even a proxy and a store mount nothing.
        let replay: Arc<dyn ReplayStore> = Arc::new(InMemoryReplayStore::new());
        let state = proxy_state(ShellPolicy::gov(), live_sessions(), replay, &base);
        let request = proxy_request(Method::GET, "/api/messaging/echo", None)
            .body(Body::empty())
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn forwardable_paths_are_an_allow_list() {
        assert!(is_forwardable_path("/api/messaging/conversations"));
        assert!(is_forwardable_path(
            "/api/messaging/conversations?cursor=abc&take=20"
        ));
        assert!(is_forwardable_path("/api/messaging/groups/abc/members"));
        assert!(!is_forwardable_path("/api/auth/me"));
        assert!(!is_forwardable_path("/api/messaging"));
        assert!(!is_forwardable_path("/api/messaging/../auth/me"));
        assert!(!is_forwardable_path("/api/messaging/./x"));
        assert!(!is_forwardable_path("/api/messaging/%2E%2E/auth"));
        assert!(!is_forwardable_path("/api/messaging/..%2fauth"));
        assert!(!is_forwardable_path("/api/messaging\\..\\auth"));
        assert!(!is_forwardable_path("/api/messaging/line\nbreak"));
    }

    #[test]
    fn cors_allow_list_covers_every_forwarded_header() {
        for name in MESSAGING_PROXY_REQUEST_HEADERS {
            assert!(
                MESSAGING_PROXY_ALLOW_HEADERS
                    .split(',')
                    .any(|allowed| allowed.trim() == *name),
                "{name} is forwarded but not preflight-allowed"
            );
        }
        assert!(!MESSAGING_PROXY_REQUEST_HEADERS.contains(&"authorization"));
        for forbidden in [
            "cookie",
            "set-cookie",
            "location",
            "x-forwarded-for",
            "host",
        ] {
            assert!(
                !MESSAGING_PROXY_REQUEST_HEADERS.contains(&forbidden)
                    && !MESSAGING_PROXY_RESPONSE_HEADERS.contains(&forbidden),
                "{forbidden} must not cross the proxy"
            );
        }
    }

    #[test]
    fn client_ip_prefers_the_trusted_proxy_headers() {
        let peer: IpAddr = "127.0.0.1".parse().expect("peer");
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip(&headers, peer), peer);

        headers.insert(
            HeaderName::from_static("x-real-ip"),
            HeaderValue::from_static("198.51.100.9"),
        );
        headers.insert(
            HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static("1.1.1.1"),
        );
        assert_eq!(
            client_ip(&headers, peer),
            "198.51.100.9".parse::<IpAddr>().expect("ip")
        );

        headers.insert(
            HeaderName::from_static("x-real-ip"),
            HeaderValue::from_static("not-an-ip"),
        );
        headers.insert(
            HeaderName::from_static("x-forwarded-for"),
            HeaderValue::from_static("1.1.1.1, 203.0.113.7"),
        );
        assert_eq!(
            client_ip(&headers, peer),
            "203.0.113.7".parse::<IpAddr>().expect("ip")
        );
    }

    #[test]
    fn bases_are_absolute_origins() {
        assert_eq!(
            normalize_base("http://127.0.0.1:5290"),
            Some("http://127.0.0.1:5290".to_string())
        );
        assert_eq!(
            normalize_base("https://api.flora-s.net/"),
            Some("https://api.flora-s.net".to_string())
        );
        for bad in [
            "127.0.0.1:5290",
            "http://127.0.0.1:5290/api",
            "http://127.0.0.1:5290?x=1",
            "http://127.0.0.1:5290#x",
            "ftp://127.0.0.1:5290",
            "",
        ] {
            assert_eq!(normalize_base(bad), None, "{bad}");
        }
    }
}
