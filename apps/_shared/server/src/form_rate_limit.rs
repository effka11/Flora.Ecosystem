//! Anonymous no-JS form rate limit (P0-D11).
//!
//! The rate limit is a fixed window per IP **and** per route, stored through
//! the shell [`ReplayStore`] so every shell instance shares one counter when
//! the Redis adapter is in use. Each window is a separate hashed `rate:` key:
//! the window is aligned to its own boundary and its TTL is the time left in
//! that window, so a counter resets without a sweeper.
//!
//! An unavailable store is [`FormRateDecision::Unavailable`]: the caller must
//! answer `503` and must not execute the mutation. Over-limit requests are
//! [`FormRateDecision::Limited`] with the seconds left in the exceeded window.
//!
//! Limits are operational, not contract values: the defaults are
//! [`FORM_RATE_LIMIT_PER_MINUTE`] and [`FORM_RATE_LIMIT_PER_DAY`] per IP+route
//! and can be overridden through [`crate::policy::ShellPolicy`].
//!
//! Intended submission order (P0-D11): rate limit and
//! [`crate::no_js_form::verify_submission_timing`] → token verification →
//! idempotency/consume gate → execute.

use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use http::StatusCode;
use thiserror::Error;

use crate::replay_store::{ReplayKey, ReplayStore};

/// Default requests allowed per IP+route in a one-minute window.
pub const FORM_RATE_LIMIT_PER_MINUTE: u32 = 10;

/// Default requests allowed per IP+route in a one-day window.
pub const FORM_RATE_LIMIT_PER_DAY: u32 = 100;

/// Width of the minute window, seconds.
pub const FORM_RATE_MINUTE_WINDOW_SECONDS: i64 = 60;

/// Width of the day window, seconds.
pub const FORM_RATE_DAY_WINDOW_SECONDS: i64 = 86_400;

/// Operational limits for the anonymous form rate limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormRateLimitConfig {
    /// Requests allowed per IP+route in a one-minute window.
    pub per_minute: u32,
    /// Requests allowed per IP+route in a one-day window.
    pub per_day: u32,
}

impl Default for FormRateLimitConfig {
    fn default() -> Self {
        Self {
            per_minute: FORM_RATE_LIMIT_PER_MINUTE,
            per_day: FORM_RATE_LIMIT_PER_DAY,
        }
    }
}

impl FormRateLimitConfig {
    /// Validated operational limits.
    ///
    /// # Errors
    ///
    /// Returns [`FormRateLimitConfigError`] when a limit is zero, which would
    /// silently disable the anonymous form instead of limiting it.
    pub fn new(per_minute: u32, per_day: u32) -> Result<Self, FormRateLimitConfigError> {
        let config = Self {
            per_minute,
            per_day,
        };
        config.validate()?;
        Ok(config)
    }

    /// Checks that both limits are positive.
    ///
    /// # Errors
    ///
    /// Returns [`FormRateLimitConfigError`] for a zero limit.
    pub fn validate(self) -> Result<(), FormRateLimitConfigError> {
        if self.per_minute == 0 {
            return Err(FormRateLimitConfigError::ZeroPerMinute);
        }
        if self.per_day == 0 {
            return Err(FormRateLimitConfigError::ZeroPerDay);
        }
        Ok(())
    }
}

/// Invalid operational rate-limit configuration.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FormRateLimitConfigError {
    /// The per-minute limit is zero.
    #[error("form rate limit per minute must be positive")]
    ZeroPerMinute,
    /// The per-day limit is zero.
    #[error("form rate limit per day must be positive")]
    ZeroPerDay,
}

/// Outcome of one anonymous form admission check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormRateDecision {
    /// The request is inside both windows.
    Allow,
    /// The request exceeded a window; wait `retry_after_seconds` and retry.
    Limited {
        /// Seconds left in the exceeded window.
        retry_after_seconds: u32,
    },
    /// The counter store is unavailable; fail closed and do not execute.
    Unavailable,
}

impl FormRateDecision {
    /// HTTP status, or `None` when the caller may continue.
    #[must_use]
    pub const fn status(self) -> Option<StatusCode> {
        match self {
            Self::Allow => None,
            Self::Limited { .. } => Some(StatusCode::TOO_MANY_REQUESTS),
            Self::Unavailable => Some(StatusCode::SERVICE_UNAVAILABLE),
        }
    }

    /// `Retry-After` value for a limited request.
    #[must_use]
    pub const fn retry_after_seconds(self) -> Option<u32> {
        match self {
            Self::Limited {
                retry_after_seconds,
            } => Some(retry_after_seconds),
            _ => None,
        }
    }
}

