//! Residual Next.js render path behind the Rust shell (`next-architecture.md`
//! §9.2, `web-upstream-trust.md` §1–§3).
//!
//! The shell is the front-door: it owns the document skeleton, CSP, cookies and
//! cache policy, while Next.js renders allowlisted public pages as a read-only
//! upstream. This module is the thin composition of the P4-3 pieces —
//! [`crate::upstream_html`], [`crate::upstream_response`],
//! [`crate::kill_switch`] — plus the only I/O the shell needs: a `GET`/`HEAD`
//! fetch of the same path and query string.
//!
//! Safety properties are structural, not best-effort:
//!
//! - a stopped route never calls the upstream ([`UpstreamGate`] runs first);
//! - only `text/html` is accepted for rendering, everything else is maintenance;
//! - the response body is either a static error, the maintenance body or
//!   [`document_skeleton`] around a fragment that passed
//!   [`crate::upstream_html::rewrite_body`]/`verify_sanitized` — no branch
//!   returns upstream bytes directly;
//! - browser identity/context headers are not forwarded, and upstream
//!   `Set-Cookie`/CSP/cache headers never reach the browser;
//! - `Location` is validated against [`RedirectAllowlist`] before forwarding.
//!
//! The path is opt-in: without `SHELL_FRONT_DOOR_*` configuration the public
//! router keeps no front-door fallback and the shell behaves exactly as before.
//! Production cutover, the `/_internal/upstream/*` data plane, streaming and the
//! asset pipeline remain residual (P4-3 live / P6-1, P4-1b).

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, LOCATION, VARY};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use data_encoding::BASE64URL_NOPAD;
use http::header::ALLOW;
use thiserror::Error;

use crate::csp::REFERRER_POLICY;
use crate::epoch_check::BoxFuture;
use crate::headers::strip_client_identity;
use crate::kill_switch::{UpstreamGate, maintenance_response};
use crate::policy::ShellPolicy;
use crate::upstream_html::{
    RewriteLimits, UpstreamHtmlPolicy, is_rewritable_content_type, rewrite_body,
};
use crate::upstream_response::{
    PAGE_VARY, RedirectAllowlist, apply_rewritten_page_headers, sanitize_upstream_response_headers,
};

/// Env var enabling the front door: Next.js upstream base URL.
pub const ENV_FRONT_DOOR_UPSTREAM: &str = "SHELL_FRONT_DOOR_UPSTREAM";

/// Env var: comma-separated public path prefixes the shell may proxy.
pub const ENV_FRONT_DOOR_ROUTES: &str = "SHELL_FRONT_DOOR_ROUTES";

/// Env var: upstream request timeout in seconds.
pub const ENV_FRONT_DOOR_TIMEOUT_SECONDS: &str = "SHELL_FRONT_DOOR_TIMEOUT_SECONDS";

/// Env var: maximum accepted upstream body in bytes.
pub const ENV_FRONT_DOOR_MAX_BODY_BYTES: &str = "SHELL_FRONT_DOOR_MAX_BODY_BYTES";

/// Env var: shell-owned document title for rewritten pages.
pub const ENV_FRONT_DOOR_TITLE: &str = "SHELL_FRONT_DOOR_TITLE";

/// Default upstream request timeout.
pub const DEFAULT_FRONT_DOOR_TIMEOUT_SECONDS: u64 = 5;

/// Default upstream body bound; the rewriter gets the same limit.
pub const DEFAULT_FRONT_DOOR_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Default shell document title.
pub const DEFAULT_FRONT_DOOR_TITLE: &str = "Flora";

/// Element id of the shell-owned content container.
pub const CONTENT_ELEMENT_ID: &str = "flora-content";

/// Client request headers forwarded to the upstream, nothing else.
///
/// The list is deliberately closed: cookies, `Authorization`, `X-Flora-*`,
/// `Forwarded`/`X-Forwarded-*` and `Host` never cross the boundary.
pub const FORWARDED_REQUEST_HEADERS: [&str; 2] = ["accept", "accept-language"];

/// Front-door configuration failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FrontDoorConfigError {
    /// An environment value is not valid UTF-8 or not parseable.
    #[error("invalid {variable} value")]
    InvalidValue {
        /// Variable name.
        variable: &'static str,
    },
    /// The upstream base is not an absolute `http(s)` URL.
    #[error("front door upstream base is not an absolute http(s) URL")]
    InvalidUpstream,
    /// The front door is enabled without a single route prefix.
    #[error("front door needs at least one public route prefix")]
    MissingRoutes,
    /// A route prefix is not a rooted path.
    #[error("invalid front door route prefix {0:?}")]
    InvalidRoute(String),
    /// The timeout must be positive.
    #[error("front door timeout must be positive")]
    InvalidTimeout,
    /// The body bound must be positive.
    #[error("front door max body must be positive")]
    InvalidMaxBody,
    /// The shell public origin cannot seed the redirect allowlist.
    #[error("front door redirect origin: {0}")]
    InvalidOrigin(String),
}

/// Environment-configured front door.
///
/// Construction validates and normalizes everything once, so the request path
/// only matches prefixes and shapes URLs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontDoorConfig {
    upstream_base: String,
    routes: Vec<String>,
    timeout_seconds: u64,
    max_body_bytes: usize,
    title: String,
}

