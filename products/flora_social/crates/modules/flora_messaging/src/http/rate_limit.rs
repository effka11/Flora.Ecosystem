//! Fixed-window rate limit — паритет `SocialRateLimitPolicies.Upload`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::http::HeaderMap;

pub struct FixedWindowLimiter {
    permit_limit: u32,
    window: Duration,
    buckets: Mutex<HashMap<String, (Instant, u32)>>,
}

impl FixedWindowLimiter {
    pub fn new(permit_limit: u32, window: Duration) -> Self {
        Self {
            permit_limit,
            window,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn check_and_increment(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut map = self.buckets.lock().expect("rate limiter lock");
        map.retain(|_, (start, _)| now.duration_since(*start) < self.window);
        let entry = map.entry(key.to_string()).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.window {
            *entry = (now, 0);
        }
        if entry.1 >= self.permit_limit {
            return false;
        }
        entry.1 += 1;
        true
    }
}

pub fn default_upload_limiter() -> Arc<FixedWindowLimiter> {
    Arc::new(FixedWindowLimiter::new(30, Duration::from_secs(10 * 60)))
}

pub fn client_ip_key(headers: &HeaderMap) -> String {
    if let Some(forwarded) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok())
        && let Some(first) = forwarded.split(',').map(str::trim).find(|s| !s.is_empty())
    {
        return first.to_string();
    }
    "anon".into()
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
    fn client_ip_key_uses_first_forwarded_hop_or_anon() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip_key(&headers), "anon");
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("192.0.2.7, 10.0.0.1"),
        );
        assert_eq!(client_ip_key(&headers), "192.0.2.7");
    }
}
