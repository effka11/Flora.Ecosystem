//! Upstream response-header hygiene for rewritten pages
//! (`web-upstream-trust.md` §2–§3).
//!
//! Next.js never sets browser-facing cookies, CSP, CSRF or cache policy: the
//! shell owns all of them. An upstream response is therefore reduced to a small
//! allowlist of propagated headers, and `Location` is validated against the shell
//! redirect allowlist. A page body that the rewriter accepted gets the shell's own
//! security headers after the rewrite.
//!
//! Fail closed: an illegal `Location` is an error, not a header that silently
//! disappears, so the caller serves maintenance instead of a broken redirect.

use http::{HeaderMap, HeaderName, HeaderValue};
use thiserror::Error;

use crate::csp::{CspError, PERMISSIONS_POLICY, REFERRER_POLICY, content_security_policy};
use crate::policy::ShellPolicy;

/// Upstream response headers the shell propagates.
///
/// `Content-Type` is forwarded for data-plane responses and overwritten for
/// rewritten HTML; `Retry-After` belongs to upstream rate limiting.
pub const PROPAGATED_UPSTREAM_HEADERS: &[&str] = &["content-type", "retry-after", "x-request-id"];

/// Headers removed from every upstream response before anything is forwarded.
///
/// The allowlist above is what enforces this; the list documents the hostile set
/// and is asserted by the tests (`Set-Cookie`/CSP/`Location` strip).
pub const STRIPPED_UPSTREAM_HEADERS: &[&str] = &[
    "accept-ranges",
    "age",
    "alt-svc",
    "cache-control",
    "clear-site-data",
    "content-digest",
    "content-encoding",
    "content-length",
    "content-location",
    "content-md5",
    "content-security-policy",
    "content-security-policy-report-only",
    "cross-origin-embedder-policy",
    "cross-origin-opener-policy",
    "cross-origin-resource-policy",
    "digest",
    "etag",
    "expires",
    "last-modified",
    "link",
    "nel",
    "permissions-policy",
    "pragma",
    "refresh",
    "referrer-policy",
    "report-to",
    "set-cookie",
    "strict-transport-security",
    "transfer-encoding",
    "vary",
    "x-frame-options",
    "x-xss-protection",
];

/// `Cache-Control` for a shell page carrying user data or a form token.
pub const PAGE_CACHE_CONTROL: &str = "no-store";

/// `Vary` for a shell page.
pub const PAGE_VARY: &str = "Cookie";

/// `Content-Type` the shell assigns to rewritten HTML.
pub const PAGE_CONTENT_TYPE: &str = "text/html; charset=utf-8";

/// Redirect-allowlist or header-hygiene failure.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ResponseHeaderError {
    /// The configured origin is not an absolute `http(s)` origin.
    #[error("invalid redirect allowlist origin {0:?}")]
    InvalidAllowlistOrigin(String),
    /// Upstream sent a `Location` outside the allowlist.
    #[error("upstream redirect to {0:?} is not allowed")]
    DisallowedRedirect(String),
}