/// Fixed-window anonymous form limiter over a [`ReplayStore`].
pub struct FormRateLimiter<S: ReplayStore> {
    store: Arc<S>,
    config: FormRateLimitConfig,
}

impl<S: ReplayStore> FormRateLimiter<S> {
    /// Limiter with validated operational limits.
    ///
    /// # Errors
    ///
    /// Returns [`FormRateLimitConfigError`] for a zero limit.
    pub fn new(
        store: Arc<S>,
        config: FormRateLimitConfig,
    ) -> Result<Self, FormRateLimitConfigError> {
        config.validate()?;
        Ok(Self { store, config })
    }

    /// Configured limits.
    #[must_use]
    pub const fn config(&self) -> FormRateLimitConfig {
        self.config
    }

    /// Counts one submission attempt for `ip` + `route` and decides.
    ///
    /// `now` is unix seconds (`crate::service_jwt::unix_now`). The minute and
    /// day windows are counted independently; the request is limited when
    /// either window is exceeded. A store failure is always
    /// [`FormRateDecision::Unavailable`].
    pub async fn check(&self, ip: IpAddr, route: &str, now: i64) -> FormRateDecision {
        let ip = ip.to_string();
        let minute = RateWindow::new(now, FORM_RATE_MINUTE_WINDOW_SECONDS, "minute");
        let day = RateWindow::new(now, FORM_RATE_DAY_WINDOW_SECONDS, "day");
        let minute_count = match self
            .store
            .increment_with_ttl(
                &ReplayKey::rate(&ip, route, &minute.key),
                Duration::from_secs(minute.ttl_seconds),
            )
            .await
        {
            Ok(count) => count,
            Err(_) => return FormRateDecision::Unavailable,
        };
        let day_count = match self
            .store
            .increment_with_ttl(
                &ReplayKey::rate(&ip, route, &day.key),
                Duration::from_secs(day.ttl_seconds),
            )
            .await
        {
            Ok(count) => count,
            Err(_) => return FormRateDecision::Unavailable,
        };
        if minute_count > u64::from(self.config.per_minute) {
            return FormRateDecision::Limited {
                retry_after_seconds: minute.retry_after_seconds,
            };
        }
        if day_count > u64::from(self.config.per_day) {
            return FormRateDecision::Limited {
                retry_after_seconds: day.retry_after_seconds,
            };
        }
        FormRateDecision::Allow
    }
}

impl<S: ReplayStore> fmt::Debug for FormRateLimiter<S> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FormRateLimiter")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

/// One fixed window: a boundary-aligned key plus the time left in it.
struct RateWindow {
    key: String,
    ttl_seconds: u64,
    retry_after_seconds: u32,
}

