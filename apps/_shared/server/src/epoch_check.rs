//! Shell listeners, health and the `/api/fscp/epoch-check` proxy.
//!
//! Public listener: browser-facing health + epoch-check (same-origin, CSRF,
//! rate limit, session-bound Bearer). Internal listener: read-only key ring.
//! `flora-api` internal routes are never exposed on the public listener.

use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use flora_client_http::{epoch_check_request_with_service, forwardable_response_header};
use serde_json::json;

use crate::auth_upstream::AuthUpstream;
use crate::bridge_token::{BRIDGE_EPOCH_CHECK_PATH, verify_bridge_token};
use crate::cookies::read_cookie;
use crate::csrf;
use crate::form_runtime::FormFlowPort;
use crate::front_door::FrontDoor;
use crate::headers::{client_ip, is_same_origin_request, strip_client_identity};
use crate::policy::ShellPolicy;
use crate::replay_store::ReplayStore;
use crate::service_jwt::{ServiceTokenProvider, unix_now};
use crate::session_guard::{self, AccessTokenOutcome};
use crate::sessions::SessionTokens;
use crate::upstream_context::UpstreamKeyRing;

/// Maximum accepted epoch-check body.
pub const EPOCH_CHECK_BODY_LIMIT: usize = 64 * 1024;

/// Maximum accepted response body read from the upstream epoch check; a
/// compromised or wedged upstream cannot grow shell memory without bound.
pub const EPOCH_CHECK_UPSTREAM_MAX_BODY_BYTES: usize = 256 * 1024;

/// Boxed upstream future.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Upstream response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpochCheckResponse {
    /// Status code.
    pub status: u16,
    /// Response body.
    pub body: Vec<u8>,
    /// Forwarded `Content-Type`.
    pub content_type: Option<String>,
    /// Forwarded `Retry-After`.
    pub retry_after: Option<String>,
}

/// Upstream failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamError {
    /// Transport/URL failure.
    Unavailable,
}

/// Internal `flora-api` epoch-check transport.
pub trait EpochCheckUpstream: Send + Sync {
    /// Performs one `POST /_internal/fscp/epoch-check`.
    fn check<'a>(
        &'a self,
        access_token: &'a str,
        body: &'a [u8],
    ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>>;
}

/// Shell session store port (real store lands with the auth-edge cutover).
///
/// The browser carries only an opaque id; token material stays here. Stores
/// that only resolve an access token keep the read-only defaults, so guarded
/// routes fail closed instead of inventing a refresh path.
pub trait SessionStore: Send + Sync {
    /// Access token for a session id.
    fn access_token(&self, session_id: &str) -> Option<String> {
        self.tokens(session_id)
            .map(|tokens| tokens.access_token)
            .filter(|token| !token.is_empty())
    }

    /// Live token pair for a session id (access, refresh, access expiry).
    fn tokens(&self, _session_id: &str) -> Option<SessionTokens> {
        None
    }

    /// Creates a server-side session and returns its opaque id.
    ///
    /// Read-only stores return `None`; the login route then fails closed with
    /// `503` instead of issuing a cookie it cannot resolve.
    fn create_session(&self, _tokens: SessionTokens) -> Option<String> {
        None
    }

    /// Replaces the token pair only when the stored refresh token still equals
    /// `current_refresh`, and reports whether the rotation happened.
    ///
    /// The compare-and-swap keeps two concurrent refreshes from installing the
    /// same rotated family twice; the loser reads the winning pair instead.
    fn rotate_if_current(
        &self,
        _session_id: &str,
        _current_refresh: &str,
        _tokens: SessionTokens,
    ) -> bool {
        false
    }

    /// Removes a session (logout or a rejected refresh); reports whether it
    /// existed.
    fn remove_session(&self, _session_id: &str) -> bool {
        false
    }
}

