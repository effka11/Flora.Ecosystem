//! Public read-only media proxy (`flora-api` static images).
//!
//! The shell renders browser-facing media URLs (`/api/auth/avatar/{uuid}`,
//! post images and videos) on its own origin. In production nginx owns `/api/*`,
//! but local dev serves only the shell, so these public reads would 404. This
//! module forwards a narrow GET/HEAD allow-list to `flora-api` without cookies,
//! authorization or request headers. It is a pass-through, not a tunnel.

use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::epoch_check::ShellState;

/// Connect timeout for one media hop.
pub const MEDIA_PROXY_CONNECT_TIMEOUT_SECONDS: u64 = 5;
/// Idle read timeout between body chunks; the total stream may be longer
/// (video responses must not be cut off by a wall-clock cap).
pub const MEDIA_PROXY_READ_TIMEOUT_SECONDS: u64 = 20;
/// Longest accepted `Range` header forwarded to the upstream.
const MAX_RANGE_HEADER_LEN: usize = 64;
/// Longest accepted `If-Range` header forwarded to the upstream.
const MAX_IF_RANGE_HEADER_LEN: usize = 128;

/// Upstream response headers copied back to the browser.
pub const MEDIA_PROXY_RESPONSE_HEADERS: &[&str] = &[
    "accept-ranges",
    "cache-control",
    "content-length",
    "content-range",
    "content-type",
    "etag",
    "last-modified",
];

/// Public media proxy for one `flora-api` base.
#[derive(Clone)]
pub struct MediaProxy {
    client: reqwest::Client,
    base: String,
}

impl std::fmt::Debug for MediaProxy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MediaProxy")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl MediaProxy {
    /// Builds the proxy for one absolute `http(s)` base.
    ///
    /// # Errors
    ///
    /// Returns `None` for a non-origin base or a client that cannot be built.
    pub fn new(base: &str) -> Option<Self> {
        let base = crate::messaging_proxy::normalize_base(base)?;
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(MEDIA_PROXY_CONNECT_TIMEOUT_SECONDS))
            .read_timeout(Duration::from_secs(MEDIA_PROXY_READ_TIMEOUT_SECONDS))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .ok()?;
        Some(Self { client, base })
    }

    /// Fetches one allow-listed public media path.
    pub async fn fetch(
        &self,
        target: &str,
        method: Method,
        range: Option<&str>,
        if_range: Option<&str>,
    ) -> Result<reqwest::Response, reqwest::Error> {
        let mut request = self
            .client
            .request(method, format!("{}{target}", self.base));
        if let Some(range) = range {
            request = request.header(header::RANGE.as_str(), range);
        }
        if let Some(if_range) = if_range {
            request = request.header(header::IF_RANGE.as_str(), if_range);
        }
        request.send().await
    }
}

/// Exact GET/HEAD allow-list for public media reads.
#[must_use]
pub fn is_forwardable_path(target: &str) -> bool {
    if target
        .chars()
        .any(|ch| ch.is_control() || ch == '\\' || ch == '#' || ch == '%')
    {
        return false;
    }
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (target, None),
    };
    if query.is_some_and(|query| !matches!(query, "fmt=fri" | "fmt=png")) {
        return false;
    }
    let (rest, allows_poster) = if let Some(rest) = path.strip_prefix("/api/auth/avatar/") {
        (rest, false)
    } else if let Some(rest) = path.strip_prefix("/api/auth/posts/images/") {
        (rest, false)
    } else if let Some(rest) = path.strip_prefix("/api/auth/posts/videos/") {
        (rest, true)
    } else {
        return false;
    };
    let mut segments = rest.split('/');
    let Some(id) = segments.next() else {
        return false;
    };
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return false;
    }
    match segments.next() {
        None => true,
        Some("poster") if allows_poster => segments.next().is_none(),
        Some(_) => false,
    }
}

/// `Range` values accepted for forwarding: one or more `bytes=` ranges over
/// ASCII digits, `-`, `,` and spaces, bounded in length.
#[must_use]
pub fn is_valid_range_header(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_RANGE_HEADER_LEN {
        return false;
    }
    let Some(spec) = value.strip_prefix("bytes=") else {
        return false;
    };
    !spec.is_empty()
        && spec
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '-' | ',' | ' '))
}

/// `If-Range` values accepted for forwarding: bounded visible ASCII without
/// control characters.
#[must_use]
pub fn is_valid_if_range_header(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_IF_RANGE_HEADER_LEN
        && value.chars().all(|ch| ch.is_ascii_graphic() || ch == ' ')
}

