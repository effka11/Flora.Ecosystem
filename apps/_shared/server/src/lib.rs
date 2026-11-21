#![forbid(unsafe_code)]
//! Shared Rust shell substrate (`apps/_shared/server`, crate `flora-shell`).
//!
//! Stage 2B: one browser-facing auth edge per app plus a loopback internal
//! listener. The crate owns `ShellPolicy`, cookie/CSRF/CSP helpers,
//! listener/route partition, the epoch-check proxy and the shell key ring.
//! Production cutover is not part of this crate: the thin
//! `apps/social-web/server` and `apps/gov-web/server` binaries are scaffolded
//! and can run behind the current Next.js front-door without changing it.
//!
//! P4-2b adds the shell control plane that does not depend on the human
//! decisions at the end of the plan:
//!
//! - [`service_jwt`] — EdDSA service identity for shell → `flora-api` internal
//!   calls, with rotation/revocation, refresh at 50% and the non-shell probe
//!   contract (`403`/`404`);
//! - [`replay_store`] — atomic TTL registry port (`SET NX PX` semantics) with
//!   an in-memory dev adapter and a Redis adapter; unavailable means fail
//!   closed;
//! - [`form_token`] — standalone `aud=web-form` token, single use and the
//!   10-minute idempotency window; the after-window status stays behind
//!   [`form_token::AfterWindowPolicy`] until P0-D11;
//! - [`bridge_ticket`] — one-time messaging-origin ticket with origin/audience
//!   binding.
//!
//! P0-D10 (form trust model) and P0-D11 (after-window status, anonymous
//! rate-limit) remain open human records; the provisions here do not pre-empt
//! them. Redis HA provisioning and KMS key distribution are infrastructure
//! work recorded in the degradation runbook, not simulated in code.

// Generated from `artifacts/contracts/{shell,bff}` by `flora-contracts-schema`.
// The build script wraps the checked-in files so rustfmt never rewrites them.
include!(concat!(env!("OUT_DIR"), "/schema_include.rs"));

pub mod bridge_ticket;
pub mod cookies;
pub mod csp;
pub mod csrf;
pub mod epoch_check;
pub mod form_token;
pub mod headers;
pub mod policy;
pub mod render_context;
pub mod replay_store;
pub mod run;
pub mod service_jwt;
pub mod token_ring;
pub mod upstream_context;

pub use bridge_ticket::{
    BRIDGE_TICKET_TTL_SECONDS, BridgeTicketError, BridgeTicketRequest,
    apply_bridge_exchange_headers, consume_bridge_ticket, issue_bridge_ticket,
};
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
pub use form_token::{
    AfterWindowPolicy, CompletedSubmission, FORM_IDEMPOTENCY_WINDOW_SECONDS,
    FORM_TOKEN_CLOCK_SKEW_SECONDS, FORM_TOKEN_GOV_TTL_SECONDS, FORM_TOKEN_SOCIAL_TTL_SECONDS,
    FormAdmission, FormGateError, FormSubmissionGate, FormTokenBinding, FormTokenError,
    FormTokenRequest, PROVISIONAL_AFTER_WINDOW_POLICY, VerifiedFormToken, apply_form_page_headers,
    issue_form_token, verify_form_token,
};
pub use headers::{is_same_origin_request, strip_client_identity};
pub use policy::{AppId, PolicyError, ShellPolicy};
pub use render_context::{
    RENDER_CONTEXT_TTL_SECONDS, RenderRequest, issue_render_context, verify_render_context,
};
pub use replay_store::{
    InMemoryReplayStore, RedisReplayStore, ReplayKey, ReplayKeyRole, ReplayStore, ReplayStoreError,
};
pub use service_jwt::{
    SERVICE_JWT_AUDIENCE, SERVICE_JWT_OVERLAP_SECONDS, SERVICE_JWT_REFRESH_AFTER_SECONDS,
    SERVICE_JWT_TTL_SECONDS, SERVICE_TOKEN_HEADER, ServiceAuth, ServiceClaims, ServiceJwtError,
    ServiceSubject, ServiceTokenProvider, overlap_deadline, probe_status, require_service_identity,
    verify_service_jwt,
};
pub use token_ring::{Ed25519Signer, KeyRing, PublicKeyEntry, RingError, TokenSigner};
pub use upstream_context::{
    ContextError, UPSTREAM_CONTEXT_TTL_SECONDS, UpstreamKeyRing, UpstreamSubject,
};
