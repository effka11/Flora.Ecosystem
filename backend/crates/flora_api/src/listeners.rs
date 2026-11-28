//! Listener/route partition (`next_architecture.md` §9): kind → `Router`.
//!
//! Two code-level surfaces, not a deployment probe:
//!
//! - [`ListenerKind::Shell`] — the existing `Api:Listen` listener. Public API plus
//!   `/_internal/*`; CORS only here (by config); when the service guard is enabled,
//!   every `/_internal/*` request must carry the shell service token and unknown
//!   internal paths are a local `404` instead of a gateway hop.
//! - [`ListenerKind::Native`] — opt-in `Api:NativeListen` for mobile/desktop. The same
//!   public API and gateway fallback, no CORS, and `/_internal/*` is absent (`404`).
//!   Once the DPoP gate is on (`Api:Dpop:Enforced`), every authenticated native request
//!   needs a valid proof (P7-1); before the gate the behavior is unchanged.
//!
//! The fabricator is pure: it takes the already-composed module router and applies
//! middleware in the same order the host used before the split, so tests can cover the
//! partition without a database or product modules.

use axum::Router;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{Next, from_fn, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use tower_http::cors::CorsLayer;

use crate::access_log;
use crate::client_ip::{ClientIpResolver, normalize_client_ip};
use crate::client_version::{MinClientVersion, enforce_min_client_version};
use crate::dpop::NativeDpopGate;
use crate::proxy::{self, DotnetUpstream};
use crate::rate_limit::{EpochCheckRateLimit, epoch_check_fixed_window};
use crate::routes;
use crate::service_guard::{self, ServiceGuard};
use crate::versions::FloraVersionResponse;

/// Which listener a surface is built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenerKind {
    /// Shell-facing listener (`Api:Listen`): browser traffic through the shell only.
    Shell,
    /// Native public listener (`Api:NativeListen`): mobile/desktop Bearer edge.
    Native,
}

/// Everything both listeners need, composed once per process.
pub struct SurfaceInputs {
    /// `/version` payload.
    pub versions: FloraVersionResponse,
    /// Public product/module router, shared by both listeners.
    pub modules: Router,
    /// Shell-only module surface (`/_internal/media/*`); never merged into native.
    pub internal_modules: Router,
    /// Native-only module surface (`/media/sign`); never merged into shell.
    pub native_modules: Router,
    /// `FloraMobile:MinClientVersion` gate.
    pub client_version: MinClientVersion,
    /// `Gateway:TrustedProxies` resolver.
    pub client_ip: ClientIpResolver,
    /// `FloraWeb:CorsOrigins`; applied to the shell-facing listener only.
    pub cors: Option<CorsLayer>,
    /// `.NET` gateway fallback (`Gateway:DotnetUpstream`).
    pub upstream: Option<DotnetUpstream>,
    /// Shell service identity guard; `None` keeps the pre-partition behavior.
    pub service_guard: Option<ServiceGuard>,
    /// DPoP gate for the native listener (P7-1); `None` — pre-gate behavior.
    pub dpop: Option<NativeDpopGate>,
}

impl SurfaceInputs {
    /// Builds the router for one listener.
    pub fn build(&self, kind: ListenerKind) -> Router {
        let mut router = routes::host_router(self.versions.clone()).merge(self.modules.clone());
        router = match kind {
            ListenerKind::Shell => router.merge(self.internal_modules.clone()),
            ListenerKind::Native => router.merge(self.native_modules.clone()),
        };
        let mut router = router.layer(from_fn_with_state(
            self.client_version.clone(),
            enforce_min_client_version,
        ));

        if kind == ListenerKind::Shell
            && let Some(cors) = &self.cors
        {
            router = router.layer(cors.clone());
        }

        // Gateway fallback stays below the partition middleware: the guard and the
        // native `/_internal/*` block must see unmatched paths too.
        router = match (&self.upstream, kind) {
            (Some(upstream), ListenerKind::Shell) => {
                router.fallback_service(proxy::shell_facing_service(upstream.clone()))
            }
            (Some(upstream), ListenerKind::Native) => {
                router.fallback_service(proxy::proxy_service(upstream.clone()))
            }
            (None, _) => router,
        };

        router = match kind {
            ListenerKind::Shell => match &self.service_guard {
                Some(guard) => router.layer(from_fn_with_state(
                    guard.clone(),
                    service_guard::require_service_identity,
                )),
                None => router,
            },
            // DPoP применяется после gateway-fallback: невалидный или отсутствующий
            // proof не доходит ни до маршрута, ни до upstream; внутренние пути
            // сначала получают свой `404`.
            ListenerKind::Native => match &self.dpop {
                Some(gate) => router
                    .layer(from_fn_with_state(gate.clone(), crate::dpop::enforce_dpop))
                    .layer(from_fn(forbid_internal_paths)),
                None => router.layer(from_fn(forbid_internal_paths)),
            },
        };

        router
            // Rate-limit читает `ClientIp`, который кладёт следующий (внешний) слой.
            .layer(from_fn_with_state(
                EpochCheckRateLimit::default(),
                epoch_check_fixed_window,
            ))
            .layer(from_fn_with_state(
                self.client_ip.clone(),
                normalize_client_ip,
            ))
            .layer(from_fn(access_log::access_log))
    }
}

/// Native listener has no internal surface: `/_internal/*` is not routed at all.
///
/// The middleware sits outside the gateway fallback, so an internal path cannot leak
/// to `.NET` even when the fallback is configured.
async fn forbid_internal_paths(request: Request, next: Next) -> Response {
    if service_guard::is_internal_path(request.uri().path()) {
        return StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}