impl FrontDoorConfig {
    /// Builds a validated configuration.
    ///
    /// Route prefixes are normalized (`/blog/` → `/blog`), deduplicated and
    /// ordered longest-first so the most specific prefix owns the kill-switch id.
    ///
    /// # Errors
    ///
    /// Returns [`FrontDoorConfigError`] for a malformed upstream base, route
    /// prefix, timeout or body bound.
    pub fn new(
        upstream_base: impl Into<String>,
        routes: impl IntoIterator<Item = String>,
        timeout_seconds: u64,
        max_body_bytes: usize,
        title: impl Into<String>,
    ) -> Result<Self, FrontDoorConfigError> {
        let upstream_base = upstream_base.into();
        flora_client_http::join_url(&upstream_base, "/")
            .map_err(|_| FrontDoorConfigError::InvalidUpstream)?;
        let routes = normalize_routes(routes)?;
        if timeout_seconds == 0 {
            return Err(FrontDoorConfigError::InvalidTimeout);
        }
        if max_body_bytes == 0 {
            return Err(FrontDoorConfigError::InvalidMaxBody);
        }
        let title = title.into();
        let title = if title.trim().is_empty() {
            DEFAULT_FRONT_DOOR_TITLE.to_string()
        } else {
            title
        };
        Ok(Self {
            upstream_base,
            routes,
            timeout_seconds,
            max_body_bytes,
            title,
        })
    }

    /// Reads the configuration from `SHELL_FRONT_DOOR_*`.
    ///
    /// An absent or blank upstream base means "front door disabled"; any other
    /// missing required value is a startup error.
    ///
    /// # Errors
    ///
    /// Returns [`FrontDoorConfigError`] for an unreadable or invalid value.
    pub fn from_env() -> Result<Option<Self>, FrontDoorConfigError> {
        let Some(base) = env_optional(ENV_FRONT_DOOR_UPSTREAM)? else {
            return Ok(None);
        };
        let base = base.trim().to_string();
        if base.is_empty() {
            return Ok(None);
        }
        let raw_routes = env_optional(ENV_FRONT_DOOR_ROUTES)?.unwrap_or_default();
        let routes = raw_routes
            .split(',')
            .map(str::trim)
            .filter(|route| !route.is_empty())
            .map(str::to_string);
        let timeout_seconds = env_parsed(ENV_FRONT_DOOR_TIMEOUT_SECONDS)?
            .unwrap_or(DEFAULT_FRONT_DOOR_TIMEOUT_SECONDS);
        let max_body_bytes =
            env_parsed(ENV_FRONT_DOOR_MAX_BODY_BYTES)?.unwrap_or(DEFAULT_FRONT_DOOR_MAX_BODY_BYTES);
        let title = env_optional(ENV_FRONT_DOOR_TITLE)?
            .unwrap_or_else(|| DEFAULT_FRONT_DOOR_TITLE.to_string());
        Self::new(base, routes, timeout_seconds, max_body_bytes, title).map(Some)
    }

    /// Upstream base URL.
    #[must_use]
    pub fn upstream_base(&self) -> &str {
        &self.upstream_base
    }

    /// Allowlisted public path prefixes, longest first.
    #[must_use]
    pub fn routes(&self) -> &[String] {
        &self.routes
    }

    /// Upstream request timeout.
    #[must_use]
    pub fn timeout_seconds(&self) -> u64 {
        self.timeout_seconds
    }

    /// Maximum upstream body in bytes.
    #[must_use]
    pub fn max_body_bytes(&self) -> usize {
        self.max_body_bytes
    }

    /// Shell-owned document title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
}

fn env_optional(variable: &'static str) -> Result<Option<String>, FrontDoorConfigError> {
    match std::env::var(variable) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(FrontDoorConfigError::InvalidValue { variable })
        }
    }
}

fn env_parsed<T>(variable: &'static str) -> Result<Option<T>, FrontDoorConfigError>
where
    T: FromStr,
{
    match env_optional(variable)? {
        Some(raw) => raw
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| FrontDoorConfigError::InvalidValue { variable }),
        None => Ok(None),
    }
}

fn normalize_routes(
    routes: impl IntoIterator<Item = String>,
) -> Result<Vec<String>, FrontDoorConfigError> {
    let mut normalized: Vec<String> = Vec::new();
    for raw in routes {
        let route = normalize_route(&raw)?;
        if !normalized.contains(&route) {
            normalized.push(route);
        }
    }
    if normalized.is_empty() {
        return Err(FrontDoorConfigError::MissingRoutes);
    }
    normalized.sort_by_key(|route| std::cmp::Reverse(route.len()));
    Ok(normalized)
}

fn normalize_route(raw: &str) -> Result<String, FrontDoorConfigError> {
    let invalid = || FrontDoorConfigError::InvalidRoute(raw.to_string());
    if !raw.starts_with('/')
        || raw.starts_with("//")
        || raw.chars().any(char::is_control)
        || raw.chars().any(char::is_whitespace)
        || raw.contains(['?', '#', '\\'])
        || raw.split('/').any(|segment| segment == "..")
    {
        return Err(invalid());
    }
    let trimmed = raw.trim_end_matches('/');
    Ok(if trimmed.is_empty() {
        "/".to_string()
    } else {
        trimmed.to_string()
    })
}