/// Shared shell state.
#[derive(Clone)]
pub struct ShellState {
    /// Per-app policy.
    pub policy: Arc<ShellPolicy>,
    /// Session tokens.
    pub sessions: Arc<dyn SessionStore>,
    /// Upstream transport.
    pub upstream: Arc<dyn EpochCheckUpstream>,
    /// `UpstreamContext` key ring (also serves the internal public ring).
    pub keys: Arc<UpstreamKeyRing>,
    /// Fixed-window rate limiter.
    pub rate: Arc<RateLimiter>,
    /// Residual Next.js render path; `None` keeps the historical behaviour.
    pub front_door: Option<Arc<FrontDoor>>,
    /// Opt-in route-group wasm assets; `None` mounts no `/flora-assets/*` route.
    pub assets: Option<Arc<crate::assets::WasmAssets>>,
    /// Auth upstream; `None` keeps auth routes unmounted/disabled.
    pub auth: Option<Arc<dyn AuthUpstream>>,
    /// Content write upstream; `None` keeps the composer disabled (fail closed).
    pub content: Option<Arc<dyn crate::content_upstream::ContentUpstream>>,
    /// Form token/idempotency/rate-limit runtime; `None` disables shell forms.
    pub forms: Option<Arc<dyn FormFlowPort>>,
    /// Shared replay store for the origin bridge; `None` disables bridge routes.
    pub replay: Option<Arc<dyn ReplayStore>>,
    /// Sign-in password handoff the messaging origin reads once to restore the
    /// account key backup on a fresh browser.
    pub account_passwords: Arc<crate::account_password::AccountPasswordHandoff>,
    /// Fixed-window limit for the bridge endpoints.
    pub bridge_rate: Arc<RateLimiter>,
    /// Fixed-window limit for the messaging proxy (`/api/messaging/*`).
    pub messaging_rate: Arc<RateLimiter>,
    /// Messaging-origin proxy; `None` keeps `/api/messaging/*` unmounted.
    pub messaging: Option<Arc<crate::messaging_proxy::MessagingProxy>>,
    /// Public media proxy (`flora-api` images); `None` keeps `/api/auth/*`
    /// public media reads unmounted.
    pub media: Option<Arc<crate::media_proxy::MediaProxy>>,
    /// Fixed-window limit for opening `/api/events` SSE connections.
    pub sse_rate: Arc<RateLimiter>,
    /// SSE edge; `None` keeps `/api/events` unmounted.
    pub sse: Option<Arc<crate::sse_supervisor::SseSupervisor>>,
    /// Unread counter upstream for the dashboard sidebar badges; `None` renders
    /// both counters as 0.
    pub unread: Option<Arc<dyn crate::unread_upstream::UnreadUpstream>>,
    /// Notification inbox upstream; `None` keeps `/notifications` unmounted.
    pub notifications: Option<Arc<dyn crate::notifications_upstream::NotificationsUpstream>>,
    /// Fixed-window limit for the `/api/notifications` refresh route.
    pub notifications_rate: Arc<RateLimiter>,
    /// Fixed-window limit for user action mutations (`/api/people/*`).
    pub actions_rate: Arc<RateLimiter>,
    /// Fixed-window limit for anonymous `/profile/{username}` page reads.
    pub profile_rate: Arc<RateLimiter>,
    /// Feed upstream; `None` keeps `/feed` unmounted (fail closed).
    pub feed: Option<Arc<dyn crate::feed_upstream::FeedUpstream>>,
    /// Community recommendation upstream; `None` keeps the recommendations read
    /// unmounted (fail closed).
    pub communities: Option<Arc<dyn crate::communities_upstream::CommunitiesUpstream>>,
    /// Music catalog/genre-page upstream; `None` keeps the music reads unmounted
    /// (fail closed).
    pub music: Option<Arc<dyn crate::music_upstream::MusicUpstream>>,
    /// Public profile and profile-wall upstream; `None` keeps the profile routes
    /// unmounted (fail closed).
    pub profile: Option<Arc<dyn crate::profile_upstream::ProfileUpstream>>,
    /// People search/recommended upstream; `None` keeps `/people` unmounted
    /// (fail closed).
    pub people: Option<Arc<dyn crate::people_upstream::PeopleUpstream>>,
    /// Dev-only Next asset tree (`SHELL_DEV_WEB_DIR`); `None` in production
    /// where nginx owns `/_next/static/*` and the public logo.
    pub dev_web: Option<Arc<crate::dev_assets::DevWebAssets>>,
}

