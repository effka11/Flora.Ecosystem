#![forbid(unsafe_code)]
//! Pure upstream HTTP request helpers for the Rust shell.
//!
//! The shell owns the browser-facing edge and the only path to `flora-api`. This
//! crate builds and validates the internal request envelope; the actual socket
//! I/O lives in `apps/_shared/server` (host adapter). No I/O, no tokens, no
//! business logic here.

use http::{HeaderName, HeaderValue, Method};
use thiserror::Error;

/// Internal `flora-api` route proxied by the shell epoch-check handler.
pub const EPOCH_CHECK_INTERNAL_PATH: &str = "/_internal/fscp/epoch-check";

/// Header carrying the shell service JWT on internal `flora-api` calls.
pub const SERVICE_TOKEN_HEADER: &str = "x-flora-service-token";

/// Upstream response headers the shell may forward to the browser.
pub const FORWARDABLE_RESPONSE_HEADERS: [&str; 5] = [
    "content-type",
    "cache-control",
    "retry-after",
    "x-request-id",
    "x-flora-rate-limit",
];

/// One internal HTTP request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamRequest {
    /// Method.
    pub method: Method,
    /// Absolute URL.
    pub url: String,
    /// Validated headers.
    pub headers: Vec<(HeaderName, HeaderValue)>,
    /// Body bytes.
    pub body: Vec<u8>,
}

impl UpstreamRequest {
    /// Builds a request, validating the URL and headers.
    ///
    /// # Errors
    ///
    /// Returns [`HttpError`] for a malformed base/path or header value.
    pub fn new(
        method: Method,
        url: impl Into<String>,
        headers: Vec<(HeaderName, HeaderValue)>,
        body: Vec<u8>,
    ) -> Result<Self, HttpError> {
        let url = url.into();
        validate_url(&url)?;
        Ok(Self {
            method,
            url,
            headers,
            body,
        })
    }

    /// Reads one header.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&HeaderValue> {
        self.headers
            .iter()
            .find(|(existing, _)| existing.as_str() == name)
            .map(|(_, value)| value)
    }
}

/// Request-build error.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum HttpError {
    /// The base URL is not an absolute `http(s)` URL.
    #[error("invalid base url {0:?}")]
    InvalidBase(String),
    /// The path is not a rooted path or contains control characters.
    #[error("invalid upstream path {0:?}")]
    InvalidPath(String),
    /// The header value is malformed.
    #[error("invalid header value for {0}")]
    InvalidHeader(String),
    /// The access token contains forbidden characters.
    #[error("invalid access token")]
    InvalidToken,
}

/// Joins an absolute base URL and a rooted path.
///
/// # Errors
///
/// Returns [`HttpError`] for a malformed base or path.
pub fn join_url(base: &str, path: &str) -> Result<String, HttpError> {
    let base = base.trim_end_matches('/');
    if base.is_empty() || !(base.starts_with("http://") || base.starts_with("https://")) {
        return Err(HttpError::InvalidBase(base.to_string()));
    }
    if base.chars().any(char::is_control)
        || base.chars().any(char::is_whitespace)
        || base.contains('?')
        || base.contains('#')
    {
        return Err(HttpError::InvalidBase(base.to_string()));
    }
    if !path.starts_with('/')
        || path.starts_with("//")
        || path.chars().any(char::is_control)
        || path.chars().any(char::is_whitespace)
        || has_traversal_path(path)
    {
        return Err(HttpError::InvalidPath(path.to_string()));
    }
    Ok(format!("{base}{path}"))
}

/// Rejects raw and percent-encoded traversal segments (`..`, `%2e%2e`, `%2f`, `%5c`).
/// WHATWG URL parsing treats `%2e` as a dot, so checking raw `..` alone lets
/// `/blog/%2e%2e/api` escape an allowlisted prefix after normalization.
fn has_traversal_path(path: &str) -> bool {
    if path.contains('\\') {
        return true;
    }
    if !path.contains('%') {
        return path
            .split('/')
            .any(|segment| segment == "." || segment == "..");
    }
    path.split('/').any(|segment| {
        let decoded = percent_decode(segment);
        decoded == "." || decoded == ".." || decoded.contains('/') || decoded.contains('\\')
    })
}

fn percent_decode(input: &str) -> String {
    fn hex(value: u8) -> Option<u8> {
        match value {
            b'0'..=b'9' => Some(value - b'0'),
            b'a'..=b'f' => Some(value - b'a' + 10),
            b'A'..=b'F' => Some(value - b'A' + 10),
            _ => None,
        }
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                out.push((hi << 4) | lo);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Builds the `Authorization: Bearer …` header.
///
/// # Errors
///
/// Returns [`HttpError::InvalidToken`] for an empty token or one containing
/// control/whitespace characters; `http` validates the final header value.
pub fn bearer_header(access_token: &str) -> Result<(HeaderName, HeaderValue), HttpError> {
    if access_token.is_empty()
        || access_token
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(HttpError::InvalidToken);
    }
    let value = HeaderValue::from_str(&format!("Bearer {access_token}"))
        .map_err(|_| HttpError::InvalidToken)?;
    Ok((http::header::AUTHORIZATION, value))
}

/// `Content-Type: application/json`.
///
/// # Errors
///
/// The static value is valid by construction; the result is kept fallible for
/// callers that build header lists dynamically.
pub fn json_content_type() -> Result<(HeaderName, HeaderValue), HttpError> {
    Ok((
        http::header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    ))
}

/// Builds the `X-Flora-Service-Token` header.
///
/// # Errors
///
/// Returns [`HttpError::InvalidToken`] for an empty token or one containing
/// control/whitespace characters.
pub fn service_token_header(service_token: &str) -> Result<(HeaderName, HeaderValue), HttpError> {
    if service_token.is_empty()
        || service_token
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(HttpError::InvalidToken);
    }
    let value = HeaderValue::from_str(service_token).map_err(|_| HttpError::InvalidToken)?;
    Ok((HeaderName::from_static(SERVICE_TOKEN_HEADER), value))
}

