//! Upstream kill switch (`web-upstream-trust.md` §3, `stage2b-rust-ui.md` §3.9).
//!
//! The switch is shell state, not an environment flag: a global stop plus
//! per-route stops. The proxy consults [`UpstreamGate::decide`] before it builds
//! any upstream request, so a stopped route never reaches Next.js and there is no
//! raw pass-through path. Routes that the shell renders itself (committed Rust
//! routes) never call the gate and are therefore unaffected.
//!
//! `Retry-After` is deliberately absent: the maintenance window is an operational
//! decision recorded in [`budgets.md`](../../../../documents/perf/budgets.md), not a
//! number invented here. The incident path also covers key material — revoke the
//! compromised `kid` through [`crate::token_ring::KeyRing`] before re-enabling.

use std::collections::HashMap;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::Body;
use axum::http::{HeaderValue, StatusCode};
use axum::response::Response;
use thiserror::Error;

/// Maintenance body: plain text, so no CSP nonce or asset pipeline is needed.
pub const MAINTENANCE_BODY: &str = "Service temporarily unavailable.\n";

/// Maintenance content type.
pub const MAINTENANCE_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// Gate misuse.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum GateError {
    /// Route ids are non-empty route scopes such as `feed`.
    #[error("upstream route id must not be empty")]
    EmptyRoute,
}

/// Which switch stopped the route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamStop {
    /// The global switch is off.
    Global,
    /// The route has its own stop.
    Route(String),
}

impl UpstreamStop {
    /// Stable label for logs and degradation reporting.
    #[must_use]
    pub fn reason(&self) -> &str {
        match self {
            Self::Global => "global",
            Self::Route(route) => route,
        }
    }
}

/// Proxy decision for one route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpstreamDecision {
    /// The route may call the upstream.
    Serve,
    /// Serve maintenance; the upstream must not be called.
    Maintenance(UpstreamStop),
}

impl UpstreamDecision {
    /// Whether the proxy must serve maintenance instead of the upstream.
    #[must_use]
    pub fn is_maintenance(&self) -> bool {
        matches!(self, Self::Maintenance(_))
    }
}

/// Global and per-route upstream switch.
#[derive(Debug)]
pub struct UpstreamGate {
    global: AtomicBool,
    routes: RwLock<HashMap<String, bool>>,
}

impl UpstreamGate {
    /// Gate with every route open.
    #[must_use]
    pub fn new() -> Self {
        Self {
            global: AtomicBool::new(false),
            routes: RwLock::new(HashMap::new()),
        }
    }

    /// Gate that starts globally stopped (incident boot).
    #[must_use]
    pub fn disabled() -> Self {
        let gate = Self::new();
        gate.disable_all();
        gate
    }

    /// Stops every upstream route.
    pub fn disable_all(&self) {
        self.global.store(true, Ordering::SeqCst);
    }

    /// Re-opens the global switch. Per-route stops stay in place.
    pub fn enable_all(&self) {
        self.global.store(false, Ordering::SeqCst);
    }

    /// Whether the global switch is off.
    #[must_use]
    pub fn global_stop(&self) -> bool {
        self.global.load(Ordering::SeqCst)
    }

    /// Sets the per-route switch.
    ///
    /// # Errors
    ///
    /// Returns [`GateError::EmptyRoute`] for an empty route id.
    pub fn set_route_enabled(
        &self,
        route: impl Into<String>,
        enabled: bool,
    ) -> Result<(), GateError> {
        let route = route.into();
        if route.is_empty() {
            return Err(GateError::EmptyRoute);
        }
        let mut routes = self
            .routes
            .write()
            .unwrap_or_else(|poison| poison.into_inner());
        routes.insert(route, enabled);
        Ok(())
    }

    /// Per-route state; unregistered routes are open.
    #[must_use]
    pub fn route_enabled(&self, route: &str) -> bool {
        let routes = self
            .routes
            .read()
            .unwrap_or_else(|poison| poison.into_inner());
        routes.get(route).copied().unwrap_or(true)
    }

    /// Decision for one route; the global switch wins over the per-route one.
    #[must_use]
    pub fn decide(&self, route: &str) -> UpstreamDecision {
        if self.global_stop() {
            return UpstreamDecision::Maintenance(UpstreamStop::Global);
        }
        if !self.route_enabled(route) {
            return UpstreamDecision::Maintenance(UpstreamStop::Route(route.to_string()));
        }
        UpstreamDecision::Serve
    }
}

impl Default for UpstreamGate {
    fn default() -> Self {
        Self::new()
    }
}