impl ShellState {
    /// Builds state from its ports.
    #[must_use]
    pub fn new(
        policy: ShellPolicy,
        sessions: Arc<dyn SessionStore>,
        upstream: Arc<dyn EpochCheckUpstream>,
        keys: Arc<UpstreamKeyRing>,
    ) -> Self {
        let rate = Arc::new(RateLimiter::new(policy.epoch_check_limit_per_minute));
        let bridge_rate = Arc::new(RateLimiter::new(policy.bridge_limit_per_minute));
        let messaging_rate = Arc::new(RateLimiter::new(policy.messaging_proxy_limit_per_minute));
        let sse_rate = Arc::new(RateLimiter::new(policy.sse_connect_limit_per_minute));
        let notifications_rate = Arc::new(RateLimiter::new(policy.notifications_limit_per_minute));
        let actions_rate = Arc::new(RateLimiter::new(120));
        let profile_rate = Arc::new(RateLimiter::new(policy.profile_limit_per_minute));
        Self {
            policy: Arc::new(policy),
            sessions,
            upstream,
            keys,
            rate,
            front_door: None,
            assets: None,
            auth: None,
            content: None,
            forms: None,
            replay: None,
            account_passwords: Arc::new(crate::account_password::AccountPasswordHandoff::new()),
            bridge_rate,
            messaging_rate,
            messaging: None,
            media: None,
            sse_rate,
            sse: None,
            unread: None,
            notifications: None,
            notifications_rate,
            actions_rate,
            profile_rate,
            feed: None,
            communities: None,
            music: None,
            profile: None,
            people: None,
            dev_web: None,
        }
    }

    /// Mounts the opt-in route-group wasm asset registry.
    #[must_use]
    pub fn with_assets(mut self, assets: Arc<crate::assets::WasmAssets>) -> Self {
        self.assets = Some(assets);
        self
    }

    /// Mounts the opt-in front-door render path.
    #[must_use]
    pub fn with_front_door(mut self, front_door: Arc<FrontDoor>) -> Self {
        self.front_door = Some(front_door);
        self
    }

    /// Mounts the auth upstream used by shell-owned auth routes.
    #[must_use]
    pub fn with_auth(mut self, auth: Arc<dyn AuthUpstream>) -> Self {
        self.auth = Some(auth);
        self
    }

    /// Mounts the content write upstream used by the no-JS composer.
    #[must_use]
    pub fn with_content(
        mut self,
        content: Arc<dyn crate::content_upstream::ContentUpstream>,
    ) -> Self {
        self.content = Some(content);
        self
    }

    /// Mounts the shell form flow (tokens, idempotency, anonymous limit).
    #[must_use]
    pub fn with_forms(mut self, forms: Arc<dyn FormFlowPort>) -> Self {
        self.forms = Some(forms);
        self
    }

    /// Mounts the dev-only Next asset tree served beside the shell.
    #[must_use]
    pub fn with_dev_web(mut self, dev_web: Arc<crate::dev_assets::DevWebAssets>) -> Self {
        self.dev_web = Some(dev_web);
        self
    }

    /// Mounts the public read-only media proxy.
    #[must_use]
    pub fn with_media(mut self, media: Arc<crate::media_proxy::MediaProxy>) -> Self {
        self.media = Some(media);
        self
    }

    /// Mounts the origin-bridge replay store (tickets and bridge tokens).
    #[must_use]
    pub fn with_replay(mut self, replay: Arc<dyn ReplayStore>) -> Self {
        self.replay = Some(replay);
        self
    }

    /// Mounts the messaging-origin proxy; requires the bridge replay store.
    #[must_use]
    pub fn with_messaging(
        mut self,
        messaging: Arc<crate::messaging_proxy::MessagingProxy>,
    ) -> Self {
        self.messaging = Some(messaging);
        self
    }

    /// Mounts the SSE edge (hub + upstream supervisor).
    #[must_use]
    pub fn with_sse(mut self, sse: Arc<crate::sse_supervisor::SseSupervisor>) -> Self {
        self.sse = Some(sse);
        self
    }

    /// Mounts the unread counter upstream used by the dashboard sidebar badges.
    #[must_use]
    pub fn with_unread(mut self, unread: Arc<dyn crate::unread_upstream::UnreadUpstream>) -> Self {
        self.unread = Some(unread);
        self
    }