/// Builds the internal epoch-check request.
///
/// # Errors
///
/// Returns [`HttpError`] for a malformed base URL or token.
pub fn epoch_check_request(
    base: &str,
    access_token: &str,
    body: &[u8],
) -> Result<UpstreamRequest, HttpError> {
    epoch_check_request_with_service(base, access_token, None, body)
}

/// Builds the internal epoch-check request with the shell service identity.
///
/// # Errors
///
/// Returns [`HttpError`] for a malformed base URL or token.
pub fn epoch_check_request_with_service(
    base: &str,
    access_token: &str,
    service_token: Option<&str>,
    body: &[u8],
) -> Result<UpstreamRequest, HttpError> {
    let mut headers = vec![json_content_type()?];
    headers.push(bearer_header(access_token)?);
    if let Some(service_token) = service_token {
        headers.push(service_token_header(service_token)?);
    }
    UpstreamRequest::new(
        Method::POST,
        join_url(base, EPOCH_CHECK_INTERNAL_PATH)?,
        headers,
        body.to_vec(),
    )
}

/// Whether an upstream response header may be forwarded to the browser.
#[must_use]
pub fn forwardable_response_header(name: &str) -> bool {
    FORWARDABLE_RESPONSE_HEADERS
        .iter()
        .any(|allowed| name.eq_ignore_ascii_case(allowed))
}

fn validate_url(url: &str) -> Result<(), HttpError> {
    if !(url.starts_with("http://") || url.starts_with("https://"))
        || url.chars().any(char::is_control)
        || url.chars().any(char::is_whitespace)
    {
        return Err(HttpError::InvalidBase(url.to_string()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_base_and_rooted_path() {
        assert_eq!(
            join_url("http://127.0.0.1:5290/", EPOCH_CHECK_INTERNAL_PATH).expect("join"),
            "http://127.0.0.1:5290/_internal/fscp/epoch-check"
        );
        assert!(matches!(
            join_url("ftp://example.com", "/x"),
            Err(HttpError::InvalidBase(_))
        ));
        assert!(matches!(
            join_url("http://example.com", "x"),
            Err(HttpError::InvalidPath(_))
        ));
        assert!(matches!(
            join_url("http://example.com", "/a/../b"),
            Err(HttpError::InvalidPath(_))
        ));
        for hostile in [
            "/blog/%2e%2e/api/x",
            "/blog/%2E%2E/api/x",
            "/blog/.%2e/api/x",
            "/blog/%2e./api/x",
            "/blog/%2fapi/x",
            "/blog/%5capi/x",
            "/blog/..%2fapi",
            "/blog/a\\..\\api",
            "/blog/./x",
        ] {
            assert!(
                matches!(
                    join_url("http://127.0.0.1:3000", hostile),
                    Err(HttpError::InvalidPath(_))
                ),
                "expected rejection for {hostile}"
            );
        }
        assert!(join_url("http://127.0.0.1:3000", "/blog/2026/ok%20post").is_ok());
    }

    #[test]
    fn bearer_rejects_header_injection() {
        assert!(bearer_header("ok-token").is_ok());
        assert_eq!(bearer_header(""), Err(HttpError::InvalidToken));
        assert_eq!(
            bearer_header("a\r\nX-Injected: 1"),
            Err(HttpError::InvalidToken)
        );
        assert_eq!(bearer_header("a b"), Err(HttpError::InvalidToken));
    }

    #[test]
    fn epoch_check_request_carries_json_and_bearer() {
        let request = epoch_check_request("http://127.0.0.1:5290", "token-1", br#"{"epoch":1}"#)
            .expect("req");
        assert_eq!(request.method, Method::POST);
        assert_eq!(
            request
                .header("authorization")
                .and_then(|value| value.to_str().ok()),
            Some("Bearer token-1")
        );
        assert_eq!(
            request
                .header("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(request.body, br#"{"epoch":1}"#);
        assert!(request.header(SERVICE_TOKEN_HEADER).is_none());
    }

    #[test]
    fn epoch_check_request_carries_the_shell_service_identity() {
        let request = epoch_check_request_with_service(
            "http://127.0.0.1:5290",
            "token-1",
            Some("service.jwt.value"),
            b"{}",
        )
        .expect("req");
        assert_eq!(
            request
                .header(SERVICE_TOKEN_HEADER)
                .and_then(|value| value.to_str().ok()),
            Some("service.jwt.value")
        );
        assert_eq!(
            request
                .header("authorization")
                .and_then(|value| value.to_str().ok()),
            Some("Bearer token-1")
        );
        assert_eq!(service_token_header("a b"), Err(HttpError::InvalidToken));
        assert_eq!(service_token_header(""), Err(HttpError::InvalidToken));
        assert_eq!(
            service_token_header("a\r\nX-Injected: 1"),
            Err(HttpError::InvalidToken)
        );
    }

    #[test]
    fn response_forwarding_is_allowlisted() {
        assert!(forwardable_response_header("Content-Type"));
        assert!(forwardable_response_header("retry-after"));
        assert!(!forwardable_response_header("set-cookie"));
        assert!(!forwardable_response_header("content-security-policy"));
    }
}