/// Maintenance response: `503` + `Cache-Control: no-store`, no upstream bytes.
#[must_use]
pub fn maintenance_response() -> Response {
    let mut response = Response::new(Body::from(MAINTENANCE_BODY));
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    let headers = response.headers_mut();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        HeaderValue::from_static(MAINTENANCE_CONTENT_TYPE),
    );
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    headers.insert(
        axum::http::header::HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        axum::http::header::HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("no-referrer"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::upstream_context::{UpstreamKeyRing, UpstreamSubject};
    use ed25519_dalek::SigningKey;
    use http_body_util::BodyExt;
    use std::sync::atomic::AtomicUsize;

    #[derive(Default)]
    struct SpyUpstream {
        calls: AtomicUsize,
    }

    async fn proxy_once(
        gate: &UpstreamGate,
        route: &str,
        upstream: &SpyUpstream,
    ) -> (StatusCode, usize) {
        let decision = gate.decide(route);
        let status = if decision.is_maintenance() {
            maintenance_response().status()
        } else {
            upstream.calls.fetch_add(1, Ordering::SeqCst);
            StatusCode::OK
        };
        (status, upstream.calls.load(Ordering::SeqCst))
    }

    #[test]
    fn every_route_is_open_by_default() {
        let gate = UpstreamGate::new();
        assert_eq!(gate.decide("feed"), UpstreamDecision::Serve);
        assert_eq!(gate.decide("profile"), UpstreamDecision::Serve);
        assert!(!gate.global_stop());
    }

    #[test]
    fn per_route_stop_does_not_touch_other_routes() {
        let gate = UpstreamGate::new();
        gate.set_route_enabled("feed", false).expect("route");
        assert_eq!(
            gate.decide("feed"),
            UpstreamDecision::Maintenance(UpstreamStop::Route("feed".to_string()))
        );
        assert_eq!(gate.decide("profile"), UpstreamDecision::Serve);
        gate.set_route_enabled("feed", true).expect("route");
        assert_eq!(gate.decide("feed"), UpstreamDecision::Serve);
    }

    #[test]
    fn global_stop_wins_and_survives_route_enable() {
        let gate = UpstreamGate::new();
        gate.disable_all();
        gate.set_route_enabled("feed", true).expect("route");
        assert_eq!(
            gate.decide("feed"),
            UpstreamDecision::Maintenance(UpstreamStop::Global)
        );
        assert_eq!(
            gate.decide("anything"),
            UpstreamDecision::Maintenance(UpstreamStop::Global)
        );
        gate.enable_all();
        assert_eq!(gate.decide("feed"), UpstreamDecision::Serve);
        assert_eq!(UpstreamStop::Global.reason(), "global");
        assert_eq!(UpstreamStop::Route("feed".to_string()).reason(), "feed");
    }

    #[test]
    fn incident_boot_starts_stopped() {
        let gate = UpstreamGate::disabled();
        assert!(gate.global_stop());
        assert!(gate.decide("feed").is_maintenance());
    }

    #[test]
    fn empty_route_is_rejected() {
        let gate = UpstreamGate::new();
        assert_eq!(
            gate.set_route_enabled("", false),
            Err(GateError::EmptyRoute)
        );
    }

    #[tokio::test]
    async fn stopped_upstream_is_never_called() {
        let gate = UpstreamGate::new();
        let upstream = SpyUpstream::default();
        assert_eq!(
            proxy_once(&gate, "feed", &upstream).await,
            (StatusCode::OK, 1)
        );
        gate.set_route_enabled("feed", false).expect("route");
        assert_eq!(
            proxy_once(&gate, "feed", &upstream).await,
            (StatusCode::SERVICE_UNAVAILABLE, 1),
            "the upstream was called while stopped"
        );
        gate.enable_all();
        gate.disable_all();
        assert_eq!(
            proxy_once(&gate, "feed", &upstream).await,
            (StatusCode::SERVICE_UNAVAILABLE, 1)
        );
    }

    #[tokio::test]
    async fn maintenance_response_is_fail_closed_and_bounded() {
        let response = maintenance_response();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let headers = response.headers();
        assert_eq!(
            headers
                .get(axum::http::header::CACHE_CONTROL)
                .and_then(|value| value.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            headers
                .get("x-content-type-options")
                .and_then(|value| value.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            headers
                .get("referrer-policy")
                .and_then(|value| value.to_str().ok()),
            Some("no-referrer")
        );
        assert!(
            headers.get(axum::http::header::RETRY_AFTER).is_none(),
            "maintenance must not invent Retry-After"
        );
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        assert_eq!(body.as_ref(), MAINTENANCE_BODY.as_bytes());
    }

    #[test]
    fn incident_path_revokes_the_ring_and_stops_upstream() {
        let mut ring =
            UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring");
        let subject = UpstreamSubject {
            iss: "shell-social".to_string(),
            sub: "user-1".to_string(),
            session_id: "session-1".to_string(),
            roles: vec!["user".to_string()],
            route_scope: "feed".to_string(),
        };
        let (compromised, _) = ring.issue(&subject, 1_000).expect("context");
        ring.rotate("kid-b", SigningKey::from_bytes(&[9_u8; 32]))
            .expect("rotate");
        ring.revoke("kid-a").expect("revoke");
        assert!(
            ring.verify(&compromised, 1_010, "feed").is_err(),
            "a revoked kid still verifies"
        );
        let (fresh, _) = ring.issue(&subject, 1_000).expect("fresh context");
        assert!(ring.verify(&fresh, 1_010, "feed").is_ok());

        let gate = UpstreamGate::new();
        gate.disable_all();
        assert!(gate.decide("feed").is_maintenance());
        assert!(
            ring.revoke("kid-b").is_err(),
            "the active kid must not be revocable"
        );
    }
}
