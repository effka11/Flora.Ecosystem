//! Path-aware fixed-window rate limit для `POST /fscp/epoch-check` и его
//! shell-internal алиаса `POST /_internal/fscp/epoch-check`.
//!
//! ADR-16 rev 20.2: native public маршрут живёт на Bearer + rate-limit до DPoP gate
//! (W9a), после — DPoP-bound. Ключ — нормализованный `ClientIp` (host выставляет его
//! `client_ip` middleware); без TCP-адреса — общий fail-closed bucket `anon`.
//! `flora-api` остаётся middleware/маршрутизацией: внутренности `flora-auth` не импортируются.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::client_ip::ClientIp;

/// Единственный публичный путь под этой политикой (§4.5 architecture.md).
pub const EPOCH_CHECK_PATH: &str = "/fscp/epoch-check";
/// Shell-internal алиас того же handler-а. Guard `/_internal/*` может быть выключен
/// конфигом, поэтому abuse-лимит обязан покрывать оба пути.
pub const INTERNAL_EPOCH_CHECK_PATH: &str = "/_internal/fscp/epoch-check";
pub const EPOCH_CHECK_LIMIT_PER_MINUTE: u32 = 60;
pub const EPOCH_CHECK_WINDOW: Duration = Duration::from_secs(60);
const ANONYMOUS_KEY: &str = "anon";
/// Жёсткий предел числа одновременно живых бакетов (anti-DoS): при переполнении
/// новые ключи отклоняются, пока окно не освободит место.
const MAX_BUCKETS: usize = 10_000;
/// Периодичность проходки по просроченным окнам.
const CLEANUP_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy)]
struct Window {
    started_at: Instant,
    used: u32,
}

struct LimiterState {
    buckets: HashMap<String, Window>,
    last_cleanup: Instant,
}

/// Fixed window (не GCRA): счётчик на ключ сбрасывается по истечении окна.
struct FixedWindowLimiter {
    limit: u32,
    window: Duration,
    buckets: Mutex<LimiterState>,
}

impl FixedWindowLimiter {
    fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            buckets: Mutex::new(LimiterState {
                buckets: HashMap::new(),
                last_cleanup: Instant::now(),
            }),
        }
    }

    fn check_at(&self, key: &str, now: Instant) -> bool {
        if self.limit == 0 {
            return false;
        }
        let mut state = self.lock();
        if now.duration_since(state.last_cleanup) >= CLEANUP_INTERVAL {
            state
                .buckets
                .retain(|_, window| now.duration_since(window.started_at) < self.window);
            state.last_cleanup = now;
        }

        if let Some(window) = state.buckets.get_mut(key) {
            if now.duration_since(window.started_at) >= self.window {
                *window = Window {
                    started_at: now,
                    used: 0,
                };
            }
            if window.used >= self.limit {
                return false;
            }
            window.used += 1;
            return true;
        }

        if state.buckets.len() >= MAX_BUCKETS {
            state
                .buckets
                .retain(|_, window| now.duration_since(window.started_at) < self.window);
            state.last_cleanup = now;
            if state.buckets.len() >= MAX_BUCKETS {
                return false;
            }
        }
        state.buckets.insert(
            key.to_string(),
            Window {
                started_at: now,
                used: 1,
            },
        );
        true
    }

    fn lock(&self) -> MutexGuard<'_, LimiterState> {
        // Отравленный mutex не должен выключать abuse control: состояние — только счётчики.
        match self.buckets.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        }
    }
}

#[derive(Clone)]
pub struct EpochCheckRateLimit {
    limiter: Arc<FixedWindowLimiter>,
}

impl EpochCheckRateLimit {
    pub fn new(limit: u32, window: Duration) -> Self {
        Self {
            limiter: Arc::new(FixedWindowLimiter::new(limit, window)),
        }
    }

    pub fn check(&self, key: &str) -> bool {
        self.limiter.check_at(key, Instant::now())
    }
}

