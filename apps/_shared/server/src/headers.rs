//! Header hygiene at the shell boundary.
//!
//! Client-supplied identity/context headers never reach the upstream, and the
//! browser-facing mutation check requires same-origin Origin/Sec-Fetch-Site plus
//! the double-submit CSRF token.

use http::HeaderMap;

use crate::policy::ShellPolicy;

/// Headers stripped from any client request before it reaches an upstream.
pub const STRIPPED_CLIENT_HEADERS: [&str; 13] = [
    "authorization",
    "cookie",
    "x-flora-render-context",
    "x-flora-upstream-context",
    "x-flora-service-token",
    "forwarded",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-real-ip",
    "host",
    "set-cookie",
    "content-security-policy",
];

/// Removes client-supplied identity/context headers in place.
///
/// Besides the fixed list, any `X-Flora-*` or `X-Forwarded-*` header is
/// dropped: those namespaces belong to the shell and to the proxy in front of
/// it, never to the browser.
pub fn strip_client_identity(headers: &mut HeaderMap) {
    let removed: Vec<http::HeaderName> = headers
        .keys()
        .filter(|name| is_client_identity_header(name.as_str()))
        .cloned()
        .collect();
    for name in removed {
        headers.remove(name);
    }
}

fn is_client_identity_header(name: &str) -> bool {
    STRIPPED_CLIENT_HEADERS.contains(&name)
        || name.starts_with("x-flora-")
        || name.starts_with("x-forwarded-")
}

/// Same-origin check for a browser mutation.
///
/// A request is accepted when it carries an exact `Origin` match or
/// `Sec-Fetch-Site: same-origin`; requests with neither header are rejected.
#[must_use]
pub fn is_same_origin_request(policy: &ShellPolicy, headers: &HeaderMap) -> bool {
    let origin = headers
        .get(http::header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    let fetch_site = headers
        .get("sec-fetch-site")
        .and_then(|value| value.to_str().ok());

    match (origin, fetch_site) {
        (Some(origin), Some(site)) => {
            policy.is_same_origin(origin) && matches!(site, "same-origin" | "none")
        }
        (Some(origin), None) => policy.is_same_origin(origin),
        (None, Some(site)) => site == "same-origin",
        (None, None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;

    fn header(name: &'static str, value: &str) -> (http::HeaderName, HeaderValue) {
        (
            http::HeaderName::from_static(name),
            HeaderValue::from_str(value).expect("value"),
        )
    }

    #[test]
    fn strips_identity_and_context_headers() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            header("authorization", "Bearer user-token"),
            header("cookie", "__Host-flora_refresh=x"),
            header("x-flora-upstream-context", "forged"),
            header("x-flora-render-context", "forged"),
            header("x-flora-service-token", "forged"),
            header("x-flora-anything", "forged"),
            header("x-forwarded-for", "1.2.3.4"),
            header("x-forwarded-server", "evil"),
            header("host", "evil.example"),
            header("accept", "text/html"),
        ] {
            headers.insert(name, value);
        }
        strip_client_identity(&mut headers);
        for name in STRIPPED_CLIENT_HEADERS {
            assert!(headers.get(name).is_none(), "{name}");
        }
        for name in [
            "x-flora-upstream-context",
            "x-flora-render-context",
            "x-flora-service-token",
            "x-flora-anything",
            "x-forwarded-for",
            "x-forwarded-server",
        ] {
            assert!(headers.get(name).is_none(), "{name}");
        }
        assert_eq!(
            headers.get("accept").and_then(|value| value.to_str().ok()),
            Some("text/html")
        );
    }

    #[test]
    fn same_origin_requires_matching_origin_or_fetch_site() {
        let policy = ShellPolicy::social();
        let mut headers = HeaderMap::new();
        assert!(!is_same_origin_request(&policy, &headers));

        headers.insert(
            http::header::ORIGIN,
            HeaderValue::from_static("https://social.flora-s.net"),
        );
        assert!(is_same_origin_request(&policy, &headers));

        headers.insert(
            http::header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert!(!is_same_origin_request(&policy, &headers));

        headers.remove(http::header::ORIGIN);
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        assert!(is_same_origin_request(&policy, &headers));

        headers.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(!is_same_origin_request(&policy, &headers));
    }
}
