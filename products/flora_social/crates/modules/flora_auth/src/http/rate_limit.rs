//! Fixed-window rate limit — паритет `SocialRateLimitPolicies` (не GCRA).

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

pub use flora_shared::rate_limit::FixedWindowLimiter;

#[derive(Clone)]
pub struct AnonymousAuthLimiters {
    pub login: Arc<FixedWindowLimiter>,
    pub refresh: Arc<FixedWindowLimiter>,
    pub register: Arc<FixedWindowLimiter>,
    pub verify: Arc<FixedWindowLimiter>,
}

impl AnonymousAuthLimiters {
    pub fn social_defaults() -> Self {
        Self {
            login: Arc::new(FixedWindowLimiter::new(10, Duration::from_secs(5 * 60))),
            refresh: Arc::new(FixedWindowLimiter::new(60, Duration::from_secs(5 * 60))),
            register: Arc::new(FixedWindowLimiter::new(8, Duration::from_secs(15 * 60))),
            verify: Arc::new(FixedWindowLimiter::new(12, Duration::from_secs(15 * 60))),
        }
    }
}

/// Trusted client IP key: `X-Real-IP` (set by nginx or the shell), else the
/// rightmost `X-Forwarded-For` hop appended by the nearest proxy, else `anon`.
/// Values are bounded to 64 visible ASCII chars so an arbitrary header cannot
/// grow the limiter map keys without limit.
pub(crate) fn trusted_client_ip(headers: &axum::http::HeaderMap) -> Option<String> {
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

/// Trusted client IP key, иначе `anon`.
pub fn client_ip_key(req: &Request) -> String {
    trusted_client_ip(req.headers()).unwrap_or_else(|| "anon".into())
}

pub async fn anonymous_auth_rate_limit(
    axum::extract::State(limiters): axum::extract::State<AnonymousAuthLimiters>,
    req: Request,
    next: Next,
) -> Response {
    let key = client_ip_key(&req);
    let path = req.uri().path();
    let allowed = match path {
        "/api/auth/login" => limiters.login.check_and_increment(&key),
        "/api/auth/refresh" => limiters.refresh.check_and_increment(&key),
        "/api/auth/register" | "/api/auth/cancel-registration" => {
            limiters.register.check_and_increment(&key)
        }
        "/api/auth/verify-registration" | "/api/auth/password-reset/verify" => {
            limiters.verify.check_and_increment(&key)
        }
        "/api/auth/password-reset/start" => limiters.register.check_and_increment(&key),
        "/api/auth/password-reset/complete" => limiters.login.check_and_increment(&key),
        _ => true,
    };
    if !allowed {
        return password_reset_aware_rate_limited(path);
    }
    next.run(req).await
}

/// Password-reset IP limits expose the stable `auth.password_reset.rate_limited` code;
/// other anonymous auth routes keep a bare 429 (historical).
fn password_reset_aware_rate_limited(path: &str) -> Response {
    if path.starts_with("/api/auth/password-reset/") {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({
                "error": "Слишком много запросов. Попробуйте позже.",
                "code": "auth.password_reset.rate_limited"
            })),
        )
            .into_response();
    }
    StatusCode::TOO_MANY_REQUESTS.into_response()
}

/// `social-account-sensitive`: 10 / 15 мин, ключ = JWT sub (иначе IP).
pub fn account_sensitive_limiter() -> Arc<FixedWindowLimiter> {
    Arc::new(FixedWindowLimiter::new(10, Duration::from_secs(15 * 60)))
}

pub async fn account_sensitive_rate_limit(
    axum::extract::State(limiter): axum::extract::State<Arc<FixedWindowLimiter>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let is_sensitive = matches!(
        path,
        "/api/auth/me/password"
            | "/api/auth/delete-account"
            | "/api/auth/me/email/change"
            | "/api/auth/me/email/confirm"
            | "/api/auth/me/phone"
            | "/api/auth/me/2fa/setup"
            | "/api/auth/me/2fa/enable"
            | "/api/auth/me/2fa"
            | "/api/auth/step-up"
    );
    if !is_sensitive {
        return next.run(req).await;
    }
    let key = req
        .extensions()
        .get::<super::AuthUser>()
        .map(|u| u.user_uuid.to_string())
        .unwrap_or_else(|| client_ip_key(&req));
    if !limiter.check_and_increment(&key) {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_limit_then_blocks() {
        let lim = FixedWindowLimiter::new(3, Duration::from_secs(60));
        assert!(lim.check_and_increment("a"));
        assert!(lim.check_and_increment("a"));
        assert!(lim.check_and_increment("a"));
        assert!(!lim.check_and_increment("a"));
        assert!(lim.check_and_increment("b"));
    }

    #[tokio::test]
    async fn password_reset_ip_429_includes_stable_code() {
        for path in [
            "/api/auth/password-reset/start",
            "/api/auth/password-reset/verify",
            "/api/auth/password-reset/complete",
        ] {
            let resp = password_reset_aware_rate_limited(path);
            assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(v["code"], "auth.password_reset.rate_limited", "{path}");
            assert!(v["error"].as_str().unwrap().contains("запросов"));
        }
    }

    #[test]
    fn other_anonymous_ip_429_stays_bare() {
        let resp = password_reset_aware_rate_limited("/api/auth/login");
        assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(
            resp.headers()
                .get(axum::http::header::CONTENT_TYPE)
                .is_none()
        );
    }

    #[test]
    fn trusted_client_ip_prefers_real_ip_then_rightmost_forwarded_hop() {
        let mut headers = axum::http::HeaderMap::new();
        assert_eq!(trusted_client_ip(&headers), None);

        headers.insert(
            "x-forwarded-for",
            "192.0.2.1, 198.51.100.7".parse().expect("xff"),
        );
        assert_eq!(trusted_client_ip(&headers).as_deref(), Some("198.51.100.7"));

        headers.insert("x-real-ip", "203.0.113.9".parse().expect("real"));
        assert_eq!(trusted_client_ip(&headers).as_deref(), Some("203.0.113.9"));

        // An overlong header value is ignored instead of becoming a map key.
        headers.insert("x-real-ip", "x".repeat(65).parse().expect("long"));
        assert_eq!(trusted_client_ip(&headers).as_deref(), Some("198.51.100.7"));
    }
}