/// Upstream fetch failure. Details stay in the shell: the browser sees a
/// generic `502`/`503`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrontDoorUpstreamError {
    /// Transport failure or timeout.
    Unavailable,
    /// Body exceeded the configured bound.
    TooLarge,
}

/// One upstream answer, headers included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontDoorUpstreamResponse {
    /// Upstream status code.
    pub status: u16,
    /// Upstream response headers before any shell filtering.
    pub headers: HeaderMap,
    /// Upstream body bytes.
    pub body: Vec<u8>,
}

/// Transport port: the only place the front door talks to Next.js.
pub trait FrontDoorUpstream: Send + Sync {
    /// Fetches one path (and query string) from the upstream.
    fn fetch<'a>(
        &'a self,
        method: Method,
        url: &'a str,
        headers: HeaderMap,
    ) -> BoxFuture<'a, Result<FrontDoorUpstreamResponse, FrontDoorUpstreamError>>;
}

/// `reqwest` transport used by the thin binaries.
///
/// Redirects are not followed: the shell validates `Location` itself. Proxies
/// are disabled because this hop is a private shell → upstream call.
#[derive(Debug)]
pub struct ReqwestFrontDoorUpstream {
    client: reqwest::Client,
    max_body_bytes: usize,
}

impl ReqwestFrontDoorUpstream {
    /// Builds the transport.
    ///
    /// # Errors
    ///
    /// Returns a `reqwest` error when the client cannot be built.
    pub fn new(timeout: Duration, max_body_bytes: usize) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()?;
        Ok(Self {
            client,
            max_body_bytes,
        })
    }
}

impl FrontDoorUpstream for ReqwestFrontDoorUpstream {
    fn fetch<'a>(
        &'a self,
        method: Method,
        url: &'a str,
        headers: HeaderMap,
    ) -> BoxFuture<'a, Result<FrontDoorUpstreamResponse, FrontDoorUpstreamError>> {
        Box::pin(async move {
            let mut response = self
                .client
                .request(method, url)
                .headers(headers)
                .send()
                .await
                .map_err(|_| FrontDoorUpstreamError::Unavailable)?;
            let status = response.status().as_u16();
            let headers = response.headers().clone();
            if response
                .content_length()
                .is_some_and(|length| length > self.max_body_bytes as u64)
            {
                return Err(FrontDoorUpstreamError::TooLarge);
            }
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| FrontDoorUpstreamError::Unavailable)?
            {
                if body.len() + chunk.len() > self.max_body_bytes {
                    return Err(FrontDoorUpstreamError::TooLarge);
                }
                body.extend_from_slice(&chunk);
            }
            Ok(FrontDoorUpstreamResponse {
                status,
                headers,
                body,
            })
        })
    }
}

/// Shell front-door for residual Next.js pages.
pub struct FrontDoor {
    config: FrontDoorConfig,
    shell: ShellPolicy,
    html: Arc<UpstreamHtmlPolicy>,
    redirects: RedirectAllowlist,
    upstream: Arc<dyn FrontDoorUpstream>,
    gate: Arc<UpstreamGate>,
}

impl FrontDoor {
    /// Builds the front door from validated parts.
    ///
    /// # Errors
    ///
    /// Returns [`FrontDoorConfigError::InvalidOrigin`] when the shell origin
    /// cannot seed the redirect allowlist.
    pub fn new(
        policy: &ShellPolicy,
        config: FrontDoorConfig,
        upstream: Arc<dyn FrontDoorUpstream>,
        gate: Arc<UpstreamGate>,
    ) -> Result<Self, FrontDoorConfigError> {
        let redirects = RedirectAllowlist::new(&policy.public_origin)
            .map_err(|error| FrontDoorConfigError::InvalidOrigin(error.to_string()))?;
        Ok(Self {
            config,
            shell: policy.clone(),
            html: Arc::new(UpstreamHtmlPolicy::shell_default()),
            redirects,
            upstream,
            gate,
        })
    }

    /// Handles one browser request and logs a query-free access line.
    pub async fn render(&self, request: Request) -> Response {
        let method = request.method().clone();
        let uri = request.uri().clone();
        let response = self.route_request(&method, &uri, request.headers()).await;
        eprintln!(
            "{}",
            access_log_line(&method, uri.path(), response.status())
        );
        response
    }

    async fn route_request(&self, method: &Method, uri: &Uri, headers: &HeaderMap) -> Response {
        if !matches!(*method, Method::GET | Method::HEAD) {
            return method_not_allowed();
        }
        let path = uri.path();
        let Some(route) = self.match_route(path) else {
            return not_found();
        };
        if self.gate.decide(route_id(route)).is_maintenance() {
            return maintenance_response();
        }
        let path_and_query = uri
            .path_and_query()
            .map_or(path, axum::http::uri::PathAndQuery::as_str);
        let Ok(url) = flora_client_http::join_url(self.config.upstream_base(), path_and_query)
        else {
            return bad_request();
        };
        let upstream = match self
            .upstream
            .fetch(method.clone(), &url, forward_request_headers(headers))
            .await
        {
            Ok(upstream) => upstream,
            Err(FrontDoorUpstreamError::TooLarge) => return maintenance_response(),
            Err(FrontDoorUpstreamError::Unavailable) => return upstream_unavailable(),
        };
        self.respond(method, upstream)
    }