impl Default for EpochCheckRateLimit {
    fn default() -> Self {
        Self::new(EPOCH_CHECK_LIMIT_PER_MINUTE, EPOCH_CHECK_WINDOW)
    }
}

/// Middleware: лимитирует только `POST /fscp/epoch-check` (и его internal-алиас),
/// остальные пути пропускает.
///
/// Shell (`flora-shell`) ходит на internal-алиас по loopback без `X-Forwarded-For`
/// и держит собственный per-client лимитер, поэтому loopback-запросы к алиасу
/// не сводятся в общий `127.0.0.1` bucket (иначе 60/мин на весь инстанс).
pub async fn epoch_check_fixed_window(
    State(limiter): State<EpochCheckRateLimit>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if path == EPOCH_CHECK_PATH || path == INTERNAL_EPOCH_CHECK_PATH {
        let ip = request.extensions().get::<ClientIp>().map(|ip| ip.0);
        if path == INTERNAL_EPOCH_CHECK_PATH && ip.is_some_and(|ip| ip.is_loopback()) {
            return next.run(request).await;
        }
        let key = ip
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| ANONYMOUS_KEY.to_string());
        if !limiter.check(&key) {
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({ "error": "Слишком много запросов." })),
            )
                .into_response();
        }
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::body::Body;
    use axum::routing::get;
    use http::{Method, Request as HttpRequest};
    use std::net::IpAddr;
    use tower::util::ServiceExt;

    fn limiter_router(limit: u32) -> Router {
        Router::new()
            .route(EPOCH_CHECK_PATH, get(|| async { StatusCode::OK }))
            .route(INTERNAL_EPOCH_CHECK_PATH, get(|| async { StatusCode::OK }))
            .route("/health", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn_with_state(
                EpochCheckRateLimit::new(limit, EPOCH_CHECK_WINDOW),
                epoch_check_fixed_window,
            ))
    }

    fn epoch_check_request(ip: Option<IpAddr>) -> HttpRequest<Body> {
        epoch_check_request_at(EPOCH_CHECK_PATH, ip)
    }

    fn epoch_check_request_at(path: &str, ip: Option<IpAddr>) -> HttpRequest<Body> {
        let mut request = HttpRequest::builder()
            .method(Method::GET)
            .uri(path)
            .body(Body::empty())
            .expect("request");
        if let Some(ip) = ip {
            request.extensions_mut().insert(ClientIp(ip));
        }
        request
    }

    async fn status(router: &Router, request: HttpRequest<Body>) -> StatusCode {
        router
            .clone()
            .oneshot(request)
            .await
            .expect("response")
            .status()
    }

    #[test]
    fn fixed_window_allows_limit_then_rejects() {
        let limiter = FixedWindowLimiter::new(3, Duration::from_secs(60));
        let now = Instant::now();
        assert!(limiter.check_at("203.0.113.9", now));
        assert!(limiter.check_at("203.0.113.9", now));
        assert!(limiter.check_at("203.0.113.9", now));
        assert!(!limiter.check_at("203.0.113.9", now));
    }

    #[test]
    fn fixed_window_is_per_key() {
        let limiter = FixedWindowLimiter::new(1, Duration::from_secs(60));
        let now = Instant::now();
        assert!(limiter.check_at("203.0.113.9", now));
        assert!(!limiter.check_at("203.0.113.9", now));
        assert!(limiter.check_at("198.51.100.7", now));
    }

    #[test]
    fn fixed_window_resets_after_expiry() {
        let limiter = FixedWindowLimiter::new(1, Duration::from_secs(60));
        let now = Instant::now();
        assert!(limiter.check_at("203.0.113.9", now));
        assert!(!limiter.check_at("203.0.113.9", now));
        assert!(limiter.check_at("203.0.113.9", now + Duration::from_secs(60)));
    }

    #[test]
    fn zero_limit_denies_every_request() {
        let limiter = FixedWindowLimiter::new(0, Duration::from_secs(60));
        let now = Instant::now();
        assert!(!limiter.check_at("203.0.113.9", now));
        assert!(!limiter.check_at("203.0.113.9", now));
    }

    #[test]
    fn expired_buckets_are_reclaimed_on_schedule() {
        let limiter = FixedWindowLimiter::new(5, Duration::from_secs(20));
        let now = Instant::now();
        assert!(limiter.check_at("203.0.113.9", now));
        assert_eq!(limiter.lock().buckets.len(), 1);
        let later = now + CLEANUP_INTERVAL + Duration::from_secs(1);
        assert!(limiter.check_at("198.51.100.7", later));
        let state = limiter.lock();
        assert_eq!(state.buckets.len(), 1, "expired window is dropped");
        assert!(state.buckets.contains_key("198.51.100.7"));
    }

    #[test]
    fn bucket_map_is_bounded_and_fails_closed() {
        let limiter = FixedWindowLimiter::new(5, Duration::from_secs(60));
        let now = Instant::now();
        for index in 0..MAX_BUCKETS {
            assert!(limiter.check_at(&format!("198.51.{}.{}", index / 250, index % 250), now));
        }
        assert!(
            !limiter.check_at("203.0.113.250", now),
            "new key over cap is denied"
        );
        assert!(
            limiter.check_at("198.51.0.0", now),
            "existing bucket keeps working"
        );
        assert_eq!(limiter.lock().buckets.len(), MAX_BUCKETS);
    }

    #[tokio::test]
    async fn middleware_allows_n_then_returns_429() {
        let router = limiter_router(2);
        let ip = Some("203.0.113.9".parse::<IpAddr>().expect("ip"));
        assert_eq!(
            status(&router, epoch_check_request(ip)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&router, epoch_check_request(ip)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&router, epoch_check_request(ip)).await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn middleware_keys_are_independent() {
        let router = limiter_router(1);
        let first = Some("203.0.113.9".parse::<IpAddr>().expect("ip"));
        let second = Some("198.51.100.7".parse::<IpAddr>().expect("ip"));
        assert_eq!(
            status(&router, epoch_check_request(first)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&router, epoch_check_request(first)).await,
            StatusCode::TOO_MANY_REQUESTS
        );
        assert_eq!(
            status(&router, epoch_check_request(second)).await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn other_paths_are_not_limited() {
        let router = limiter_router(1);
        let ip = Some("203.0.113.9".parse::<IpAddr>().expect("ip"));
        assert_eq!(
            status(&router, epoch_check_request(ip)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&router, epoch_check_request(ip)).await,
            StatusCode::TOO_MANY_REQUESTS
        );

        for _ in 0..3 {
            let request = HttpRequest::builder()
                .uri("/health")
                .body(Body::empty())
                .expect("request");
            assert_eq!(status(&router, request).await, StatusCode::OK);
        }
    }

    #[tokio::test]
    async fn internal_epoch_check_alias_shares_the_ip_bucket() {
        let router = limiter_router(1);
        let ip = Some("203.0.113.9".parse::<IpAddr>().expect("ip"));
        assert_eq!(
            status(&router, epoch_check_request(ip)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(
                &router,
                epoch_check_request_at(INTERNAL_EPOCH_CHECK_PATH, ip)
            )
            .await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn internal_epoch_check_over_loopback_is_left_to_the_shell_limiter() {
        let router = limiter_router(1);
        let loopback = Some("127.0.0.1".parse::<IpAddr>().expect("ip"));
        for _ in 0..3 {
            assert_eq!(
                status(
                    &router,
                    epoch_check_request_at(INTERNAL_EPOCH_CHECK_PATH, loopback)
                )
                .await,
                StatusCode::OK
            );
        }
        // Публичный путь с loopback-адресом по-прежнему лимитируется.
        assert_eq!(
            status(&router, epoch_check_request(loopback)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&router, epoch_check_request(loopback)).await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn missing_client_ip_uses_shared_anonymous_bucket() {
        let router = limiter_router(1);
        assert_eq!(
            status(&router, epoch_check_request(None)).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&router, epoch_check_request(None)).await,
            StatusCode::TOO_MANY_REQUESTS
        );
    }
}
