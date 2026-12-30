//! Per-app shell policy: cookie names, origins, upstream base, form-token TTL,
//! the epoch-check rate limit and the anonymous form rate limit (P0-D11).

use thiserror::Error;

use crate::form_rate_limit::{FormRateLimitConfig, FormRateLimitConfigError};
use crate::form_token::{FORM_TOKEN_GOV_TTL_SECONDS, FORM_TOKEN_SOCIAL_TTL_SECONDS};

/// Web app served by this shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppId {
    /// `social.*`.
    Social,
    /// `gov.*`.
    Gov,
}

impl AppId {
    /// Stable lowercase id used in logs and health payloads.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Social => "social",
            Self::Gov => "gov",
        }
    }
}

/// Shell configuration for one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellPolicy {
    /// App identity.
    pub app: AppId,
    /// Browser-facing origin, e.g. `https://social.flora-s.net`.
    pub public_origin: String,
    /// Internal `flora-api` base, e.g. `http://127.0.0.1:5290`.
    pub upstream_api_base: String,
    /// HttpOnly session cookie (`__Host-`).
    pub session_cookie: String,
    /// Session-bound double-submit CSRF cookie (browser-readable).
    pub csrf_cookie: String,
    /// CSRF request header.
    pub csrf_header: String,
    /// Form-token TTL: 30 min social, 60 min Gov long-form.
    pub form_token_ttl_seconds: u32,
    /// `/api/fscp/epoch-check` fixed-window limit per IP.
    pub epoch_check_limit_per_minute: u32,
    /// Anonymous no-JS form rate limit per IP+route (P0-D11).
    pub form_rate_limit: FormRateLimitConfig,
    /// Minimum time between `form_token.iat` and submission, seconds; `0`
    /// disables the check (P0-D11).
    pub form_min_fill_seconds: i64,
    /// Optional CSP report group name.
    pub csp_report_to: Option<String>,
    /// Messaging origin allowed to exchange bridge tickets; `None` disables the
    /// origin bridge (Gov).
    pub messaging_origin: Option<String>,
    /// Fixed-window limit for `/api/bridge/ticket` and `/api/bridge/exchange`,
    /// per IP.
    pub bridge_limit_per_minute: u32,
    /// Fixed-window limit for bridge-authenticated `/api/messaging/*` proxy
    /// requests, per IP. Chat traffic is request-heavy, so it gets its own
    /// bucket instead of sharing the ticket/exchange limit.
    pub messaging_proxy_limit_per_minute: u32,
    /// Fixed-window limit for opening `/api/events` SSE connections, per IP.
    /// Connection caps come from the SSE hub (`budgets.md`); this bounds churn.
    pub sse_connect_limit_per_minute: u32,
    /// Fixed-window limit for the `/api/notifications` data-plane refresh, per
    /// IP. The live client refetches on inbox signals, so this bounds a runaway
    /// reconnect/refresh loop without touching the SSE connect bucket.
    pub notifications_limit_per_minute: u32,
    /// Fixed-window limit for anonymous `/profile/{username}` reads, per IP.
    /// Each read costs two upstream calls, so this bounds scraping bursts.
    pub profile_limit_per_minute: u32,
}

/// Invalid shell policy.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum PolicyError {
    /// Origin/base is not an absolute `http(s)` URL.
    #[error("invalid origin or upstream base: {0}")]
    InvalidUrl(String),
    /// Cookie/header names must use the `__Host-` convention.
    #[error("invalid cookie name {0:?}")]
    InvalidCookie(String),
    /// Header name must be lowercase ASCII.
    #[error("invalid header name {0:?}")]
    InvalidHeader(String),
    /// Form-token TTL must be 30 or 60 minutes.
    #[error("form token ttl must be 1800 or 3600 seconds, got {0}")]
    InvalidFormTtl(u32),
    /// Epoch-check limit must be positive.
    #[error("epoch check limit must be positive")]
    InvalidRateLimit,
    /// Bridge limit must be positive.
    #[error("bridge limit must be positive")]
    InvalidBridgeRateLimit,
    /// Messaging proxy limit must be positive.
    #[error("messaging proxy limit must be positive")]
    InvalidMessagingProxyRateLimit,
    /// SSE connect limit must be positive.
    #[error("sse connect limit must be positive")]
    InvalidSseRateLimit,
    /// Notification refresh limit must be positive.
    #[error("notifications limit must be positive")]
    InvalidNotificationsRateLimit,
    /// Public profile read limit must be positive.
    #[error("profile limit must be positive")]
    InvalidProfileRateLimit,
    /// Anonymous form rate limits must be positive.
    #[error(transparent)]
    InvalidFormRateLimit(#[from] FormRateLimitConfigError),
    /// Minimum fill time must not be negative.
    #[error("form min fill seconds must be >= 0, got {0}")]
    InvalidFormMinFill(i64),
}