    fn respond(&self, method: &Method, upstream: FrontDoorUpstreamResponse) -> Response {
        let Ok(upstream_headers) =
            sanitize_upstream_response_headers(&upstream.headers, &self.redirects)
        else {
            return maintenance_response();
        };
        let status = StatusCode::from_u16(upstream.status).unwrap_or(StatusCode::BAD_GATEWAY);
        if status.is_redirection() {
            return redirect_response(status, &upstream_headers);
        }
        let Some(content_type) = upstream_headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
        else {
            return maintenance_response();
        };
        if !is_rewritable_content_type(&content_type) {
            return maintenance_response();
        }
        let Ok(nonce) = csp_nonce() else {
            return maintenance_response();
        };
        let body = if *method == Method::HEAD {
            String::new()
        } else {
            let fragment = match rewrite_body(
                &upstream.body,
                &content_type,
                &self.html,
                RewriteLimits::with_max_input_bytes(self.config.max_body_bytes()),
            ) {
                Ok(fragment) => fragment,
                Err(_) => return maintenance_response(),
            };
            document_skeleton(self.config.title(), &fragment.html)
        };
        let mut response = Response::new(Body::from(body));
        *response.status_mut() = status;
        let headers = response.headers_mut();
        for (name, value) in &upstream_headers {
            if name != CONTENT_TYPE && name != LOCATION {
                headers.insert(name.clone(), value.clone());
            }
        }
        if apply_rewritten_page_headers(headers, &self.shell, &nonce).is_err() {
            return maintenance_response();
        }
        response
    }

    fn match_route<'a>(&'a self, path: &str) -> Option<&'a str> {
        self.config
            .routes()
            .iter()
            .map(String::as_str)
            .find(|prefix| path_matches(prefix, path))
    }
}

fn path_matches(prefix: &str, path: &str) -> bool {
    if prefix == "/" {
        return path.starts_with('/');
    }
    path.strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Kill-switch id for a route prefix: `blog` for `/blog`, `public` for `/`.
#[must_use]
pub fn route_id(prefix: &str) -> &str {
    let id = prefix.trim_matches('/');
    if id.is_empty() { "public" } else { id }
}

fn forward_request_headers(headers: &HeaderMap) -> HeaderMap {
    let mut sanitized = headers.clone();
    strip_client_identity(&mut sanitized);
    let mut forwarded = HeaderMap::new();
    for name in FORWARDED_REQUEST_HEADERS {
        for value in sanitized.get_all(name) {
            forwarded.append(HeaderName::from_static(name), value.clone());
        }
    }
    if !forwarded.contains_key(ACCEPT) {
        forwarded.insert(ACCEPT, HeaderValue::from_static("text/html"));
    }
    forwarded
}

fn csp_nonce() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(BASE64URL_NOPAD.encode(&bytes))
}

/// Shell-owned document skeleton around a sanitized content fragment.
///
/// Upstream `<head>`/`<title>`/`<meta>`/`<link>`/`<script>` are never copied:
/// the skeleton is the only document the browser sees. The response CSP carries
/// the per-response nonce; the skeleton itself has no executable content yet.
#[must_use]
pub fn document_skeleton(title: &str, fragment: &str) -> String {
    format!(
        "<!DOCTYPE html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n\
         </head>\n\
         <body>\n\
         <main id=\"{CONTENT_ELEMENT_ID}\">{fragment}</main>\n\
         </body>\n\
         </html>\n",
        escape_html_text(title)
    )
}

fn escape_html_text(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            _ => escaped.push(character),
        }
    }
    escaped
}

/// Access-log line: method, path without query string and status.
///
/// Headers (cookies, `Authorization`, `X-Flora-*`) and the query string are
/// never part of the line.
#[must_use]
pub fn access_log_line(method: &Method, path: &str, status: StatusCode) -> String {
    let path = path.split(['?', '#']).next().unwrap_or("/");
    let path = if path.is_empty() { "/" } else { path };
    format!("front-door {method} {path} {}", status.as_u16())
}

fn redirect_response(status: StatusCode, upstream_headers: &HeaderMap) -> Response {
    if upstream_headers.get(LOCATION).is_none() {
        return maintenance_response();
    }
    let mut response = Response::new(Body::empty());
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for (name, value) in upstream_headers {
        if name != CONTENT_TYPE {
            headers.insert(name.clone(), value.clone());
        }
    }
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(VARY, HeaderValue::from_static(PAGE_VARY));
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static(REFERRER_POLICY),
    );
    headers.insert(
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    );
    response
}

fn error_response(status: StatusCode, message: &'static str) -> Response {
    let mut response = (status, message).into_response();
    let headers = response.headers_mut();
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "Not found.\n")
}

fn bad_request() -> Response {
    error_response(StatusCode::BAD_REQUEST, "Bad request.\n")
}

fn method_not_allowed() -> Response {
    let mut response = error_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed.\n");
    response
        .headers_mut()
        .insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
    response
}

