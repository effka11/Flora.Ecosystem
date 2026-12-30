//! Header hygiene at the shell boundary.
//!
//! Client-supplied identity/context headers never reach the upstream, and the
//! browser-facing mutation check requires same-origin Origin/Sec-Fetch-Site plus
//! the double-submit CSRF token.

use std::net::IpAddr;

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

/// Resolves the client IP for rate limits and per-IP budgets when the shell runs
/// behind nginx on loopback.
///
/// `X-Real-IP` (overwritten by nginx) and the rightmost parsable `X-Forwarded-For`
/// hop are trusted only when the TCP peer is loopback. A direct non-loopback peer
/// cannot spoof its identity with headers and is keyed by its peer address.
#[must_use]
pub fn client_ip(headers: &HeaderMap, peer: IpAddr) -> IpAddr {
    if !peer.is_loopback() {
        return peer;
    }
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
    fn client_ip_trusts_proxy_headers_only_from_loopback_peer() {
        let loopback: IpAddr = "127.0.0.1".parse().expect("loopback");
        let remote: IpAddr = "203.0.113.5".parse().expect("remote");
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip(&headers, loopback), loopback);
        assert_eq!(client_ip(&headers, remote), remote);

        headers.insert(
            http::HeaderName::from_static("x-real-ip"),
            http::HeaderValue::from_static("198.51.100.9"),
        );
        headers.insert(
            http::HeaderName::from_static("x-forwarded-for"),
            http::HeaderValue::from_static("1.1.1.1"),
        );
        assert_eq!(
            client_ip(&headers, loopback),
            "198.51.100.9".parse::<IpAddr>().expect("ip")
        );
        assert_eq!(
            client_ip(&headers, remote),
            remote,
            "non-loopback peer must not be overridden by headers"
        );

        headers.insert(
            http::HeaderName::from_static("x-real-ip"),
            http::HeaderValue::from_static("not-an-ip"),
        );
        headers.insert(
            http::HeaderName::from_static("x-forwarded-for"),
            http::HeaderValue::from_static("1.1.1.1, 203.0.113.7"),
        );
        assert_eq!(
            client_ip(&headers, loopback),
            "203.0.113.7".parse::<IpAddr>().expect("ip")
        );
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