    /// Mounts the notification inbox upstream used by `/notifications` and
    /// `/api/notifications`.
    #[must_use]
    pub fn with_notifications(
        mut self,
        notifications: Arc<dyn crate::notifications_upstream::NotificationsUpstream>,
    ) -> Self {
        self.notifications = Some(notifications);
        self
    }

    /// Mounts the feed upstream used by `/feed`.
    #[must_use]
    pub fn with_feed(mut self, feed: Arc<dyn crate::feed_upstream::FeedUpstream>) -> Self {
        self.feed = Some(feed);
        self
    }

    /// Mounts the community recommendation upstream used by `/communities`.
    #[must_use]
    pub fn with_communities(
        mut self,
        communities: Arc<dyn crate::communities_upstream::CommunitiesUpstream>,
    ) -> Self {
        self.communities = Some(communities);
        self
    }

    /// Mounts the music catalog/genre-page upstream used by the music routes.
    #[must_use]
    pub fn with_music(mut self, music: Arc<dyn crate::music_upstream::MusicUpstream>) -> Self {
        self.music = Some(music);
        self
    }

    /// Mounts the public profile and profile-wall upstream used by
    /// `/profile/{username}` and `/profile`.
    #[must_use]
    pub fn with_profile(
        mut self,
        profile: Arc<dyn crate::profile_upstream::ProfileUpstream>,
    ) -> Self {
        self.profile = Some(profile);
        self
    }

    /// Mounts the people search/recommended upstream used by `/people`.
    #[must_use]
    pub fn with_people(mut self, people: Arc<dyn crate::people_upstream::PeopleUpstream>) -> Self {
        self.people = Some(people);
        self
    }
}

/// Browser-facing router.
///
/// The front door, when configured, is the router fallback: unmatched paths are
/// never proxied unless they are inside an allowlisted public prefix, and a
/// stopped route is answered with maintenance before any upstream call.
pub fn public_router(state: ShellState) -> Router {
    public_router_with(state, Router::new())
}

/// Browser-facing router with app-specific SSR pages merged before the
/// optional front-door fallback.
pub fn public_router_with(state: ShellState, pages: Router<ShellState>) -> Router {
    let has_front_door = state.front_door.is_some();
    let has_assets = state.assets.is_some();
    let bridge = state.policy.messaging_origin.is_some() && state.replay.is_some();
    let messaging = bridge && state.messaging.is_some();
    let epoch = if bridge {
        post(epoch_check).options(crate::bridge_gate::epoch_check_preflight)
    } else {
        post(epoch_check)
    };
    let mut router = Router::new()
        .route("/health", get(health))
        .route("/api/fscp/epoch-check", epoch)
        .merge(pages);
    if bridge {
        router = router
            .route(
                crate::bridge_gate::BRIDGE_TICKET_PATH,
                post(crate::bridge_gate::issue_ticket),
            )
            .route(
                crate::bridge_gate::BRIDGE_EXCHANGE_PATH,
                post(crate::bridge_gate::exchange).options(crate::bridge_gate::exchange_preflight),
            )
            .route(
                crate::bridge_token::BRIDGE_ACCOUNT_PASSWORD_PATH,
                post(crate::bridge_gate::account_password)
                    .options(crate::bridge_gate::account_password_preflight),
            );
    }
    if messaging {
        router = router
            .route(
                "/api/messaging/{*path}",
                any(crate::messaging_proxy::forward),
            )
            // Messaging-owned E2E public key routes keep their upstream legacy
            // paths; the proxy matches them by exact shape and rejects anything
            // else under `/api/auth/` (`bridge_token.rs`).
            .route(
                crate::bridge_token::BRIDGE_E2E_MY_PUBLIC_KEY_PATH,
                any(crate::messaging_proxy::forward),
            )
            .route(
                "/api/auth/users/{user_uuid}/e2e-public-key",
                any(crate::messaging_proxy::forward),
            );
    }
    if state.media.is_some() {
        router = router.route("/api/auth/{*path}", get(crate::media_proxy::forward));
    }
    if state.dev_web.is_some() {
        router = router
            .route("/_next/static/{*path}", get(crate::dev_assets::next_static))
            .route("/logo-mark.svg", get(crate::dev_assets::public_logo_mark));
    }
    if has_assets {
        router = router.route("/flora-assets/{*path}", get(crate::assets::serve));
    }
    if state.sse.is_some() {
        router = router.route(
            crate::sse_edge::SSE_EVENTS_PATH,
            get(crate::sse_edge::events).options(crate::sse_edge::preflight),
        );
    }
    let router = router.layer(DefaultBodyLimit::max(EPOCH_CHECK_BODY_LIMIT));
    let router = if has_front_door {
        router.fallback(front_door_render)
    } else {
        router
    };
    router.with_state(state)
}

