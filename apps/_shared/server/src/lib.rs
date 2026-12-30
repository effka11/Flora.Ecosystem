#![forbid(unsafe_code)]
//! Shared Rust shell substrate (`apps/_shared/server`, crate `flora-shell`).
//!
//! Stage 2B: one browser-facing auth edge per app plus a loopback internal
//! listener. The crate owns `ShellPolicy`, cookie/CSRF/CSP helpers,
//! listener/route partition, the epoch-check proxy and the shell key ring.
//! Production cutover is not part of this crate: the thin
//! `apps/social_web/server` and `apps/gov_web/server` binaries are scaffolded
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
//!   10-minute idempotency window; after it, [`form_token::AfterWindowPolicy`]
//!   answers `403` (`409` is in-flight only);
//! - [`form_rate_limit`] — anonymous per-IP+route fixed window over the replay
//!   store, fail closed (P0-D11);
//! - [`bridge_ticket`] — one-time messaging-origin ticket with origin/audience
//!   binding.
//!
//! P0-D11 (2026-11-22, content) is implemented for the after-window status and
//! the anonymous no-JS form guards: [`form_token::DEFAULT_AFTER_WINDOW_POLICY`]
//! is `403`, [`form_rate_limit`] is the per-IP+route fixed window over
//! [`replay_store`], and [`no_js_form`] carries the honeypot and the minimum
//! fill time. The live form route is not mounted yet, so the guards are
//! exported for wiring and recorded as residual. Redis HA provisioning and KMS
//! key distribution remain infrastructure work recorded in the degradation
//! runbook, not simulated in code.
//!
//! P4-3 live mounts the already-tested upstream trust pieces on the public
//! listener: [`front_door`] is the opt-in render path for residual Next.js
//! public pages (allowlisted prefixes, shell-owned document skeleton, kill
//! switch before the upstream call). Without `SHELL_FRONT_DOOR_*` configuration
//! the router has no fallback and behaves as before; production cutover and the
//! `/_internal/upstream/*` data plane stay residual.

// Generated from `artifacts/contracts/{shell,bff}` by `flora-contracts-schema`.
// The build script wraps the checked-in files so rustfmt never rewrites them.
include!(concat!(env!("OUT_DIR"), "/schema_include.rs"));

pub mod account_password;
pub mod assets;
pub mod auth_upstream;
pub mod bridge_gate;
pub mod bridge_ticket;
pub mod bridge_token;
pub mod communities_upstream;
pub mod content_upstream;
pub mod cookies;
pub mod csp;
pub mod csrf;
pub mod data_plane;
pub mod dev_assets;
pub mod epoch_check;
pub mod feed_upstream;
pub mod form_rate_limit;
pub mod form_runtime;
pub mod form_token;
pub mod front_door;
pub mod headers;
mod html;
pub mod ids;
pub mod kill_switch;
pub mod media_proxy;
pub mod messaging_proxy;
pub mod music_upstream;
pub mod no_js_form;
pub mod notifications_upstream;
pub mod people_upstream;
pub mod policy;
pub mod profile_upstream;
pub mod render;
pub mod render_context;
pub mod replay_store;
pub mod run;
pub mod service_jwt;
pub mod session_guard;
pub mod sessions;
pub mod sse;
pub mod sse_edge;
pub mod sse_supervisor;
pub mod sse_upstream;
pub mod token_ring;
pub mod unread_upstream;
pub mod upstream_context;
pub mod upstream_html;
pub mod upstream_response;