impl ShellPolicy {
    /// Social defaults (`social.*`).
    #[must_use]
    pub fn social() -> Self {
        Self {
            app: AppId::Social,
            public_origin: "https://social.flora-s.net".to_string(),
            upstream_api_base: "http://127.0.0.1:5290".to_string(),
            session_cookie: "__Host-flora_refresh".to_string(),
            csrf_cookie: "__Host-flora_csrf".to_string(),
            csrf_header: "x-flora-csrf".to_string(),
            form_token_ttl_seconds: FORM_TOKEN_SOCIAL_TTL_SECONDS,
            epoch_check_limit_per_minute: 60,
            form_rate_limit: FormRateLimitConfig::default(),
            form_min_fill_seconds: crate::no_js_form::DEFAULT_FORM_MIN_FILL_SECONDS,
            csp_report_to: Some("flora-csp".to_string()),
            messaging_origin: Some("https://messaging.flora-s.net".to_string()),
            bridge_limit_per_minute: 30,
            messaging_proxy_limit_per_minute: 600,
            sse_connect_limit_per_minute: 60,
            notifications_limit_per_minute: 120,
            profile_limit_per_minute: 120,
        }
    }

    /// Gov defaults (`gov.*`, 60-minute long-form tokens).
    #[must_use]
    pub fn gov() -> Self {
        Self {
            app: AppId::Gov,
            public_origin: "https://gov.flora-s.net".to_string(),
            upstream_api_base: "http://127.0.0.1:5290".to_string(),
            session_cookie: "__Host-flora_refresh".to_string(),
            csrf_cookie: "__Host-flora_csrf".to_string(),
            csrf_header: "x-flora-csrf".to_string(),
            form_token_ttl_seconds: FORM_TOKEN_GOV_TTL_SECONDS,
            epoch_check_limit_per_minute: 60,
            form_rate_limit: FormRateLimitConfig::default(),
            form_min_fill_seconds: crate::no_js_form::DEFAULT_FORM_MIN_FILL_SECONDS,
            csp_report_to: Some("flora-csp".to_string()),
            messaging_origin: None,
            bridge_limit_per_minute: 30,
            messaging_proxy_limit_per_minute: 600,
            sse_connect_limit_per_minute: 60,
            notifications_limit_per_minute: 120,
            profile_limit_per_minute: 120,
        }
    }

    /// Validates the policy before a listener starts.
    ///
    /// # Errors
    ///
    /// Returns [`PolicyError`] for a malformed URL, cookie, header, TTL or rate
    /// limit.
    pub fn validate(&self) -> Result<(), PolicyError> {
        validate_origin(&self.public_origin)?;
        validate_origin(&self.upstream_api_base)?;
        for cookie in [&self.session_cookie, &self.csrf_cookie] {
            if !cookie.starts_with("__Host-")
                || cookie.len() <= "__Host-".len()
                || !cookie
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
            {
                return Err(PolicyError::InvalidCookie(cookie.clone()));
            }
        }
        if self.csrf_header.is_empty()
            || !self
                .csrf_header
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        {
            return Err(PolicyError::InvalidHeader(self.csrf_header.clone()));
        }
        if !matches!(self.form_token_ttl_seconds, 1800 | 3600) {
            return Err(PolicyError::InvalidFormTtl(self.form_token_ttl_seconds));
        }
        if self.epoch_check_limit_per_minute == 0 {
            return Err(PolicyError::InvalidRateLimit);
        }
        if self.bridge_limit_per_minute == 0 {
            return Err(PolicyError::InvalidBridgeRateLimit);
        }
        if self.messaging_proxy_limit_per_minute == 0 {
            return Err(PolicyError::InvalidMessagingProxyRateLimit);
        }
        if self.sse_connect_limit_per_minute == 0 {
            return Err(PolicyError::InvalidSseRateLimit);
        }
        if self.notifications_limit_per_minute == 0 {
            return Err(PolicyError::InvalidNotificationsRateLimit);
        }
        if self.profile_limit_per_minute == 0 {
            return Err(PolicyError::InvalidProfileRateLimit);
        }
        if let Some(origin) = &self.messaging_origin {
            validate_origin(origin)?;
        }
        self.form_rate_limit.validate()?;
        if self.form_min_fill_seconds < 0 {
            return Err(PolicyError::InvalidFormMinFill(self.form_min_fill_seconds));
        }
        Ok(())
    }