impl ResponseHeaderError {
    /// HTTP status for the failure: configuration errors are `500`, an upstream
    /// redirect outside the allowlist fails closed as maintenance.
    #[must_use]
    pub const fn status(&self) -> http::StatusCode {
        match self {
            Self::DisallowedRedirect(_) => http::StatusCode::SERVICE_UNAVAILABLE,
            Self::InvalidAllowlistOrigin(_) => http::StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// Origins the shell accepts in an upstream `Location`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedirectAllowlist {
    origins: Vec<String>,
}

impl RedirectAllowlist {
    /// Allowlist seeded with the app's public origin.
    ///
    /// # Errors
    ///
    /// Returns [`ResponseHeaderError::InvalidAllowlistOrigin`] for a malformed
    /// origin.
    pub fn new(origin: impl Into<String>) -> Result<Self, ResponseHeaderError> {
        let origin = normalize_origin(&origin.into())?;
        Ok(Self {
            origins: vec![origin],
        })
    }

    /// Adds another accepted origin (e.g. a second shell origin).
    ///
    /// # Errors
    ///
    /// Returns [`ResponseHeaderError::InvalidAllowlistOrigin`] for a malformed
    /// origin.
    pub fn with_origin(mut self, origin: impl Into<String>) -> Result<Self, ResponseHeaderError> {
        let origin = normalize_origin(&origin.into())?;
        if !self.origins.contains(&origin) {
            self.origins.push(origin);
        }
        Ok(self)
    }

    /// Whether a `Location` value may be forwarded.
    ///
    /// Rooted paths, `#`/`?` references and absolute `http(s)` URLs on an
    /// allowlisted origin pass; protocol-relative (`//host`), userinfo,
    /// backslashes, whitespace and bare relative references do not.
    #[must_use]
    pub fn permits(&self, location: &str) -> bool {
        if location.is_empty()
            || location.trim() != location
            || location.chars().any(char::is_control)
            || location.contains('\\')
        {
            return false;
        }
        if location.starts_with('#') || location.starts_with('?') {
            return true;
        }
        if location.starts_with('/') {
            return !location.starts_with("//");
        }
        let Some((scheme, rest)) = location.split_once("://") else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return false;
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        if authority.is_empty() || authority.contains('@') {
            return false;
        }
        let candidate = format!(
            "{}://{}",
            scheme.to_ascii_lowercase(),
            authority.to_ascii_lowercase()
        );
        self.origins.contains(&candidate)
    }
}

fn normalize_origin(origin: &str) -> Result<String, ResponseHeaderError> {
    let trimmed = origin.trim_end_matches('/');
    let invalid = || ResponseHeaderError::InvalidAllowlistOrigin(origin.to_string());
    if trimmed.chars().any(char::is_control) || trimmed.chars().any(char::is_whitespace) {
        return Err(invalid());
    }
    let Some((scheme, authority)) = trimmed.split_once("://") else {
        return Err(invalid());
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return Err(invalid());
    }
    if authority.is_empty()
        || authority.contains(['/', '?', '#', '@', '\\'])
        || authority.starts_with(':')
    {
        return Err(invalid());
    }
    Ok(format!(
        "{}://{}",
        scheme.to_ascii_lowercase(),
        authority.to_ascii_lowercase()
    ))
}

/// Reduces upstream headers to the browser-safe set and validates `Location`.
///
/// # Errors
///
/// Returns [`ResponseHeaderError::DisallowedRedirect`] when `Location` is outside
/// the allowlist; the caller must not forward the response.
pub fn sanitize_upstream_response_headers(
    headers: &HeaderMap,
    allowlist: &RedirectAllowlist,
) -> Result<HeaderMap, ResponseHeaderError> {
    let mut sanitized = HeaderMap::new();
    let mut location = None;
    for value in headers.get_all(http::header::LOCATION) {
        let raw = value
            .to_str()
            .map_err(|_| ResponseHeaderError::DisallowedRedirect(String::new()))?;
        if !allowlist.permits(raw) {
            return Err(ResponseHeaderError::DisallowedRedirect(raw.to_string()));
        }
        if location.is_none() {
            location = Some(value.clone());
        }
    }
    for (name, value) in headers {
        if name == http::header::LOCATION || STRIPPED_UPSTREAM_HEADERS.contains(&name.as_str()) {
            continue;
        }
        let allowed = PROPAGATED_UPSTREAM_HEADERS
            .iter()
            .any(|allowed| name.as_str().eq_ignore_ascii_case(allowed));
        if allowed {
            sanitized.insert(name.clone(), value.clone());
        }
    }
    if let Some(location) = location {
        sanitized.insert(http::header::LOCATION, location);
    }
    Ok(sanitized)
}

/// Applies the shell's own page headers after a successful rewrite.
///
/// The nonce comes from the shell render, never from upstream. Public/SEO pages
/// keep this `no-store` profile until hash-based CSP and asset hashing land in
/// P4-1b.
///
/// # Errors
///
/// Returns [`CspError`] for a malformed nonce or report group.
pub fn apply_rewritten_page_headers(
    headers: &mut HeaderMap,
    policy: &ShellPolicy,
    nonce: &str,
) -> Result<(), CspError> {
    let csp = content_security_policy(nonce, policy.csp_report_to.as_deref())?;
    insert(headers, http::header::CONTENT_SECURITY_POLICY, &csp);
    insert(headers, http::header::CONTENT_TYPE, PAGE_CONTENT_TYPE);
    insert(headers, http::header::CACHE_CONTROL, PAGE_CACHE_CONTROL);
    insert(headers, http::header::VARY, PAGE_VARY);
    insert(
        headers,
        HeaderName::from_static("permissions-policy"),
        PERMISSIONS_POLICY,
    );
    insert(
        headers,
        HeaderName::from_static("referrer-policy"),
        REFERRER_POLICY,
    );
    insert(
        headers,
        HeaderName::from_static("x-content-type-options"),
        "nosniff",
    );
    insert(
        headers,
        HeaderName::from_static("cross-origin-opener-policy"),
        "same-origin",
    );
    Ok(())
}

fn insert(headers: &mut HeaderMap, name: HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::header::HeaderValue;

    fn upstream_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("content-type", "text/html; charset=utf-8"),
            ("content-language", "en"),
            ("x-request-id", "req-1"),
            ("retry-after", "30"),
            ("cache-control", "public, max-age=86400"),
            ("expires", "Thu, 01 Jan 2099 00:00:00 GMT"),
            ("pragma", "cache"),
            ("vary", "Accept-Encoding"),
            ("age", "10"),
            ("etag", "\"v1\""),
            ("last-modified", "Thu, 01 Jan 2026 00:00:00 GMT"),
            ("content-length", "1234"),
            ("content-encoding", "gzip"),
            ("transfer-encoding", "chunked"),
            ("content-security-policy", "script-src *"),
            ("content-security-policy-report-only", "script-src *"),
            ("set-cookie", "__Host-flora_refresh=admin"),
            ("strict-transport-security", "max-age=0"),
            ("clear-site-data", "\"*\""),
            ("refresh", "0;url=https://evil.example"),
            ("link", "<https://evil.example>; rel=preload"),
            ("x-frame-options", "ALLOWALL"),
            ("cross-origin-opener-policy", "unsafe-none"),
        ] {
            headers.insert(
                HeaderName::from_bytes(name.as_bytes()).expect("name"),
                HeaderValue::from_str(value).expect("value"),
            );
        }
        headers
    }

