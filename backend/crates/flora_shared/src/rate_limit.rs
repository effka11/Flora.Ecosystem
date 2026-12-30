//! Fixed-window rate limiter shared by the Flora Social modules
//! (паритет `SocialRateLimitPolicies`: не GCRA).
//!
//! The limiter is HTTP-free: modules key it with their own trusted client-IP
//! helpers. Every instance is bounded to [`FixedWindowLimiter::MAX_BUCKETS`]
//! buckets and fails closed when the map is full, so an arbitrary key stream
//! cannot grow memory without limit.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Process-lifetime fixed-window limiter.
pub struct FixedWindowLimiter {
    permit_limit: u32,
    window: Duration,
    state: Mutex<LimiterState>,
}

struct LimiterState {
    buckets: HashMap<String, (Instant, u32)>,
    last_cleanup: Instant,
}

impl FixedWindowLimiter {
    /// Upper bound of distinct keys kept in one limiter.
    pub const MAX_BUCKETS: usize = 10_000;

    /// Creates a limiter allowing `permit_limit` hits per `window` per key.
    pub fn new(permit_limit: u32, window: Duration) -> Self {
        Self {
            permit_limit,
            window,
            state: Mutex::new(LimiterState {
                buckets: HashMap::new(),
                last_cleanup: Instant::now(),
            }),
        }
    }

    /// Records one hit for `key` and returns `true` when it is allowed.
    pub fn check_and_increment(&self, key: &str) -> bool {
        let now = Instant::now();
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let cleanup_interval = self.window.min(Duration::from_secs(30));
        if now.duration_since(state.last_cleanup) >= cleanup_interval {
            state
                .buckets
                .retain(|_, (start, _)| now.duration_since(*start) < self.window);
            state.last_cleanup = now;
        }
        if !state.buckets.contains_key(key) && state.buckets.len() >= Self::MAX_BUCKETS {
            return false;
        }
        let entry = state.buckets.entry(key.to_string()).or_insert((now, 0));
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