/// `GET/HEAD /api/auth/{*path}`: public media allow-list.
pub async fn forward(State(state): State<ShellState>, request: Request) -> Response {
    let method = request.method().clone();
    if !matches!(method, Method::GET | Method::HEAD) {
        return (StatusCode::METHOD_NOT_ALLOWED, "method not allowed").into_response();
    }
    let target = request
        .uri()
        .path_and_query()
        .map_or("/", axum::http::uri::PathAndQuery::as_str);
    if !is_forwardable_path(target) {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    }
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_range_header(value))
        .map(str::to_owned);
    let if_range = request
        .headers()
        .get(header::IF_RANGE)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_if_range_header(value))
        .map(str::to_owned);
    let Some(proxy) = state.media.as_ref() else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let upstream = match proxy
        .fetch(target, method, range.as_deref(), if_range.as_deref())
        .await
    {
        Ok(response) => response,
        Err(_) => return (StatusCode::BAD_GATEWAY, "media upstream unavailable").into_response(),
    };
    let status = upstream.status();
    let headers = upstream.headers().clone();
    let mut response = Response::new(Body::from_stream(upstream.bytes_stream()));
    *response.status_mut() = status;
    let out = response.headers_mut();
    for name in MEDIA_PROXY_RESPONSE_HEADERS {
        let header_name = axum::http::HeaderName::from_static(name);
        for value in headers.get_all(*name) {
            out.append(header_name.clone(), value.clone());
        }
    }
    if !out.contains_key(header::CACHE_CONTROL) {
        out.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    // Media responses must never be sniffed/interpreted as a document on the shell origin.
    out.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    out.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_list_covers_only_public_media_shapes() {
        for allowed in [
            "/api/auth/avatar/0191a000-0000-7000-8000-0000000000b1?fmt=fri",
            "/api/auth/avatar/avatar-1",
            "/api/auth/avatar/avatar-1?fmt=png",
            "/api/auth/posts/images/0191a000-0000-7000-8000-0000000000b1?fmt=fri",
            "/api/auth/posts/images/0191a000-0000-7000-8000-0000000000b1?fmt=png",
            "/api/auth/posts/videos/0191a000-0000-7000-8000-0000000000b1",
            "/api/auth/posts/videos/0191a000-0000-7000-8000-0000000000b1/poster",
            "/api/auth/posts/videos/0191a000-0000-7000-8000-0000000000b1/poster?fmt=png",
        ] {
            assert!(is_forwardable_path(allowed), "{allowed}");
        }
        for rejected in [
            "/api/auth/me",
            "/api/auth/profile",
            "/api/auth/avatar/",
            "/api/auth/avatar/../me",
            "/api/auth/avatar/a%2Fb",
            "/api/auth/avatar/a/b",
            "/api/auth/avatar/",
            "/api/auth/posts/images/",
            "/api/auth/posts/images/x/poster",
            "/api/auth/posts/videos/x/other",
            "/api/auth/avatar/x?fmt=svg",
            "/api/auth/avatar/x?next=1",
            "/api/messaging/conversations",
        ] {
            assert!(!is_forwardable_path(rejected), "{rejected}");
        }
    }

    #[test]
    fn base_must_be_an_origin() {
        assert!(MediaProxy::new("http://127.0.0.1:5290").is_some());
        assert!(MediaProxy::new("http://127.0.0.1:5290/api").is_none());
        assert!(MediaProxy::new("ftp://127.0.0.1:5290").is_none());
    }

    #[test]
    fn range_headers_are_validated_before_forwarding() {
        for allowed in ["bytes=0-1023", "bytes=0-", "bytes=-500", "bytes=0-1, 4-5"] {
            assert!(is_valid_range_header(allowed), "{allowed}");
        }
        for rejected in ["", "bytes=", "items=0-1", "bytes=0-1\r\n", "bytes=abc"] {
            assert!(!is_valid_range_header(rejected), "{rejected}");
        }
        assert!(!is_valid_range_header(&format!("bytes={}", "1".repeat(80))));

        assert!(is_valid_if_range_header("\"etag-1\""));
        assert!(is_valid_if_range_header("Wed, 21 Oct 2026 07:28:00 GMT"));
        assert!(!is_valid_if_range_header(""));
        assert!(!is_valid_if_range_header(&"a".repeat(129)));
    }
}