    fn allowlist() -> RedirectAllowlist {
        RedirectAllowlist::new("https://social.flora-s.net").expect("allowlist")
    }

    #[test]
    fn strips_cookies_csp_cache_and_body_identity() {
        let sanitized =
            sanitize_upstream_response_headers(&upstream_headers(), &allowlist()).expect("headers");
        for stripped in [
            "set-cookie",
            "content-security-policy",
            "content-security-policy-report-only",
            "cache-control",
            "expires",
            "pragma",
            "vary",
            "age",
            "etag",
            "last-modified",
            "content-length",
            "content-encoding",
            "transfer-encoding",
            "strict-transport-security",
            "clear-site-data",
            "refresh",
            "link",
            "x-frame-options",
            "cross-origin-opener-policy",
            "content-language",
        ] {
            assert!(sanitized.get(stripped).is_none(), "{stripped} survived");
        }
        assert_eq!(
            sanitized
                .get("content-type")
                .and_then(|value| value.to_str().ok()),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            sanitized
                .get("x-request-id")
                .and_then(|value| value.to_str().ok()),
            Some("req-1")
        );
        assert_eq!(
            sanitized
                .get("retry-after")
                .and_then(|value| value.to_str().ok()),
            Some("30")
        );
    }

    #[test]
    fn redirect_allowlist_accepts_only_same_origin_targets() {
        let allowlist = allowlist();
        for permitted in [
            "/feed",
            "/feed?page=2",
            "#top",
            "?page=2",
            "https://social.flora-s.net/feed",
            "HTTPS://SOCIAL.FLORA-S.NET/feed",
        ] {
            assert!(allowlist.permits(permitted), "{permitted}");
        }
        for rejected in [
            "",
            " feed",
            "https://evil.example/feed",
            "https://social.flora-s.net.evil.example/",
            "https://user@social.flora-s.net/",
            "//evil.example/feed",
            "/\\evil.example",
            "http://social.flora-s.net/feed",
            "javascript:alert(1)",
            "feed",
            "https://social.flora-s.net\t/feed",
            "\\\\evil.example",
        ] {
            assert!(!allowlist.permits(rejected), "{rejected}");
        }
    }