/// Loopback/internal router (key distribution).
pub fn internal_router(state: ShellState) -> Router {
    Router::new()
        .route("/_internal/keys/upstream", get(upstream_keys))
        .with_state(state)
}

/// Whether a path is an internal shell route.
#[must_use]
pub fn is_internal_path(path: &str) -> bool {
    path.starts_with("/_internal/")
}

async fn health(State(state): State<ShellState>) -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "app": state.policy.app.as_str(),
        "mode": "stage2b-shell-scaffold",
    }))
}

async fn front_door_render(State(state): State<ShellState>, request: Request) -> Response {
    match &state.front_door {
        Some(front_door) => front_door.render(request).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn upstream_keys(State(state): State<ShellState>) -> impl IntoResponse {
    Json(state.keys.public_ring())
}

async fn epoch_check(
    State(state): State<ShellState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let ip = client_ip(&headers, addr.ip());
    if let Some(origin) = crate::bridge_gate::messaging_origin_of(&state, &headers) {
        let mut response = bridge_epoch_check(&state, ip, &headers, body, &origin).await;
        crate::bridge_gate::apply_cors(
            &mut response,
            &origin,
            crate::bridge_gate::BRIDGE_PROXY_ALLOW_HEADERS,
        );
        return response;
    }
    if !is_same_origin_request(&state.policy, &headers) {
        return error_response(
            StatusCode::FORBIDDEN,
            "cross-origin epoch-check is not allowed",
        );
    }
    if let Err(error) = csrf::verify(&state.policy, &headers) {
        return error_response(StatusCode::FORBIDDEN, &format!("csrf: {error}"));
    }

    if !state.rate.allow(ip) {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "epoch-check rate limit");
        response
            .headers_mut()
            .insert(http::header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }

    let cookie_header = headers
        .get(http::header::COOKIE)
        .and_then(|value| value.to_str().ok());
    let Some(session_id) = read_cookie(cookie_header, &state.policy.session_cookie) else {
        return error_response(StatusCode::UNAUTHORIZED, "authentication required");
    };
    let Some(access_token) = state.sessions.access_token(session_id) else {
        return error_response(StatusCode::UNAUTHORIZED, "session is not active");
    };

    let body = body.to_vec();
    match state.upstream.check(&access_token, &body).await {
        Ok(upstream) => upstream_response(upstream),
        Err(_) => error_response(StatusCode::BAD_GATEWAY, "flora-api upstream unavailable"),
    }
}

/// Epoch check presented by the messaging origin with a bridge token instead
/// of the shell cookie (`origin_bridge.md` §2 item 4).
async fn bridge_epoch_check(
    state: &ShellState,
    client_ip: IpAddr,
    headers: &HeaderMap,
    body: Bytes,
    origin: &str,
) -> Response {
    if !state.bridge_rate.allow(client_ip) {
        let mut response = error_response(StatusCode::TOO_MANY_REQUESTS, "epoch-check rate limit");
        response
            .headers_mut()
            .insert(http::header::RETRY_AFTER, HeaderValue::from_static("60"));
        return response;
    }
    let Some(token) = crate::bridge_gate::bearer_token(headers) else {
        return error_response(StatusCode::UNAUTHORIZED, "bridge token required");
    };
    let Some(store) = &state.replay else {
        return error_response(StatusCode::UNAUTHORIZED, "bridge store unavailable");
    };
    if !crate::bridge_token::bridge_scope_allows(BRIDGE_EPOCH_CHECK_PATH) {
        return error_response(StatusCode::FORBIDDEN, "bridge scope");
    }
    let Ok(binding) = verify_bridge_token(store.as_ref(), token, unix_now(), origin).await else {
        return error_response(StatusCode::UNAUTHORIZED, "bridge token is not accepted");
    };
    let access_token = match session_guard::access_token(state, &binding.session_id).await {
        AccessTokenOutcome::Token(token) => token,
        AccessTokenOutcome::Unauthenticated => {
            return error_response(StatusCode::UNAUTHORIZED, "session is not active");
        }
        AccessTokenOutcome::Unavailable => {
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "session refresh unavailable",
            );
        }
    };
    match state.upstream.check(&access_token, &body).await {
        Ok(upstream) => upstream_response(upstream),
        Err(_) => error_response(StatusCode::BAD_GATEWAY, "flora-api upstream unavailable"),
    }
}

fn upstream_response(upstream: EpochCheckResponse) -> Response {
    let status = StatusCode::from_u16(upstream.status).unwrap_or(StatusCode::BAD_GATEWAY);
    let mut response = Response::new(axum::body::Body::from(upstream.body));
    *response.status_mut() = status;
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    if let Some(content_type) = upstream.content_type
        && let Ok(value) = HeaderValue::from_str(&content_type)
    {
        response
            .headers_mut()
            .insert(http::header::CONTENT_TYPE, value);
    }
    if let Some(retry_after) = upstream.retry_after
        && let Ok(value) = HeaderValue::from_str(&retry_after)
    {
        response
            .headers_mut()
            .insert(http::header::RETRY_AFTER, value);
    }
    response
}

fn error_response(status: StatusCode, message: &str) -> Response {
    let mut response = (status, Json(json!({ "error": message }))).into_response();
    response.headers_mut().insert(
        http::header::CACHE_CONTROL,
        HeaderValue::from_static("no-store"),
    );
    response
}

/// Fixed-window IP rate limiter.
#[derive(Debug)]
pub struct RateLimiter {
    limit: u32,
    window: Duration,
    state: Mutex<RateLimiterState>,
}

#[derive(Debug)]
struct RateLimiterState {
    buckets: HashMap<IpAddr, (Instant, u32)>,
    last_cleanup: Instant,
}

/// Hard ceiling of distinct IP buckets per limiter; new keys fail closed once
/// the map is full so a rotating-IP flood cannot grow memory without bound.
pub const RATE_LIMITER_MAX_BUCKETS: usize = 10_000;

impl RateLimiter {
    /// Limiter with a 60-second window.
    #[must_use]
    pub fn new(limit: u32) -> Self {
        Self {
            limit,
            window: Duration::from_secs(60),
            state: Mutex::new(RateLimiterState {
                buckets: HashMap::new(),
                last_cleanup: Instant::now(),
            }),
        }
    }

    /// Counts one request; returns `false` when the limit is exceeded or the
    /// bucket table is saturated by distinct keys.
    #[must_use]
    pub fn allow(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if now.duration_since(state.last_cleanup) >= self.window {
            state
                .buckets
                .retain(|_, (start, _)| now.duration_since(*start) < self.window);
            state.last_cleanup = now;
        }
        if !state.buckets.contains_key(&ip) && state.buckets.len() >= RATE_LIMITER_MAX_BUCKETS {
            return false;
        }
        let entry = state.buckets.entry(ip).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.window {
            *entry = (now, 0);
        }
        if entry.1 >= self.limit {
            return false;
        }
        entry.1 += 1;
        true
    }
}

/// `reqwest` transport used by the thin binaries.
#[derive(Debug, Clone)]
pub struct ReqwestEpochUpstream {
    base_url: String,
    client: reqwest::Client,
    service: Option<Arc<ServiceTokenProvider>>,
}

impl ReqwestEpochUpstream {
    /// Builds the transport.
    ///
    /// # Errors
    ///
    /// Returns [`flora_client_http::HttpError`] for a malformed base URL.
    pub fn new(base_url: impl Into<String>) -> Result<Self, flora_client_http::HttpError> {
        let base_url = base_url.into();
        flora_client_http::join_url(&base_url, "/")?;
        Ok(Self {
            base_url,
            client: reqwest::Client::new(),
            service: None,
        })
    }

    /// Attaches the shell service identity presented to `flora-api`.
    #[must_use]
    pub fn with_service(mut self, provider: Arc<ServiceTokenProvider>) -> Self {
        self.service = Some(provider);
        self
    }
}

impl EpochCheckUpstream for ReqwestEpochUpstream {
    fn check<'a>(
        &'a self,
        access_token: &'a str,
        body: &'a [u8],
    ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
        Box::pin(async move {
            let service_token = match self.service.as_ref() {
                Some(provider) => Some(
                    provider
                        .token(unix_now())
                        .map_err(|_| UpstreamError::Unavailable)?,
                ),
                None => None,
            };
            let request = epoch_check_request_with_service(
                &self.base_url,
                access_token,
                service_token.as_deref(),
                body,
            )
            .map_err(|_| UpstreamError::Unavailable)?;
            let mut builder = self.client.request(reqwest::Method::POST, &request.url);
            for (name, value) in &request.headers {
                builder = builder.header(name, value);
            }
            let mut response = builder
                .body(request.body)
                .send()
                .await
                .map_err(|_| UpstreamError::Unavailable)?;
            let status = response.status().as_u16();
            let content_type = response
                .headers()
                .get(http::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            let retry_after = response
                .headers()
                .get(http::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| UpstreamError::Unavailable)?
            {
                if body.len().saturating_add(chunk.len()) > EPOCH_CHECK_UPSTREAM_MAX_BODY_BYTES {
                    return Err(UpstreamError::Unavailable);
                }
                body.extend_from_slice(&chunk);
            }
            Ok(EpochCheckResponse {
                status,
                body,
                content_type,
                retry_after,
            })
        })
    }
}

/// Filters upstream headers to the browser-safe allowlist.
#[must_use]
pub fn forwardable_headers(headers: &HeaderMap) -> HeaderMap {
    let mut forwarded = HeaderMap::new();
    for (name, value) in headers {
        if forwardable_response_header(name.as_str()) {
            forwarded.insert(name.clone(), value.clone());
        }
    }
    forwarded
}

/// Sanitizes a client header map in place (re-export for adapters).
pub fn sanitize_client_headers(headers: &mut HeaderMap) {
    strip_client_identity(headers);
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    struct MockSessions;

    impl SessionStore for MockSessions {
        fn access_token(&self, session_id: &str) -> Option<String> {
            (session_id == "session-1").then(|| "access-1".to_string())
        }
    }

    #[derive(Default)]
    struct MockUpstream {
        seen: Mutex<Vec<(String, Vec<u8>)>>,
    }

    impl EpochCheckUpstream for MockUpstream {
        fn check<'a>(
            &'a self,
            access_token: &'a str,
            body: &'a [u8],
        ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .expect("lock")
                    .push((access_token.to_string(), body.to_vec()));
                Ok(EpochCheckResponse {
                    status: 200,
                    body: br#"{"ok":true}"#.to_vec(),
                    content_type: Some("application/json".to_string()),
                    retry_after: None,
                })
            })
        }
    }

    fn state(limit: u32) -> (ShellState, Arc<MockUpstream>) {
        let upstream = Arc::new(MockUpstream::default());
        let mut policy = ShellPolicy::social();
        policy.epoch_check_limit_per_minute = limit;
        let messaging_limit = policy.messaging_proxy_limit_per_minute;
        let keys = Arc::new(
            UpstreamKeyRing::new("kid-a", SigningKey::from_bytes(&[7_u8; 32])).expect("ring"),
        );
        (
            ShellState {
                policy: Arc::new(policy),
                sessions: Arc::new(MockSessions),
                upstream: upstream.clone(),
                keys,
                rate: Arc::new(RateLimiter::new(limit)),
                bridge_rate: Arc::new(RateLimiter::new(30)),
                messaging_rate: Arc::new(RateLimiter::new(messaging_limit)),
                sse_rate: Arc::new(RateLimiter::new(60)),
                front_door: None,
                assets: None,
                auth: None,
                content: None,
                forms: None,
                replay: None,
                account_passwords: Arc::new(crate::account_password::AccountPasswordHandoff::new()),
                messaging: None,
                media: None,
                sse: None,
                unread: None,
                notifications: None,
                notifications_rate: Arc::new(RateLimiter::new(120)),
                actions_rate: Arc::new(RateLimiter::new(120)),
                profile_rate: Arc::new(RateLimiter::new(120)),
                feed: None,
                communities: None,
                music: None,
                profile: None,
                people: None,
                dev_web: None,
            },
            upstream,
        )
    }

    fn mutation(uri: &str) -> axum::http::request::Builder {
        Request::builder()
            .method("POST")
            .uri(uri)
            .header("origin", "https://social.flora-s.net")
            .header(
                "cookie",
                "__Host-flora_csrf=abc; __Host-flora_refresh=session-1",
            )
            .header("x-flora-csrf", "abc")
            .header("content-type", "application/json")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
    }

    async fn body(response: Response) -> (StatusCode, HeaderMap, Vec<u8>) {
        let status = response.status();
        let headers = response.headers().clone();
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes()
            .to_vec();
        (status, headers, body)
    }

    #[tokio::test]
    async fn valid_epoch_check_forwards_session_bearer_and_body() {
        let (state, upstream) = state(60);
        let request = mutation("/api/fscp/epoch-check")
            .body(Body::from(r#"{"epoch":1}"#))
            .expect("request");
        let response = public_router(state)
            .oneshot(request)
            .await
            .expect("response");
        let (status, headers, body) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, br#"{"ok":true}"#);
        assert_eq!(
            headers.get("cache-control").and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
        assert_eq!(
            headers.get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        assert_eq!(
            *upstream.seen.lock().expect("lock"),
            vec![("access-1".to_string(), br#"{"epoch":1}"#.to_vec())]
        );
    }

    #[tokio::test]
    async fn rejects_cross_origin_missing_csrf_and_missing_session() {
        let (state, _) = state(60);
        let router = public_router(state);

        let request = Request::builder()
            .method("POST")
            .uri("/api/fscp/epoch-check")
            .header("origin", "https://evil.example")
            .header(
                "cookie",
                "__Host-flora_csrf=abc; __Host-flora_refresh=session-1",
            )
            .header("x-flora-csrf", "abc")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(request).await.expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let request = Request::builder()
            .method("POST")
            .uri("/api/fscp/epoch-check")
            .header("origin", "https://social.flora-s.net")
            .header("cookie", "__Host-flora_refresh=session-1")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::empty())
            .expect("request");
        let response = router.clone().oneshot(request).await.expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let request = Request::builder()
            .method("POST")
            .uri("/api/fscp/epoch-check")
            .header("origin", "https://social.flora-s.net")
            .header(
                "cookie",
                "__Host-flora_csrf=abc; __Host-flora_refresh=session-unknown",
            )
            .header("x-flora-csrf", "abc")
            .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 4000))))
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(request).await.expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn rate_limit_returns_429_with_retry_after() {
        let (state, _) = state(1);
        let router = public_router(state);
        let first = mutation("/api/fscp/epoch-check")
            .body(Body::from("{}"))
            .expect("request");
        assert_eq!(
            router.clone().oneshot(first).await.expect("first").status(),
            StatusCode::OK
        );
        let second = mutation("/api/fscp/epoch-check")
            .body(Body::from("{}"))
            .expect("request");
        let response = router.oneshot(second).await.expect("second");
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(
            response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok()),
            Some("60")
        );
    }

    #[tokio::test]
    async fn listener_partition_and_key_ring() {
        let (state, _) = state(60);
        let public = public_router(state.clone());
        let internal = internal_router(state);

        let request = Request::builder()
            .uri("/_internal/keys/upstream")
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            public.oneshot(request).await.expect("public").status(),
            StatusCode::NOT_FOUND
        );

        let request = Request::builder()
            .uri("/health")
            .body(Body::empty())
            .expect("request");
        assert_eq!(
            internal
                .clone()
                .oneshot(request)
                .await
                .expect("internal")
                .status(),
            StatusCode::NOT_FOUND
        );

        let request = Request::builder()
            .uri("/_internal/keys/upstream")
            .body(Body::empty())
            .expect("request");
        let response = internal.oneshot(request).await.expect("keys");
        let (status, _, body) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(json[0]["kid"], "kid-a");
        assert_eq!(json[0]["status"], "active");
        assert!(json[0].get("public_key").is_some());
    }
}
