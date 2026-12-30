//! Fixed-window rate limit — паритет `SocialRateLimitPolicies.Upload`.

use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderMap;

pub use flora_shared::rate_limit::FixedWindowLimiter;

pub fn default_upload_limiter() -> Arc<FixedWindowLimiter> {
    Arc::new(FixedWindowLimiter::new(30, Duration::from_secs(10 * 60)))
}

/// Authenticated messaging mutations (send/typing/read/folders/e2e writes):
/// 120/min per client IP+user.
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
                .next_back()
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
    use axum::http::HeaderValue;

    #[test]
    fn limiter_blocks_after_permit_limit() {
        let limiter = FixedWindowLimiter::new(2, Duration::from_secs(60));
        assert!(limiter.check_and_increment("k"));
        assert!(limiter.check_and_increment("k"));
        assert!(!limiter.check_and_increment("k"));
        assert!(limiter.check_and_increment("other"));
    }

    #[test]
    fn bucket_cap_fails_closed_instead_of_growing_without_bound() {
        let limiter = FixedWindowLimiter::new(2, Duration::from_secs(60));
        for index in 0..FixedWindowLimiter::MAX_BUCKETS {
            assert!(limiter.check_and_increment(&format!("key-{index}")));
        }
        assert!(!limiter.check_and_increment("key-overflow"));
        assert!(limiter.check_and_increment("key-0"));
    }

    #[test]
    fn client_ip_key_uses_trusted_headers_or_anon() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip_key(&headers), "anon");
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("192.0.2.7, 10.0.0.1"),
        );
        assert_eq!(client_ip_key(&headers), "10.0.0.1");
        headers.insert("x-real-ip", HeaderValue::from_static("203.0.113.9"));
        assert_eq!(client_ip_key(&headers), "203.0.113.9");
    }
}