fn upstream_unavailable() -> Response {
    error_response(StatusCode::BAD_GATEWAY, "Upstream unavailable.\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use axum::Router;
    use axum::extract::State;
    use axum::routing::get;
    use ed25519_dalek::SigningKey;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::epoch_check::{EpochCheckUpstream, SessionStore, ShellState, UpstreamError};
    use crate::upstream_context::UpstreamKeyRing;

    const MAX_BODY: usize = 64 * 1024;

    #[derive(Clone, Debug)]
    struct SeenRequest {
        method: Method,
        uri: String,
        headers: HeaderMap,
    }

    #[derive(Clone, Default)]
    struct StubState {
        seen: Arc<Mutex<Vec<SeenRequest>>>,
    }

    struct StubServer {
        base: String,
        state: StubState,
        handle: tokio::task::JoinHandle<()>,
    }

    impl Drop for StubServer {
        fn drop(&mut self) {
            self.handle.abort();
        }
    }

    impl StubServer {
        fn seen(&self) -> Vec<SeenRequest> {
            self.state.seen.lock().expect("seen").clone()
        }

        fn calls(&self) -> usize {
            self.state.seen.lock().expect("seen").len()
        }
    }

    async fn start_stub() -> StubServer {
        let state = StubState::default();
        let router = stub_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let addr = listener.local_addr().expect("stub addr");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        StubServer {
            base: format!("http://{addr}"),
            state,
            handle,
        }
    }

    async fn record(
        State(state): State<StubState>,
        request: Request,
        next: axum::middleware::Next,
    ) -> Response {
        state.seen.lock().expect("seen").push(SeenRequest {
            method: request.method().clone(),
            uri: request.uri().to_string(),
            headers: request.headers().clone(),
        });
        next.run(request).await
    }

    fn stub_router(state: StubState) -> Router {
        Router::new()
            .route("/blog/post", get(post_page))
            .route("/blog/plain", get(plain_page))
            .route("/blog/mxss", get(mxss_page))
            .route("/blog/headers", get(hostile_headers))
            .route("/blog/json", get(json_answer))
            .route("/blog/large", get(large_answer))
            .route("/blog/redirect-ok", get(redirect_ok))
            .route("/blog/redirect-evil", get(redirect_evil))
            .route("/news/item", get(plain_page))
            .layer(axum::middleware::from_fn_with_state(state.clone(), record))
            .with_state(state)
    }

    fn html_response(body: &'static str) -> impl IntoResponse {
        (
            [(CONTENT_TYPE, "text/html; charset=utf-8")],
            [(
                HeaderName::from_static("x-request-id"),
                HeaderValue::from_static("req-1"),
            )],
            body,
        )
    }

    async fn post_page() -> Response {
        html_response(concat!(
            "<!DOCTYPE html><html><head><title>Upstream</title>",
            "<script>alert(1)</script><link rel=\"preload\" href=\"/x.js\">",
            "<meta http-equiv=\"refresh\" content=\"0;url=https://evil.example\"></head>",
            "<body onload=\"alert(1)\"><main><h1>Post</h1><p id=\"intro\">Hello</p>",
            "<a href=\"/next\">Next</a>",
            "<a href=\"https://social.flora-s.net/abs\">Abs</a>",
            "<a href=\"javascript:alert(1)\">Bad</a>",
            "<img src=\"/i.png\" alt=\"i\" onerror=\"alert(1)\">",
            "<script>alert(2)</script></main></body></html>",
        ))
        .into_response()
    }

    async fn plain_page() -> Response {
        html_response("<p>plain</p>").into_response()
    }

    const MXSS_CORPUS: &str = concat!(
        "<svg><p><style><img src=x onerror=alert(1)></style></p></svg>\n",
        "<math><mtext><table><mglyph><style><!--</style>",
        "<img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">\n",
        "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">\n",
        "<template><script>alert(1)</script></template>\n",
        "<form><math><mtext></form><form><mglyph><style></math>\n",
        "<img src onerror=alert(1)>\n",
        "<iframe srcdoc=\"<script>alert(1)</script>\"></iframe>\n",
        "<meta http-equiv=\"refresh\" content=\"0;url=javascript:alert(1)\">\n",
    );

    async fn mxss_page() -> Response {
        html_response(MXSS_CORPUS).into_response()
    }

    async fn hostile_headers() -> Response {
        let mut response = html_response("<p>hygienic</p>").into_response();
        let headers = response.headers_mut();
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        headers.insert(
            HeaderName::from_static("set-cookie"),
            HeaderValue::from_static("__Host-flora_refresh=admin; Secure; Path=/"),
        );
        headers.insert(
            HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static("script-src *"),
        );
        headers.insert(
            CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=86400"),
        );
        headers.insert(
            HeaderName::from_static("expires"),
            HeaderValue::from_static("Thu, 01 Jan 2099 00:00:00 GMT"),
        );
        headers.insert(VARY, HeaderValue::from_static("Accept-Encoding"));
        response
    }

    async fn json_answer() -> Response {
        (
            [(CONTENT_TYPE, "application/json")],
            r#"{"secret":"upstream-only"}"#,
        )
            .into_response()
    }

    async fn large_answer() -> Response {
        let body = "x".repeat(MAX_BODY * 4);
        ([(CONTENT_TYPE, "text/html; charset=utf-8")], body).into_response()
    }

    async fn redirect_ok() -> Response {
        (StatusCode::FOUND, [(LOCATION, "/login")]).into_response()
    }

    async fn redirect_evil() -> Response {
        (
            StatusCode::FOUND,
            [(LOCATION, "https://evil.example/steal")],
        )
            .into_response()
    }

    struct NoSessions;

    impl SessionStore for NoSessions {
        fn access_token(&self, _session_id: &str) -> Option<String> {
            None
        }
    }

    struct NoUpstream;

    impl EpochCheckUpstream for NoUpstream {
        fn check<'a>(
            &'a self,
            _access_token: &'a str,
            _body: &'a [u8],
        ) -> BoxFuture<'a, Result<crate::epoch_check::EpochCheckResponse, UpstreamError>> {
            Box::pin(async { Err(UpstreamError::Unavailable) })
        }
    }

    fn front_door(
        stub: &StubServer,
        gate: &Arc<UpstreamGate>,
        max_body_bytes: usize,
    ) -> Arc<FrontDoor> {
        let config = FrontDoorConfig::new(
            stub.base.clone(),
            ["/blog".to_string(), "/news".to_string()],
            5,
            max_body_bytes,
            "Test",
        )
        .expect("config");
        let upstream = Arc::new(
            ReqwestFrontDoorUpstream::new(Duration::from_secs(5), max_body_bytes)
                .expect("transport"),
        );
        Arc::new(
            FrontDoor::new(&ShellPolicy::social(), config, upstream, gate.clone())
                .expect("front door"),
        )
    }

    fn router_for(stub: &StubServer, gate: &Arc<UpstreamGate>) -> Router {
        let state = ShellState::new(
            ShellPolicy::social(),
            Arc::new(NoSessions),
            Arc::new(NoUpstream),
            Arc::new(
                UpstreamKeyRing::new("kid-test", SigningKey::from_bytes(&[7_u8; 32]))
                    .expect("ring"),
            ),
        )
        .with_front_door(front_door(stub, gate, MAX_BODY));
        crate::epoch_check::public_router(state)
    }

    fn request(method: Method, uri: &str) -> Request {
        Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::empty())
            .expect("request")
    }

    async fn send(router: &Router, request: Request) -> (StatusCode, HeaderMap, Vec<u8>) {
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("front door response");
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

    fn header(headers: &HeaderMap, name: &str) -> Option<String> {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    #[test]
    fn config_rejects_malformed_routes_and_missing_allowlist() {
        for route in [
            "blog",
            "/blog?x=1",
            "/blog#top",
            "//blog",
            "/blog/../x",
            "/a b",
        ] {
            let error = FrontDoorConfig::new(
                "http://127.0.0.1:3000",
                [route.to_string()],
                5,
                1024,
                "Test",
            )
            .expect_err(route);
            assert!(
                matches!(error, FrontDoorConfigError::InvalidRoute(_)),
                "{route}: {error:?}"
            );
        }
        assert_eq!(
            FrontDoorConfig::new("http://127.0.0.1:3000", Vec::new(), 5, 1024, "Test"),
            Err(FrontDoorConfigError::MissingRoutes)
        );
        assert_eq!(
            FrontDoorConfig::new("ftp://127.0.0.1:3000", ["/a".to_string()], 5, 1024, "Test"),
            Err(FrontDoorConfigError::InvalidUpstream)
        );
        assert_eq!(
            FrontDoorConfig::new("http://127.0.0.1:3000", ["/a".to_string()], 0, 1024, "Test"),
            Err(FrontDoorConfigError::InvalidTimeout)
        );
        assert_eq!(
            FrontDoorConfig::new("http://127.0.0.1:3000", ["/a".to_string()], 5, 0, "Test"),
            Err(FrontDoorConfigError::InvalidMaxBody)
        );
    }

    #[test]
    fn config_normalizes_routes_and_keeps_the_longest_prefix_first() {
        let config = FrontDoorConfig::new(
            "http://127.0.0.1:3000/",
            [
                "/blog/".to_string(),
                "/blog".to_string(),
                "/blog/archive".to_string(),
                "/news".to_string(),
            ],
            5,
            1024,
            " ",
        )
        .expect("config");
        assert_eq!(
            config.routes(),
            ["/blog/archive", "/blog", "/news"].map(str::to_string)
        );
        assert_eq!(config.title(), DEFAULT_FRONT_DOOR_TITLE);
    }

    #[test]
    fn route_matching_respects_segment_boundaries() {
        assert!(path_matches("/blog", "/blog"));
        assert!(path_matches("/blog", "/blog/post"));
        assert!(!path_matches("/blog", "/blogging"));
        assert!(!path_matches("/blog", "/other"));
        assert!(path_matches("/", "/anything"));
        assert_eq!(route_id("/blog"), "blog");
        assert_eq!(route_id("/"), "public");
    }

    #[test]
    fn skeleton_escapes_the_title_and_has_no_upstream_head() {
        let document = document_skeleton("</title><script>alert(1)</script>", "<p>ok</p>");
        assert!(document.starts_with("<!DOCTYPE html>"));
        assert!(document.contains("<main id=\"flora-content\"><p>ok</p></main>"));
        assert!(!document.contains("<script"));
        assert!(!document.contains("</title><"));
    }

    #[test]
    fn access_log_line_never_carries_the_query() {
        assert_eq!(
            access_log_line(&Method::GET, "/blog/post", StatusCode::OK),
            "front-door GET /blog/post 200"
        );
        let line = access_log_line(
            &Method::GET,
            "/blog/post?access_token=secret",
            StatusCode::OK,
        );
        assert!(!line.contains('?'));
        assert!(!line.contains("access_token"));
        assert!(!line.contains("secret"));
    }

    #[tokio::test]
    async fn public_page_is_rewritten_into_the_shell_skeleton() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, headers, body) = send(&router, request(Method::GET, "/blog/post")).await;
        assert_eq!(status, StatusCode::OK);
        let html = String::from_utf8(body).expect("utf8");

        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<main id=\"flora-content\">"));
        assert!(html.contains("<h1>Post</h1>"));
        assert!(html.contains("<p id=\"f-intro\">Hello</p>"));
        assert!(html.contains("<title>Test</title>"));
        assert!(html.contains("rel=\"noreferrer\""));
        assert!(html.contains("href=\"/next\""));
        assert!(!html.contains("<title>Upstream</title>"));
        assert!(!html.contains("<link"));
        assert!(!html.contains("<script"));
        assert!(!html.contains("onload"));
        assert!(!html.contains("onerror"));
        assert!(!html.contains("javascript:"));
        assert!(!html.contains("http-equiv=\"refresh\""));

        assert_eq!(
            header(&headers, "content-type").as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            header(&headers, "cache-control").as_deref(),
            Some("no-store")
        );
        assert_eq!(header(&headers, "vary").as_deref(), Some("Cookie"));
        assert_eq!(
            header(&headers, "x-content-type-options").as_deref(),
            Some("nosniff")
        );
        assert_eq!(
            header(&headers, "cross-origin-opener-policy").as_deref(),
            Some("same-origin")
        );
        assert_eq!(header(&headers, "x-request-id").as_deref(), Some("req-1"));
        let csp = header(&headers, "content-security-policy").expect("csp");
        assert!(csp.contains("'nonce-"), "{csp}");
        assert!(csp.contains("default-src 'self'"), "{csp}");
        assert!(csp.contains("require-trusted-types-for 'script'"), "{csp}");
        assert_eq!(stub.calls(), 1);
    }

    #[tokio::test]
    async fn mxss_corpus_never_reaches_the_browser() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, _headers, body) = send(&router, request(Method::GET, "/blog/mxss")).await;
        assert_eq!(status, StatusCode::OK);
        let html = String::from_utf8(body).expect("utf8").to_ascii_lowercase();
        for forbidden in [
            "<script",
            "<svg",
            "<math",
            "<template",
            "<noscript",
            "<iframe",
            "<style",
            "onerror",
            "javascript:",
            "srcdoc",
            "style=",
            "http-equiv",
        ] {
            assert!(!html.contains(forbidden), "{forbidden} survived: {html}");
        }
    }

    #[tokio::test]
    async fn client_identity_headers_never_reach_the_upstream() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let request = Request::builder()
            .method(Method::GET)
            .uri("/blog/plain")
            .header("cookie", "__Host-flora_refresh=secret")
            .header("authorization", "Bearer user-token")
            .header("x-flora-upstream-context", "forged")
            .header("x-flora-render-context", "forged")
            .header("x-flora-anything", "forged")
            .header("forwarded", "for=1.2.3.4")
            .header("x-forwarded-for", "1.2.3.4")
            .header("x-forwarded-host", "evil.example")
            .header("accept-language", "ru")
            .body(Body::empty())
            .expect("request");
        let (status, _headers, _body) = send(&router, request).await;
        assert_eq!(status, StatusCode::OK);

        let seen = stub.seen();
        assert_eq!(seen.len(), 1);
        let upstream_headers = &seen[0].headers;
        for forbidden in [
            "cookie",
            "authorization",
            "x-flora-upstream-context",
            "x-flora-render-context",
            "x-flora-anything",
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
        ] {
            assert!(
                upstream_headers.get(forbidden).is_none(),
                "{forbidden} reached the upstream"
            );
        }
        assert_eq!(
            upstream_headers
                .get("accept-language")
                .and_then(|value| value.to_str().ok()),
            Some("ru")
        );
        assert_eq!(
            upstream_headers
                .get("accept")
                .and_then(|value| value.to_str().ok()),
            Some("text/html")
        );
    }

    #[tokio::test]
    async fn upstream_cookies_csp_and_cache_are_stripped() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, headers, body) = send(&router, request(Method::GET, "/blog/headers")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(String::from_utf8(body).expect("utf8"), {
            document_skeleton("Test", "<p>hygienic</p>")
        });
        assert!(header(&headers, "set-cookie").is_none());
        assert!(header(&headers, "expires").is_none());
        assert_eq!(
            header(&headers, "cache-control").as_deref(),
            Some("no-store")
        );
        assert_eq!(header(&headers, "vary").as_deref(), Some("Cookie"));
        let csp = header(&headers, "content-security-policy").expect("csp");
        assert!(!csp.contains("script-src *"), "{csp}");
        assert!(csp.contains("'nonce-"), "{csp}");
    }

    #[tokio::test]
    async fn allowlisted_upstream_redirect_is_forwarded() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, headers, body) =
            send(&router, request(Method::GET, "/blog/redirect-ok")).await;
        assert_eq!(status, StatusCode::FOUND);
        assert!(body.is_empty());
        assert_eq!(header(&headers, "location").as_deref(), Some("/login"));
        assert_eq!(
            header(&headers, "cache-control").as_deref(),
            Some("no-store")
        );
        assert_eq!(header(&headers, "vary").as_deref(), Some("Cookie"));
        assert_eq!(
            header(&headers, "x-content-type-options").as_deref(),
            Some("nosniff")
        );
    }

    #[tokio::test]
    async fn foreign_upstream_redirect_fails_closed() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, headers, body) =
            send(&router, request(Method::GET, "/blog/redirect-evil")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(header(&headers, "location").is_none());
        let text = String::from_utf8(body).expect("utf8");
        assert_eq!(text, crate::kill_switch::MAINTENANCE_BODY);
        assert!(!text.contains("evil.example"));
    }

    #[tokio::test]
    async fn kill_switch_stops_one_route_without_calling_the_upstream() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);
        gate.set_route_enabled("blog", false).expect("route");

        let (status, headers, body) = send(&router, request(Method::GET, "/blog/post")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header(&headers, "cache-control").as_deref(),
            Some("no-store")
        );
        assert_eq!(String::from_utf8(body).expect("utf8"), {
            crate::kill_switch::MAINTENANCE_BODY.to_string()
        });
        assert_eq!(stub.calls(), 0, "a stopped route reached the upstream");

        let (status, _headers, _body) = send(&router, request(Method::GET, "/news/item")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(stub.calls(), 1);
    }

    #[tokio::test]
    async fn global_kill_switch_stops_every_route() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);
        gate.disable_all();

        for path in ["/blog/post", "/blog/plain", "/news/item"] {
            let (status, _headers, _body) = send(&router, request(Method::GET, path)).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
        }
        assert_eq!(stub.calls(), 0);

        gate.enable_all();
        let (status, _headers, _body) = send(&router, request(Method::GET, "/blog/plain")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(stub.calls(), 1);
    }

    #[tokio::test]
    async fn upstream_unavailable_is_a_generic_bad_gateway() {
        let probe = std::net::TcpListener::bind("127.0.0.1:0").expect("probe");
        let address = probe.local_addr().expect("address");
        drop(probe);

        let config = FrontDoorConfig::new(
            format!("http://{address}"),
            ["/blog".to_string()],
            2,
            1024,
            "Test",
        )
        .expect("config");
        let upstream = Arc::new(
            ReqwestFrontDoorUpstream::new(Duration::from_secs(2), 1024).expect("transport"),
        );
        let front_door = Arc::new(
            FrontDoor::new(
                &ShellPolicy::social(),
                config,
                upstream,
                Arc::new(UpstreamGate::new()),
            )
            .expect("front door"),
        );
        let state = ShellState::new(
            ShellPolicy::social(),
            Arc::new(NoSessions),
            Arc::new(NoUpstream),
            Arc::new(
                UpstreamKeyRing::new("kid-test", SigningKey::from_bytes(&[7_u8; 32]))
                    .expect("ring"),
            ),
        )
        .with_front_door(front_door);

        let (status, headers, body) = send(
            &crate::epoch_check::public_router(state),
            request(Method::GET, "/blog/post"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(
            header(&headers, "cache-control").as_deref(),
            Some("no-store")
        );
        let text = String::from_utf8(body).expect("utf8");
        assert_eq!(text, "Upstream unavailable.\n");
        assert!(!text.contains("refused"), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
    }

    #[tokio::test]
    async fn oversize_and_unsupported_content_types_fail_closed() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, _headers, _body) = send(&router, request(Method::GET, "/blog/large")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

        let (status, _headers, body) = send(&router, request(Method::GET, "/blog/json")).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        let text = String::from_utf8(body).expect("utf8");
        assert_eq!(text, crate::kill_switch::MAINTENANCE_BODY);
        assert!(!text.contains("secret"));
    }

    #[tokio::test]
    async fn mutations_and_unknown_paths_never_reach_the_upstream() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, headers, _body) = send(&router, request(Method::POST, "/blog/post")).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(header(&headers, "allow").as_deref(), Some("GET, HEAD"));

        for method in [Method::PUT, Method::DELETE, Method::PATCH] {
            let (status, _headers, _body) =
                send(&router, request(method.clone(), "/blog/post")).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
        }

        let (status, _headers, _body) = send(&router, request(Method::GET, "/private/x")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _headers, _body) = send(&router, request(Method::GET, "/blogging")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        assert_eq!(stub.calls(), 0, "a rejected path reached the upstream");
    }

    #[tokio::test]
    async fn head_returns_page_headers_without_a_body() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, headers, body) = send(&router, request(Method::HEAD, "/blog/post")).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.is_empty());
        assert_eq!(
            header(&headers, "content-type").as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert!(header(&headers, "content-security-policy").is_some());
        let seen = stub.seen();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].method, Method::HEAD);
    }

    #[tokio::test]
    async fn query_string_is_forwarded_and_not_logged() {
        let stub = start_stub().await;
        let gate = Arc::new(UpstreamGate::new());
        let router = router_for(&stub, &gate);

        let (status, _headers, body) = send(
            &router,
            request(Method::GET, "/blog/plain?page=2&access_token=secret"),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let html = String::from_utf8(body).expect("utf8");
        assert!(!html.contains("secret"));
        let seen = stub.seen();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].uri, "/blog/plain?page=2&access_token=secret");

        let line = access_log_line(
            &Method::GET,
            "/blog/plain?page=2&access_token=secret",
            status,
        );
        assert!(!line.contains('?'));
        assert!(!line.contains("secret"));
        assert!(!line.contains("access_token"));
    }
}