    #[test]
    fn disallowed_location_fails_closed() {
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::LOCATION,
            HeaderValue::from_static("https://evil.example/"),
        );
        let error = sanitize_upstream_response_headers(&headers, &allowlist()).expect_err("error");
        assert!(matches!(error, ResponseHeaderError::DisallowedRedirect(_)));
        assert_eq!(error.status(), http::StatusCode::SERVICE_UNAVAILABLE);

        headers.insert(http::header::LOCATION, HeaderValue::from_static("/feed"));
        let sanitized =
            sanitize_upstream_response_headers(&headers, &allowlist()).expect("headers");
        assert_eq!(
            sanitized
                .get(http::header::LOCATION)
                .and_then(|value| value.to_str().ok()),
            Some("/feed")
        );
        assert_eq!(
            sanitized.get_all(http::header::LOCATION).iter().count(),
            1,
            "exactly one validated Location may be forwarded"
        );
    }

    #[test]
    fn every_location_value_is_validated() {
        let mut headers = HeaderMap::new();
        headers.append(http::header::LOCATION, HeaderValue::from_static("/feed"));
        headers.append(
            http::header::LOCATION,
            HeaderValue::from_static("https://evil.example/"),
        );
        assert!(matches!(
            sanitize_upstream_response_headers(&headers, &allowlist()),
            Err(ResponseHeaderError::DisallowedRedirect(_))
        ));
    }

    #[test]
    fn allowlist_rejects_malformed_origins() {
        for origin in [
            "social.flora-s.net",
            "ftp://social.flora-s.net",
            "https://social.flora-s.net/path",
            "https://social.flora-s.net?x=1",
            "https://",
            "https://user@social.flora-s.net",
        ] {
            assert!(matches!(
                RedirectAllowlist::new(origin),
                Err(ResponseHeaderError::InvalidAllowlistOrigin(_))
            ));
        }
        assert_eq!(
            ResponseHeaderError::InvalidAllowlistOrigin("x".to_string()).status(),
            http::StatusCode::INTERNAL_SERVER_ERROR
        );
        let allowlist = allowlist()
            .with_origin("https://gov.flora-s.net")
            .expect("second origin");
        assert!(allowlist.permits("https://gov.flora-s.net/x"));
        assert!(!allowlist.permits("https://example.com/x"));
    }

    #[test]
    fn page_headers_carry_shell_csp_and_no_store() {
        let policy = ShellPolicy::social();
        let mut headers = HeaderMap::new();
        apply_rewritten_page_headers(&mut headers, &policy, "0123456789abcdef").expect("headers");
        let csp = headers
            .get(http::header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .expect("csp");
        assert!(csp.contains("'nonce-0123456789abcdef'"));
        assert!(csp.contains("form-action 'self'"));
        assert!(!csp.contains("unsafe-inline"));
        assert_eq!(
            headers
                .get(http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            headers
                .get(http::header::VARY)
                .and_then(|value| value.to_str().ok()),
            Some("Cookie")
        );
        for (name, expected) in [
            ("x-content-type-options", "nosniff"),
            ("cross-origin-opener-policy", "same-origin"),
            ("referrer-policy", REFERRER_POLICY),
            ("permissions-policy", PERMISSIONS_POLICY),
            ("content-type", "text/html; charset=utf-8"),
        ] {
            assert_eq!(
                headers.get(name).and_then(|value| value.to_str().ok()),
                Some(expected),
                "{name}"
            );
        }
        assert_eq!(
            apply_rewritten_page_headers(&mut HeaderMap::new(), &policy, "short"),
            Err(CspError::InvalidNonce)
        );
    }

    #[test]
    fn stripped_list_and_allowlist_do_not_overlap() {
        for name in PROPAGATED_UPSTREAM_HEADERS {
            assert!(
                !STRIPPED_UPSTREAM_HEADERS.contains(name),
                "{name} is both propagated and stripped"
            );
        }
        assert!(STRIPPED_UPSTREAM_HEADERS.contains(&"set-cookie"));
        assert!(STRIPPED_UPSTREAM_HEADERS.contains(&"content-security-policy"));
        assert!(!STRIPPED_UPSTREAM_HEADERS.contains(&"location"));
    }
}