    /// Whether an `Origin` header value matches the configured public origin.
    #[must_use]
    pub fn is_same_origin(&self, origin: &str) -> bool {
        normalize_origin(origin) == normalize_origin(&self.public_origin)
    }
}

fn validate_origin(value: &str) -> Result<(), PolicyError> {
    let trimmed = value.trim_end_matches('/');
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        || trimmed.chars().any(char::is_control)
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err(PolicyError::InvalidUrl(value.to_string()));
    }
    Ok(())
}

fn normalize_origin(value: &str) -> String {
    value.trim_end_matches('/').to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn social_and_gov_ttls_are_frozen() {
        assert_eq!(ShellPolicy::social().form_token_ttl_seconds, 1800);
        assert_eq!(ShellPolicy::gov().form_token_ttl_seconds, 3600);
        ShellPolicy::social().validate().expect("social");
        ShellPolicy::gov().validate().expect("gov");
    }

    #[test]
    fn origin_matching_is_exact() {
        let policy = ShellPolicy::social();
        assert!(policy.is_same_origin("https://social.flora-s.net"));
        assert!(policy.is_same_origin("https://social.flora-s.net/"));
        assert!(!policy.is_same_origin("https://evil.example"));
        assert!(!policy.is_same_origin("https://social.flora-s.net.evil.example"));
    }

    #[test]
    fn policy_rejects_bad_cookie_and_ttl() {
        let mut policy = ShellPolicy::social();
        policy.csrf_cookie = "flora_csrf".to_string();
        assert!(matches!(
            policy.validate(),
            Err(PolicyError::InvalidCookie(_))
        ));
        let mut policy = ShellPolicy::social();
        policy.form_token_ttl_seconds = 60;
        assert!(matches!(
            policy.validate(),
            Err(PolicyError::InvalidFormTtl(60))
        ));
        let mut policy = ShellPolicy::social();
        policy.epoch_check_limit_per_minute = 0;
        assert_eq!(policy.validate(), Err(PolicyError::InvalidRateLimit));
        let mut policy = ShellPolicy::social();
        policy.form_rate_limit.per_minute = 0;
        assert_eq!(
            policy.validate(),
            Err(PolicyError::InvalidFormRateLimit(
                FormRateLimitConfigError::ZeroPerMinute
            ))
        );
        let mut policy = ShellPolicy::social();
        policy.form_min_fill_seconds = -1;
        assert_eq!(policy.validate(), Err(PolicyError::InvalidFormMinFill(-1)));
    }

    #[test]
    fn messaging_origin_and_bridge_limit_are_validated() {
        let social = ShellPolicy::social();
        assert_eq!(
            social.messaging_origin.as_deref(),
            Some("https://messaging.flora-s.net")
        );
        assert_eq!(social.bridge_limit_per_minute, 30);
        assert_eq!(social.messaging_proxy_limit_per_minute, 600);
        assert_eq!(social.sse_connect_limit_per_minute, 60);
        assert_eq!(social.notifications_limit_per_minute, 120);
        assert_eq!(social.profile_limit_per_minute, 120);
        assert!(ShellPolicy::gov().messaging_origin.is_none());

        let mut policy = ShellPolicy::social();
        policy.messaging_origin = Some("messaging.flora-s.net".to_string());
        assert!(matches!(policy.validate(), Err(PolicyError::InvalidUrl(_))));

        let mut policy = ShellPolicy::social();
        policy.bridge_limit_per_minute = 0;
        assert_eq!(policy.validate(), Err(PolicyError::InvalidBridgeRateLimit));

        let mut policy = ShellPolicy::social();
        policy.messaging_proxy_limit_per_minute = 0;
        assert_eq!(
            policy.validate(),
            Err(PolicyError::InvalidMessagingProxyRateLimit)
        );

        let mut policy = ShellPolicy::social();
        policy.sse_connect_limit_per_minute = 0;
        assert_eq!(policy.validate(), Err(PolicyError::InvalidSseRateLimit));

        let mut policy = ShellPolicy::social();
        policy.notifications_limit_per_minute = 0;
        assert_eq!(
            policy.validate(),
            Err(PolicyError::InvalidNotificationsRateLimit)
        );

        let mut policy = ShellPolicy::social();
        policy.profile_limit_per_minute = 0;
        assert_eq!(policy.validate(), Err(PolicyError::InvalidProfileRateLimit));
    }

    #[test]
    fn anonymous_form_defaults_are_operational() {
        for policy in [ShellPolicy::social(), ShellPolicy::gov()] {
            assert_eq!(
                policy.form_rate_limit,
                FormRateLimitConfig {
                    per_minute: 10,
                    per_day: 100
                }
            );
            assert_eq!(policy.form_min_fill_seconds, 3);
        }
    }
}