impl RateWindow {
    fn new(now: i64, width_seconds: i64, name: &str) -> Self {
        let bucket = now.div_euclid(width_seconds);
        let remaining = (width_seconds - now.rem_euclid(width_seconds)).max(1);
        Self {
            key: format!("{name}:{bucket}"),
            ttl_seconds: u64::try_from(remaining).unwrap_or(1),
            retry_after_seconds: u32::try_from(remaining).unwrap_or(u32::MAX),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay_store::{
        InMemoryReplayStore, ManualClock, ReplayKey, ReplayStoreError, StoreFuture,
    };

    type Store = InMemoryReplayStore<ManualClock>;

    fn store() -> Arc<Store> {
        Arc::new(InMemoryReplayStore::with_clock(ManualClock::new(0)))
    }

    fn limiter(store: Arc<Store>, per_minute: u32, per_day: u32) -> FormRateLimiter<Store> {
        FormRateLimiter::new(
            store,
            FormRateLimitConfig::new(per_minute, per_day).expect("config"),
        )
        .expect("limiter")
    }

    fn ip(last: u8) -> IpAddr {
        IpAddr::from([203, 0, 113, last])
    }

    #[tokio::test]
    async fn minute_limit_rejects_the_eleventh_attempt() {
        let limiter = limiter(store(), 10, 1_000);
        let route = "gov/forms/statement";
        for attempt in 1..=10 {
            assert_eq!(
                limiter.check(ip(9), route, 0).await,
                FormRateDecision::Allow,
                "attempt {attempt} must be allowed"
            );
        }
        let limited = limiter.check(ip(9), route, 0).await;
        assert_eq!(
            limited,
            FormRateDecision::Limited {
                retry_after_seconds: 60
            }
        );
        assert_eq!(limited.status(), Some(StatusCode::TOO_MANY_REQUESTS));
        assert_eq!(limited.retry_after_seconds(), Some(60));
    }

    #[tokio::test]
    async fn day_limit_rejects_the_101st_attempt() {
        let limiter = limiter(store(), 1_000, 100);
        let route = "gov/forms/statement";
        for _ in 0..100 {
            assert_eq!(
                limiter.check(ip(9), route, 0).await,
                FormRateDecision::Allow
            );
        }
        let limited = limiter.check(ip(9), route, 0).await;
        assert_eq!(
            limited,
            FormRateDecision::Limited {
                retry_after_seconds: 86_400
            }
        );
        assert_eq!(limited.status(), Some(StatusCode::TOO_MANY_REQUESTS));
    }

    #[tokio::test]
    async fn ips_routes_and_windows_are_isolated() {
        let limiter = limiter(store(), 1, 100);
        assert_eq!(
            limiter.check(ip(9), "gov/forms/statement", 0).await,
            FormRateDecision::Allow
        );
        assert!(matches!(
            limiter.check(ip(9), "gov/forms/statement", 0).await,
            FormRateDecision::Limited { .. }
        ));
        assert_eq!(
            limiter.check(ip(10), "gov/forms/statement", 0).await,
            FormRateDecision::Allow,
            "another IP has its own window"
        );
        assert_eq!(
            limiter.check(ip(9), "gov/forms/feedback", 0).await,
            FormRateDecision::Allow,
            "another route has its own window"
        );
        assert_eq!(
            limiter.check(ip(9), "gov/forms/statement", 60).await,
            FormRateDecision::Allow,
            "the next minute window starts from zero"
        );
    }

    #[tokio::test]
    async fn retry_after_follows_the_window_boundary() {
        let limiter = limiter(store(), 1, 100);
        assert_eq!(
            limiter.check(ip(9), "gov/forms/statement", 0).await,
            FormRateDecision::Allow
        );
        assert_eq!(
            limiter.check(ip(9), "gov/forms/statement", 45).await,
            FormRateDecision::Limited {
                retry_after_seconds: 15
            }
        );
    }

    struct FailingStore;

    impl ReplayStore for FailingStore {
        fn insert_if_absent<'a>(
            &'a self,
            _key: &'a ReplayKey,
            _value: &'a [u8],
            _ttl: Duration,
        ) -> StoreFuture<'a, Result<bool, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn get<'a>(
            &'a self,
            _key: &'a ReplayKey,
        ) -> StoreFuture<'a, Result<Option<Vec<u8>>, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn replace<'a>(
            &'a self,
            _key: &'a ReplayKey,
            _value: &'a [u8],
            _ttl: Duration,
        ) -> StoreFuture<'a, Result<(), ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn remove<'a>(
            &'a self,
            _key: &'a ReplayKey,
        ) -> StoreFuture<'a, Result<bool, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }

        fn increment_with_ttl<'a>(
            &'a self,
            _key: &'a ReplayKey,
            _ttl: Duration,
        ) -> StoreFuture<'a, Result<u64, ReplayStoreError>> {
            Box::pin(async { Err(ReplayStoreError::Unavailable("down".to_string())) })
        }
    }

    #[tokio::test]
    async fn store_failure_is_unavailable_and_never_allow() {
        let limiter = FormRateLimiter::new(Arc::new(FailingStore), FormRateLimitConfig::default())
            .expect("limiter");
        let decision = limiter.check(ip(9), "gov/forms/statement", 0).await;
        assert_eq!(decision, FormRateDecision::Unavailable);
        assert_eq!(decision.status(), Some(StatusCode::SERVICE_UNAVAILABLE));
        assert_eq!(decision.retry_after_seconds(), None);
    }

    #[test]
    fn config_rejects_zero_limits_and_debug_hides_the_store() {
        assert_eq!(
            FormRateLimitConfig::new(0, 100),
            Err(FormRateLimitConfigError::ZeroPerMinute)
        );
        assert_eq!(
            FormRateLimitConfig::new(10, 0),
            Err(FormRateLimitConfigError::ZeroPerDay)
        );
        assert_eq!(
            FormRateLimitConfig::default(),
            FormRateLimitConfig {
                per_minute: 10,
                per_day: 100
            }
        );
        let limiter = limiter(store(), 10, 100);
        let debug = format!("{limiter:?}");
        assert!(debug.contains("FormRateLimiter"));
        assert!(!debug.contains("redis://"));
    }
}
