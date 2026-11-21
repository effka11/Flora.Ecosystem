#![forbid(unsafe_code)]
//! Shared Rust shell substrate (`apps/_shared/server`, crate `flora-shell`).
//!
//! Stage 2B P4-2a: one browser-facing auth edge per app plus a loopback
//! internal listener. The crate owns `ShellPolicy`, cookie/CSRF/CSP helpers,
//! listener/route partition, the epoch-check proxy and the `UpstreamContext`
//! key ring. Production cutover is not part of this crate: the thin
//! `apps/social-web/server` and `apps/gov-web/server` binaries are scaffolded
//! and can run behind the current Next.js front-door without changing it.
//!
//! Final `RenderContext`/form-token semantics wait for P0-D10/P0-D11 (human
//! records at the end of the plan); a render context carrying a form token is
//! rejected rather than partially honoured.

// Generated from `artifacts/contracts/{shell,bff}` by `flora-contracts-schema`.
// The build script wraps the checked-in files so rustfmt never rewrites them.
include!(concat!(env!("OUT_DIR"), "/schema_include.rs"));

pub mod cookies;
pub mod csp;
pub mod csrf;
pub mod epoch_check;
pub mod headers;
pub mod policy;
pub mod render_context;
pub mod run;
pub mod upstream_context;

pub use cookies::{
    CLEAR_SITE_DATA, CookieError, clear_csrf_cookie, clear_refresh_cookie, csrf_cookie,
    read_cookie, refresh_cookie,
};
pub use csp::{CspError, PERMISSIONS_POLICY, REFERRER_POLICY, content_security_policy};
pub use csrf::{CsrfError, constant_time_eq};
pub use epoch_check::{
    EPOCH_CHECK_BODY_LIMIT, EpochCheckResponse, EpochCheckUpstream, ReqwestEpochUpstream,
    SessionStore, ShellState, UpstreamError, internal_router, is_internal_path, public_router,
};
pub use headers::{is_same_origin_request, strip_client_identity};
pub use policy::{AppId, PolicyError, ShellPolicy};
pub use render_context::{
    RENDER_CONTEXT_TTL_SECONDS, RenderRequest, issue_render_context, verify_render_context,
};
pub use upstream_context::{
    ContextError, PublicKeyEntry, UPSTREAM_CONTEXT_TTL_SECONDS, UpstreamKeyRing, UpstreamSubject,
};