pub use account_password::{
    ACCOUNT_PASSWORD_TTL_SECONDS, AccountPasswordHandoff, MAX_ACCOUNT_PASSWORDS,
};
pub use assets::{
    ASSET_PREFIX, AssetError, MANIFEST_FILE, MESSAGING_ROUTE_GROUP, SOCIAL_ROUTE_GROUP, WasmAssets,
    serve_from,
};
pub use auth_upstream::{
    AUTH_LOGIN_PATH, AUTH_LOGOUT_PATH, AUTH_ME_PATH, AUTH_REFRESH_PATH,
    AUTH_TWO_FACTOR_ENABLE_PATH, AUTH_TWO_FACTOR_PATH, AUTH_TWO_FACTOR_SETUP_PATH,
    AUTH_UPSTREAM_MAX_BODY_BYTES, AUTH_UPSTREAM_TIMEOUT_SECONDS, AccountOutcome, AuthUpstream,
    AuthUpstreamError, EmailChangeStartOutcome, LoginOutcome, ProfileUpdate, RefreshOutcome,
    RegisterOutcome, RegisterVerifyOutcome, ReqwestAuthUpstream, ResetCompleteOutcome,
    ResetStartOutcome, ResetVerifyOutcome, SetupOutcome, ViewerOutcome, valid_account_email,
    valid_dev_hint, valid_flow_token,
};
pub use bridge_gate::{
    BRIDGE_EXCHANGE_PATH, BRIDGE_PREFLIGHT_MAX_AGE_SECONDS, BRIDGE_PROXY_ALLOW_HEADERS,
    BRIDGE_TICKET_PATH, MESSAGING_PROXY_ALLOW_HEADERS, MESSAGING_PROXY_ALLOW_METHODS,
    account_password, account_password_preflight, apply_cors, apply_messaging_cors, bearer_token,
    epoch_check_preflight, exchange, exchange_preflight, issue_ticket, messaging_origin_of,
    messaging_preflight,
};
pub use bridge_ticket::{
    BRIDGE_TICKET_TTL_SECONDS, BridgeTicketError, BridgeTicketRequest,
    apply_bridge_exchange_headers, consume_bridge_ticket, consume_bridge_ticket_for_origin,
    issue_bridge_ticket,
};
pub use bridge_token::{
    BRIDGE_ACCOUNT_PASSWORD_PATH, BRIDGE_E2E_MY_PUBLIC_KEY_PATH, BRIDGE_E2E_USER_PUBLIC_KEY_PREFIX,
    BRIDGE_E2E_USER_PUBLIC_KEY_SUFFIX, BRIDGE_EPOCH_CHECK_PATH, BRIDGE_MESSAGING_PREFIX,
    BRIDGE_TOKEN_AUDIENCE, BRIDGE_TOKEN_TTL_SECONDS, BridgeTokenBinding, BridgeTokenError,
    BridgeTokenRequest, bridge_e2e_public_key_path, bridge_scope_allows, issue_bridge_token,
    verify_bridge_token,
};
pub use communities_upstream::{
    COMMUNITIES_RECOMMENDED_PATH, COMMUNITIES_UPSTREAM_MAX_BODY_BYTES,
    COMMUNITIES_UPSTREAM_TIMEOUT_SECONDS, CommunitiesOutcome, CommunitiesUpstream,
    CommunitiesUpstreamError, ReqwestCommunitiesUpstream,
};
pub use content_upstream::{
    CONTENT_CREATE_POST_PATH, CONTENT_UPSTREAM_MAX_BODY_BYTES, CONTENT_UPSTREAM_TIMEOUT_SECONDS,
    ContentUpstream, ContentUpstreamError, CreatePostOutcome, ReqwestContentUpstream,
};
pub use cookies::{
    CLEAR_SITE_DATA, CookieError, clear_csrf_cookie, clear_refresh_cookie, csrf_cookie,
    read_cookie, refresh_cookie,
};
pub use csp::{
    CspError, PERMISSIONS_POLICY, REFERRER_POLICY, content_security_policy,
    content_security_policy_with_frames, frame_source,
};
pub use csrf::{CsrfError, constant_time_eq, new_csrf_token};
pub use data_plane::{
    CLIENT_SNAPSHOT_VERSION, DATA_PLANE_CACHE_CONTROL, DATA_PLANE_VARY, FetchReason,
    SNAPSHOT_ELEMENT_ID, SnapshotDisposition, SnapshotError, apply_data_plane_headers,
    parse_client_snapshot, render_snapshot_block, snapshot_disposition,
};
pub use epoch_check::{
    EPOCH_CHECK_BODY_LIMIT, EpochCheckResponse, EpochCheckUpstream, ReqwestEpochUpstream,
    SessionStore, ShellState, UpstreamError, internal_router, is_internal_path, public_router,
};
pub use form_rate_limit::{
    FORM_RATE_DAY_WINDOW_SECONDS, FORM_RATE_LIMIT_PER_DAY, FORM_RATE_LIMIT_PER_MINUTE,
    FORM_RATE_MINUTE_WINDOW_SECONDS, FormRateDecision, FormRateLimitConfig,
    FormRateLimitConfigError, FormRateLimiter,
};
pub use form_runtime::{
    FormFlowPort, FormFuture, FormRuntime, RedisFormRuntimeError, memory_form_runtime,
    redis_form_runtime,
};
pub use form_token::{
    AfterWindowPolicy, CompletedSubmission, DEFAULT_AFTER_WINDOW_POLICY,
    FORM_IDEMPOTENCY_WINDOW_SECONDS, FORM_TOKEN_CLOCK_SKEW_SECONDS, FORM_TOKEN_GOV_TTL_SECONDS,
    FORM_TOKEN_SOCIAL_TTL_SECONDS, FormAdmission, FormGateError, FormSubmissionGate,
    FormTokenBinding, FormTokenError, FormTokenRequest, VerifiedFormToken, apply_form_page_headers,
    issue_form_token, verify_form_token,
};
pub use front_door::{
    CONTENT_ELEMENT_ID, DEFAULT_FRONT_DOOR_MAX_BODY_BYTES, DEFAULT_FRONT_DOOR_TIMEOUT_SECONDS,
    DEFAULT_FRONT_DOOR_TITLE, ENV_FRONT_DOOR_MAX_BODY_BYTES, ENV_FRONT_DOOR_ROUTES,
    ENV_FRONT_DOOR_TIMEOUT_SECONDS, ENV_FRONT_DOOR_TITLE, ENV_FRONT_DOOR_UPSTREAM,
    FORWARDED_REQUEST_HEADERS, FrontDoor, FrontDoorConfig, FrontDoorConfigError, FrontDoorUpstream,
    FrontDoorUpstreamError, FrontDoorUpstreamResponse, ReqwestFrontDoorUpstream, access_log_line,
    document_skeleton,
};
pub use headers::{client_ip, is_same_origin_request, strip_client_identity};
pub use kill_switch::{
    GateError, MAINTENANCE_BODY, MAINTENANCE_CONTENT_TYPE, UpstreamDecision, UpstreamGate,
    UpstreamStop, maintenance_response,
};
pub use messaging_proxy::{
    MESSAGING_PROXY_CONNECT_TIMEOUT_SECONDS, MESSAGING_PROXY_REQUEST_HEADERS,
    MESSAGING_PROXY_RESPONSE_HEADERS, MessagingProxy, MessagingProxyError, is_forwardable_path,
};
pub use music_upstream::{
    MUSIC_ARTIST_PATH_PREFIX, MUSIC_CATALOG_PATH, MUSIC_GENRE_PATH_PREFIX,
    MUSIC_PLAYLIST_PATH_PREFIX, MUSIC_UPSTREAM_MAX_BODY_BYTES, MUSIC_UPSTREAM_TIMEOUT_SECONDS,
    MusicOutcome, MusicUpstream, MusicUpstreamError, ReqwestMusicUpstream,
};
pub use no_js_form::{
    DEFAULT_FORM_MIN_FILL_SECONDS, FORM_CSRF_FIELD, FORM_ENCTYPE, FORM_HONEYPOT_FIELD,
    FORM_ID_FIELD, FORM_METHOD_POST, FORM_TOKEN_FIELD, FormFieldKind, FormFieldSpec, FormFlowError,
    FormInspectionError, FormRejection, FormRenderError, FormSchema, FormSchemaError,
    POST_REDIRECT_STATUS, RenderedField, RenderedForm, VerifiedSubmission, observe_forms,
    redirect_after_post, rejection_response, render_form_prelude, rerender_form, submitted_field,
    verify_rendered_forms, verify_submission_request, verify_submission_timing,
};
pub use notifications_upstream::{
    NOTIFICATIONS_ACTION_MAX_BODY_BYTES, NOTIFICATIONS_DELETE_ALL_PATH, NOTIFICATIONS_LIST_PATH,
    NOTIFICATIONS_MARK_ALL_READ_PATH, NOTIFICATIONS_MARK_READ_SUFFIX,
    NOTIFICATIONS_SEARCH_MAX_CHARS, NOTIFICATIONS_UNREAD_MAX_BODY_BYTES, NOTIFICATIONS_UNREAD_PATH,
    NOTIFICATIONS_UPSTREAM_MAX_BODY_BYTES, NOTIFICATIONS_UPSTREAM_TIMEOUT_SECONDS,
    NotificationsActionOutcome, NotificationsCategory, NotificationsOutcome, NotificationsQuery,
    NotificationsUpstream, NotificationsUpstreamError, ReqwestNotificationsUpstream,
    valid_notification_uuid, valid_notifications_search,
};
pub use policy::{AppId, PolicyError, ShellPolicy};
pub use render::{
    COOKIE_VARY, ERROR_CACHE_CONTROL, FramePolicy, HtmlRenderer, LOCALE_VARY, OpenerPolicy,
    PILOT_CACHE_CONTROL, PRIVATE_CACHE_CONTROL, RenderError, render_document_with_body,
    render_error_response, render_response, render_response_with_body,
    render_response_with_body_and_cache, render_response_with_body_cache_and_frames, stylesheet,
};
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
pub use session_guard::{
    ACCESS_TOKEN_REFRESH_SKEW_SECONDS, AccessTokenOutcome, TokenResolver, access_token,
    parse_expires_at, session_is_live,
};
pub use sessions::{MAX_SESSIONS, MemorySessions, SESSION_TTL_SECONDS, SessionTokens};
pub use sse::{
    PublishReport, RedisSseBus, ResyncReason, SSE_LIVE_BUFFER, SSE_LIVE_RELAY_BUFFER,
    SSE_MAX_CONNECTIONS_PER_IP, SSE_MAX_CONNECTIONS_PER_USER, SSE_REPLAY_TTL_SECONDS,
    SSE_RESYNC_EVENT, SSE_RING_MAX_BYTES, SSE_RING_MAX_EVENTS, SseBus, SseBusError, SseBusFuture,
    SseConnectionGuard, SseError, SseHub, SseLimits, SseLiveEvent, SseLiveFrame, SseLiveReceiver,
    SseReplay, SseSubscription, encode_frame,
};
pub use sse_edge::{
    SSE_ALLOW_HEADERS, SSE_ALLOW_METHODS, SSE_EVENTS_PATH, SSE_KEEPALIVE_SECONDS,
    SSE_STREAM_LIFETIME_SECONDS, SSE_STREAM_MIN_LIFETIME_SECONDS,
};
pub use sse_supervisor::{
    SSE_UPSTREAM_RETRY_MAX, SSE_UPSTREAM_RETRY_START, SseAttachmentLease, SseSupervisor,
};
pub use sse_upstream::{
    ReqwestSseUpstream, SIGNALS_STREAM_PATH, SSE_UPSTREAM_CONNECT_TIMEOUT_SECONDS,
    SSE_UPSTREAM_MAX_FRAME_BYTES, SSE_UPSTREAM_QUEUE, SseUpstream, SseUpstreamConnection,
    SseUpstreamError, SseUpstreamFuture, UpstreamFrame, UpstreamParser, Utf8Decoder,
};
pub use token_ring::{Ed25519Signer, KeyRing, PublicKeyEntry, RingError, TokenSigner};
pub use unread_upstream::{
    MESSAGING_UNREAD_PATH, ReqwestUnreadUpstream, UNREAD_MAX_BODY_BYTES,
    UNREAD_UPSTREAM_TIMEOUT_SECONDS, UnreadCounts, UnreadUpstream, UnreadUpstreamError,
};
pub use upstream_context::{
    ContextError, UPSTREAM_CONTEXT_TTL_SECONDS, UpstreamKeyRing, UpstreamSubject,
};
pub use upstream_html::{
    ALLOWED_CONTENT_TAGS, ALLOWED_URL_SCHEMES, CONTENT_ID_PREFIX, DANGEROUS_CONSTRUCTS,
    DROPPED_CONTENT_TAGS, FORBIDDEN_ATTRIBUTES, RewriteError, RewriteLimits, RewriteReport,
    RewrittenFragment, ScanError, UpstreamHtmlPolicy, is_rewritable_content_type, rewrite_body,
    rewrite_fragment, verify_sanitized,
};
pub use upstream_response::{
    PAGE_CACHE_CONTROL, PAGE_CONTENT_TYPE, PAGE_VARY, PROPAGATED_UPSTREAM_HEADERS,
    RedirectAllowlist, ResponseHeaderError, STRIPPED_UPSTREAM_HEADERS,
    apply_rewritten_page_headers, sanitize_upstream_response_headers,
};
