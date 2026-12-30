//! Fixed-window rate limits for the protected notifications reads.

use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;
pub use flora_shared::rate_limit::FixedWindowLimiter;

/// Authenticated inbox list/search: 120/min per client IP+user.
pub fn default_inbox_limiter() -> Arc<FixedWindowLimiter> {
    Arc::new(FixedWindowLimiter::new(120, Duration::from_secs(60)))
}

/// Authenticated notification mutations (read/delete/push-token): 120/min per
/// client IP+user.
pub fn default_write_limiter() -> Arc<FixedWindowLimiter> {
    Arc::new(FixedWindowLimiter::new(120, Duration::from_secs(60)))
}

/// Trusted client IP key: `X-Real-IP` (set by nginx or the shell), else the
/// rightmost `X-Forwarded-For` hop appended by the nearest proxy, else `anon`.
/// Values are bounded to 64 visible ASCII chars so an arbitrary header cannot
/// grow the limiter map keys without limit.
pub fn trusted_client_ip(headers: &HeaderMap) -> Option<String> {
    if let Some(real) = headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| valid_client_key(value))
    {
        return Some(real.to_string());
    }
    headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|forwarded| {
            forwarded
                .split(',')
                .map(str::trim)
                .filter(|hop| valid_client_key(hop))
                .last()
        })
        .map(str::to_string)
}

fn valid_client_key(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && value.chars().all(|ch| ch.is_ascii_graphic())
}

pub fn client_ip_key(headers: &HeaderMap) -> String {
    trusted_client_ip(headers).unwrap_or_else(|| "anon".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_ip_key_prefers_real_ip_then_rightmost_forwarded_hop() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip_key(&headers), "anon");
        headers.insert("x-forwarded-for", "192.0.2.7, 10.0.0.1".parse().unwrap());
        assert_eq!(client_ip_key(&headers), "10.0.0.1");
        headers.insert("x-real-ip", "203.0.113.9".parse().unwrap());
        assert_eq!(client_ip_key(&headers), "203.0.113.9");
    }

    #[test]
    fn inbox_limiter_bounds_repeated_reads() {
        let limiter = default_inbox_limiter();
        for _ in 0..120 {
            assert!(limiter.check_and_increment("inbox:203.0.113.9:user"));
        }
        assert!(!limiter.check_and_increment("inbox:203.0.113.9:user"));
        assert!(limiter.check_and_increment("inbox:203.0.113.9:other"));
    }

    #[test]
    fn write_limiter_bounds_repeated_mutations() {
        let limiter = default_write_limiter();
        for _ in 0..120 {
            assert!(limiter.check_and_increment("write:203.0.113.9:user"));
        }
        assert!(!limiter.check_and_increment("write:203.0.113.9:user"));
    }
}
