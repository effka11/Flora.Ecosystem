//! Media sign / media-byte surface (`documents/media/signed-urls.md` §1, §3, §4, §4.1).
//!
//! Routing only: the owner of a `media_id` is selected by its namespace prefix
//! (`cnt_` → content, `msg_` → messaging), and the request is handed to that
//! module's signer. No access decision, no signing key and no byte storage live
//! here; cross-module delegation is impossible because one request item is
//! dispatched to exactly one owner.
//!
//! Surfaces:
//!
//! - `POST /_internal/media/sign`, `POST /_internal/media/sign/batch` and
//!   `GET /_internal/media/bytes/{media_id}` are shell-facing only; the host
//!   listener mounts them behind the shell service guard.
//! - `POST /media/sign` is native-public only, Bearer-gated and rate-limited.
//!
//! The byte route is a capability check: the signed URL is verified by the owner
//! module before any byte is returned. It never reads cookies, never sets a
//! cookie and never logs the query string.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Extension, Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use flora_content::ContentMediaSigning;
use flora_messaging::MessagingMediaSigner;
use flora_shared::config::FloraConfig;
use flora_shared::media_signing::{
    InMemoryMediaSigningKeyRing, MediaByte, MediaSignError, MediaSigningHost, MediaSigningKeyRing,
};
use media_signing_contracts::url::{
    MEDIA_PUBLIC_URL_MAX_TTL_SECONDS, MEDIA_URL_PATH_PREFIX, MediaUrl,
};
use media_signing_contracts::{
    MediaOwnerModule, MediaSignBatchRequest, MediaSignBatchResponse, MediaSignRequest,
    MediaSignResponse,
};
use serde_json::json;
use uuid::Uuid;

/// Boxed future used by the owner seam; no extra runtime dependency needed.
pub(crate) type BoxFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// Config switch for the whole media surface.
pub const MEDIA_SIGNING_ENABLED_KEY: &str = "Media:Signing:Enabled";
/// Deployment media origin used in signed URLs.
pub const MEDIA_SIGNING_ORIGIN_KEY: &str = "Media:Signing:MediaOrigin";
/// Signing key id suffix for `flora-content` (namespaced to `content:<id>`).
pub const MEDIA_SIGNING_CONTENT_KID_KEY: &str = "Media:Signing:ContentKid";
/// Signing seed for `flora-content` (base64url-unpadded 32 bytes).
pub const MEDIA_SIGNING_CONTENT_SEED_KEY: &str = "Media:Signing:ContentSeed";
/// Signing key id suffix for `flora-messaging` (namespaced to `messaging:<id>`).
pub const MEDIA_SIGNING_MESSAGING_KID_KEY: &str = "Media:Signing:MessagingKid";
/// Signing seed for `flora-messaging` (base64url-unpadded 32 bytes).
pub const MEDIA_SIGNING_MESSAGING_SEED_KEY: &str = "Media:Signing:MessagingSeed";

/// Recorded 2026-11-22 media origin; DNS/TLS/provisioning are not part of this wave.
const DEFAULT_MEDIA_ORIGIN: &str = "https://media.flora-s.net";
/// Development-only key id suffix when no seed is configured.
const DEV_KID_SUFFIX: &str = "dev-1";
/// Native `POST /media/sign` operational cap; DPoP isolation is a later gate.
pub const NATIVE_SIGN_LIMIT_PER_MINUTE: u32 = 60;
/// Shell-facing sign cap per requester (or shared anonymous bucket).
pub(crate) const INTERNAL_SIGN_LIMIT_PER_MINUTE: u32 = 600;
const NATIVE_SIGN_WINDOW: Duration = Duration::from_secs(60);

/// Sign/batch/byte seam implemented by each media-owning module.
pub(crate) trait MediaOwner: Send + Sync {
    fn sign<'a>(
        &'a self,
        requester: Option<Uuid>,
        request: &'a MediaSignRequest,
        now: i64,
    ) -> BoxFuture<'a, Result<MediaSignResponse, MediaSignError>>;

    fn sign_batch<'a>(
        &'a self,
        requester: Option<Uuid>,
        requests: &'a [MediaSignRequest],
        now: i64,
    ) -> BoxFuture<'a, Result<MediaSignBatchResponse, MediaSignError>>;

    fn load<'a>(
        &'a self,
        url: &'a MediaUrl,
        now: i64,
    ) -> BoxFuture<'a, Result<Option<MediaByte>, MediaSignError>>;
}

impl MediaOwner for ContentMediaSigning {
    fn sign<'a>(
        &'a self,
        requester: Option<Uuid>,
        request: &'a MediaSignRequest,
        now: i64,
    ) -> BoxFuture<'a, Result<MediaSignResponse, MediaSignError>> {
        Box::pin(ContentMediaSigning::sign(self, requester, request, now))
    }

    fn sign_batch<'a>(
        &'a self,
        requester: Option<Uuid>,
        requests: &'a [MediaSignRequest],
        now: i64,
    ) -> BoxFuture<'a, Result<MediaSignBatchResponse, MediaSignError>> {
        Box::pin(ContentMediaSigning::sign_batch(
            self, requester, requests, now,
        ))
    }

    fn load<'a>(
        &'a self,
        url: &'a MediaUrl,
        now: i64,
    ) -> BoxFuture<'a, Result<Option<MediaByte>, MediaSignError>> {
        Box::pin(ContentMediaSigning::load(self, url, now))
    }
}

impl MediaOwner for MessagingMediaSigner {
    fn sign<'a>(
        &'a self,
        requester: Option<Uuid>,
        request: &'a MediaSignRequest,
        now: i64,
    ) -> BoxFuture<'a, Result<MediaSignResponse, MediaSignError>> {
        Box::pin(MessagingMediaSigner::sign(self, requester, request, now))
    }

    fn sign_batch<'a>(
        &'a self,
        requester: Option<Uuid>,
        requests: &'a [MediaSignRequest],
        now: i64,
    ) -> BoxFuture<'a, Result<MediaSignBatchResponse, MediaSignError>> {
        Box::pin(MessagingMediaSigner::sign_batch(
            self, requester, requests, now,
        ))
    }

    fn load<'a>(
        &'a self,
        url: &'a MediaUrl,
        now: i64,
    ) -> BoxFuture<'a, Result<Option<MediaByte>, MediaSignError>> {
        Box::pin(MessagingMediaSigner::load(self, url, now))
    }
}

/// Per-process state of the media surface.
#[derive(Clone)]
pub(crate) struct MediaState {
    content: Option<Arc<dyn MediaOwner>>,
    messaging: Option<Arc<dyn MediaOwner>>,
    native_limiter: Arc<NativeSignLimiter>,
    internal_limiter: Arc<NativeSignLimiter>,
}

impl MediaState {
    pub(crate) fn new(
        content: Option<Arc<ContentMediaSigning>>,
        messaging: Option<Arc<MessagingMediaSigner>>,
    ) -> Option<Self> {
        Self::from_owners(
            content.map(|owner| owner as Arc<dyn MediaOwner>),
            messaging.map(|owner| owner as Arc<dyn MediaOwner>),
        )
    }

    pub(crate) fn from_owners(
        content: Option<Arc<dyn MediaOwner>>,
        messaging: Option<Arc<dyn MediaOwner>>,
    ) -> Option<Self> {
        if content.is_none() && messaging.is_none() {
            return None;
        }
        Some(Self {
            content,
            messaging,
            native_limiter: Arc::new(NativeSignLimiter::default()),
            internal_limiter: Arc::new(NativeSignLimiter::new(
                INTERNAL_SIGN_LIMIT_PER_MINUTE,
                NATIVE_SIGN_WINDOW,
            )),
        })
    }

    fn owner(&self, media_id: &str) -> Result<&Arc<dyn MediaOwner>, MediaSignError> {
        let owner =
            MediaOwnerModule::from_media_id(media_id).map_err(|_| MediaSignError::NotFound)?;
        match owner {
            MediaOwnerModule::Content => self.content.as_ref().ok_or(MediaSignError::NotFound),
            MediaOwnerModule::Messaging => self.messaging.as_ref().ok_or(MediaSignError::NotFound),
        }
    }
}

/// Shell-facing sign routes; the caller wraps them with optional user identity.
pub(crate) fn internal_sign_router(state: MediaState) -> Router {
    Router::new()
        .route("/_internal/media/sign", post(internal_sign))
        .route("/_internal/media/sign/batch", post(internal_sign_batch))
        .with_state(state)
}

/// Shell-facing media-byte route; deliberately has no JWT/cookie middleware.
pub(crate) fn internal_byte_router(state: MediaState) -> Router {
    Router::new()
        .route("/_internal/media/bytes/{media_id}", get(internal_bytes))
        .with_state(state)
}

/// Native-public sign route; the caller wraps it with required Bearer identity.
pub(crate) fn native_router(state: MediaState) -> Router {
    Router::new()
        .route("/media/sign", post(native_sign))
        .with_state(state)
}

async fn internal_sign(
    State(state): State<MediaState>,
    requester: Option<Extension<flora_content::http::CurrentUser>>,
    Json(request): Json<MediaSignRequest>,
) -> Response {
    let requester = requester.map(|Extension(user)| user.0);
    if !state
        .internal_limiter
        .check(requester.unwrap_or_else(Uuid::nil))
    {
        return status_response(StatusCode::TOO_MANY_REQUESTS, "too many requests");
    }
    let Some(owner) = state.owner(&request.media_id).ok() else {
        return error_response(MediaSignError::NotFound);
    };
    match owner.sign(requester, &request, unix_now()).await {
        Ok(response) => sign_response(response),
        Err(error) => error_response(error),
    }
}

async fn internal_sign_batch(
    State(state): State<MediaState>,
    requester: Option<Extension<flora_content::http::CurrentUser>>,
    Json(request): Json<MediaSignBatchRequest>,
) -> Response {
    let requester = requester.map(|Extension(user)| user.0);
    if !state
        .internal_limiter
        .check(requester.unwrap_or_else(Uuid::nil))
    {
        return status_response(StatusCode::TOO_MANY_REQUESTS, "too many requests");
    }
    match sign_batch(&state, requester, &request.items).await {
        Ok(response) => sign_response(response),
        Err(error) => error_response(error),
    }
}

async fn native_sign(
    State(state): State<MediaState>,
    requester: Option<Extension<flora_content::http::CurrentUser>>,
    Json(request): Json<MediaSignRequest>,
) -> Response {
    let Some(Extension(user)) = requester else {
        return status_response(StatusCode::UNAUTHORIZED, "authentication required");
    };
    if !state.native_limiter.check(user.0) {
        return status_response(StatusCode::TOO_MANY_REQUESTS, "too many requests");
    }
    let Some(owner) = state.owner(&request.media_id).ok() else {
        return error_response(MediaSignError::NotFound);
    };
    match owner.sign(Some(user.0), &request, unix_now()).await {
        Ok(response) => sign_response(response),
        Err(error) => error_response(error),
    }
}

async fn internal_bytes(
    State(state): State<MediaState>,
    Path(media_id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let Some(query) = query.filter(|query| !query.is_empty()) else {
        return error_response(MediaSignError::Forbidden);
    };
    let url = format!("{MEDIA_URL_PATH_PREFIX}{media_id}?{query}");
    let url = match MediaUrl::parse(&url) {
        Ok(url) => url,
        Err(_) => return error_response(MediaSignError::Forbidden),
    };
    let now = unix_now();
    if url.validate(now).is_err() {
        return error_response(MediaSignError::Forbidden);
    }
    let Some(owner) = state.owner(url.claims().media_id()).ok() else {
        return error_response(MediaSignError::NotFound);
    };
    let byte = match owner.load(&url, now).await {
        Ok(Some(byte)) => byte,
        Ok(None) => return error_response(MediaSignError::NotFound),
        Err(error) => return error_response(error),
    };
    byte_response(byte, &url, now, &headers)
}

async fn sign_batch(
    state: &MediaState,
    requester: Option<Uuid>,
    requests: &[MediaSignRequest],
) -> Result<MediaSignBatchResponse, MediaSignError> {
    if requests.is_empty() {
        return Ok(MediaSignBatchResponse { items: Vec::new() });
    }
    let mut slots: Vec<Option<MediaSignResponse>> = vec![None; requests.len()];
    let by_owner = partition_by_owner(requests)?;
    let now = unix_now();

    for (module, indices) in by_owner {
        let Some(owner) = (match module {
            MediaOwnerModule::Content => state.content.as_ref(),
            MediaOwnerModule::Messaging => state.messaging.as_ref(),
        }) else {
            return Err(MediaSignError::NotFound);
        };
        let subset: Vec<MediaSignRequest> = indices
            .iter()
            .map(|index| requests[*index].clone())
            .collect();
        let response = owner.sign_batch(requester, &subset, now).await?;
        if response.items.len() != indices.len() {
            return Err(MediaSignError::Internal(
                "batch response length disagrees with the request".into(),
            ));
        }
        for (slot, response) in indices.into_iter().zip(response.items) {
            slots[slot] = Some(response);
        }
    }

    let items: Option<Vec<MediaSignResponse>> = slots.into_iter().collect();
    items
        .map(|items| MediaSignBatchResponse { items })
        .ok_or_else(|| MediaSignError::Internal("batch response has a gap".into()))
}

fn partition_by_owner(
    requests: &[MediaSignRequest],
) -> Result<Vec<(MediaOwnerModule, Vec<usize>)>, MediaSignError> {
    let mut content = Vec::new();
    let mut messaging = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        match MediaOwnerModule::from_media_id(&request.media_id) {
            Ok(MediaOwnerModule::Content) => content.push(index),
            Ok(MediaOwnerModule::Messaging) => messaging.push(index),
            Err(_) => return Err(MediaSignError::NotFound),
        }
    }
    Ok([
        (MediaOwnerModule::Content, content),
        (MediaOwnerModule::Messaging, messaging),
    ]
    .into_iter()
    .filter(|(_, indices)| !indices.is_empty())
    .collect())
}

fn sign_response(value: impl serde::Serialize) -> Response {
    let mut response = Json(value).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn error_response(error: MediaSignError) -> Response {
    if matches!(
        error,
        MediaSignError::Internal(_) | MediaSignError::Unavailable(_)
    ) {
        // Never log the query string or key material; the error text is storage-level.
        tracing::error!(error = %error, "media sign/byte failure");
    }
    let status = StatusCode::from_u16(error.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let message = match error {
        MediaSignError::Forbidden => "media access denied",
        MediaSignError::NotFound => "media not found",
        MediaSignError::InvalidRequest(_) => "invalid media sign request",
        MediaSignError::Unavailable(_) | MediaSignError::Internal(_) => "media signing failed",
    };
    status_response(status, message)
}

fn status_response(status: StatusCode, message: &'static str) -> Response {
    let mut response = (status, Json(json!({ "error": message }))).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

const INLINE_CONTENT_TYPES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/avif",
    "video/mp4",
    "video/webm",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "audio/webm",
];

fn byte_response(
    byte: MediaByte,
    url: &MediaUrl,
    now: i64,
    request_headers: &HeaderMap,
) -> Response {
    let base_type = byte
        .content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let inline = INLINE_CONTENT_TYPES.contains(&base_type.as_str());
    let content_type = if inline {
        base_type
    } else {
        "application/octet-stream".to_string()
    };
    let disposition = if inline {
        "inline".to_string()
    } else {
        format!("attachment; filename=\"{}\"", url.claims().media_id())
    };

    let total = byte.data.len() as u64;
    let etag = media_etag(url.claims().media_id(), total);

    // `exp`/`sig` are validated by the caller before this point, so an expired
    // capability is still `403` even when its ETag would match.
    if if_none_match_matches(request_headers, &etag) {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NOT_MODIFIED;
        apply_byte_headers(response.headers_mut(), &content_type, None, &etag, url, now);
        return response;
    }

    let range = if_range_gated_range(request_headers, &etag);
    let mut response = match flora_content::http::byte_range::parse_single_bytes_range(range, total)
    {
        Ok(None) => {
            let mut response = Response::new(Body::from(byte.data));
            *response.status_mut() = StatusCode::OK;
            response
        }
        Ok(Some(range)) => {
            let start = range.start as usize;
            let end_excl = (range.end as usize) + 1;
            let mut response = Response::new(Body::from(byte.data[start..end_excl].to_vec()));
            *response.status_mut() = StatusCode::PARTIAL_CONTENT;
            if let Ok(value) =
                HeaderValue::from_str(&format!("bytes {}-{}/{}", range.start, range.end, total))
            {
                response.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            response
        }
        Err(()) => {
            let mut response = Response::new(Body::empty());
            *response.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{total}")) {
                response.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            apply_byte_headers(response.headers_mut(), "text/plain", None, &etag, url, now);
            return response;
        }
    };

    apply_byte_headers(
        response.headers_mut(),
        &content_type,
        Some(&disposition),
        &etag,
        url,
        now,
    );
    response
}

/// Strong validator over the representation identity (`signed-urls.md` §5):
/// `media_id` plus the byte length. `sig`/`uid`/`exp` are capability claims and
/// stay out, so an ETag never exposes a signed URL.
fn media_etag(media_id: &str, total: u64) -> String {
    format!("\"{media_id}-{total}\"")
}

/// `If-None-Match` uses the weak comparison function (RFC 9110 §13.1.2).
fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    let Some(value) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
    else {
        return false;
    };
    let value = value.trim();
    if value == "*" {
        return true;
    }
    let mut in_quotes = false;
    let mut start = 0;
    for (index, byte) in value.bytes().enumerate() {
        match byte {
            b'"' => in_quotes = !in_quotes,
            b',' if !in_quotes => {
                if weak_etag_eq(&value[start..index], etag) {
                    return true;
                }
                start = index + 1;
            }
            _ => {}
        }
    }
    weak_etag_eq(&value[start..], etag)
}

fn weak_etag_eq(candidate: &str, etag: &str) -> bool {
    let candidate = candidate.trim();
    let candidate = candidate.strip_prefix("W/").unwrap_or(candidate);
    !candidate.is_empty() && candidate == etag
}

/// `Range` is honoured only when `If-Range` strongly matches the current ETag;
/// a weak tag or an HTTP-date falls back to a full `200`.
fn if_range_gated_range<'a>(headers: &'a HeaderMap, etag: &str) -> Option<&'a str> {
    let range = headers.get(header::RANGE)?.to_str().ok()?;
    if let Some(if_range) = headers
        .get(header::IF_RANGE)
        .and_then(|value| value.to_str().ok())
    {
        let if_range = if_range.trim();
        let strong_match = !if_range.starts_with("W/") && if_range == etag;
        if !strong_match {
            return None;
        }
    }
    Some(range)
}

/// Representation metadata shared by `200`/`206`/`304`:
/// content type, byte-serving security headers, ETag and the `exp`-capped cache.
fn apply_byte_headers(
    headers: &mut HeaderMap,
    content_type: &str,
    disposition: Option<&str>,
    etag: &str,
    url: &MediaUrl,
    now: i64,
) {
    if let Ok(value) = HeaderValue::from_str(content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Some(value) = disposition.and_then(|disposition| HeaderValue::from_str(disposition).ok())
    {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("cross-origin"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; frame-ancestors 'none'"),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(value) = HeaderValue::from_str(etag) {
        headers.insert(header::ETAG, value);
    }
    apply_byte_cache_headers(headers, url, now);
}

/// `exp` caps shared caching even when the client sends nothing.
fn apply_byte_cache_headers(headers: &mut HeaderMap, url: &MediaUrl, now: i64) {
    let remaining = url.exp().saturating_sub(now).max(0);
    let public = url.claims().scope() == media_signing_contracts::MediaSignScope::Public;
    let cap = if public {
        MEDIA_PUBLIC_URL_MAX_TTL_SECONDS
    } else {
        media_signing_contracts::MEDIA_USER_URL_MAX_TTL_SECONDS
    };
    let max_age = remaining.min(cap);
    let cache = if public {
        format!("public, max-age={max_age}")
    } else {
        format!("private, max-age={max_age}")
    };
    if let Ok(value) = HeaderValue::from_str(&cache) {
        headers.insert(header::CACHE_CONTROL, value);
    }
}

struct Window {
    started_at: Instant,
    used: u32,
}

/// Fixed-window native sign limiter, keyed by the Bearer principal.
pub(crate) struct NativeSignLimiter {
    limit: u32,
    window: Duration,
    buckets: Mutex<HashMap<Uuid, Window>>,
}

impl Default for NativeSignLimiter {
    fn default() -> Self {
        Self {
            limit: NATIVE_SIGN_LIMIT_PER_MINUTE,
            window: NATIVE_SIGN_WINDOW,
            buckets: Mutex::new(HashMap::new()),
        }
    }
}

impl NativeSignLimiter {
    fn new(limit: u32, window: Duration) -> Self {
        Self {
            limit,
            window,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    fn check(&self, user_uuid: Uuid) -> bool {
        let now = Instant::now();
        let mut buckets: MutexGuard<'_, HashMap<Uuid, Window>> = self
            .buckets
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        buckets.retain(|_, window| now.duration_since(window.started_at) < self.window);
        let window = buckets.entry(user_uuid).or_insert(Window {
            started_at: now,
            used: 0,
        });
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
        true
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Per-module signing hosts read from the host config.
pub(crate) struct MediaSigningConfig {
    pub content: Option<MediaSigningHost>,
    pub messaging: Option<MediaSigningHost>,
}

impl MediaSigningConfig {
    pub(crate) fn from_config(cfg: &FloraConfig) -> Self {
        let enabled = cfg
            .get_bool(MEDIA_SIGNING_ENABLED_KEY)
            .unwrap_or_else(|| cfg.is_development());
        if !enabled {
            return Self {
                content: None,
                messaging: None,
            };
        }
        // The media surface lives under `/_internal/*`: outside Development it mounts
        // only when the shell service guard is enabled, otherwise the byte route would
        // rely on network isolation alone.
        if !cfg.is_development() && cfg.get_bool("Api:Internal:Enabled") != Some(true) {
            tracing::warn!(
                "media signing: {MEDIA_SIGNING_ENABLED_KEY}=true, но Api:Internal:Enabled выключен \
                 — media surface не монтируется"
            );
            return Self {
                content: None,
                messaging: None,
            };
        }
        let origin = cfg
            .get_non_empty(MEDIA_SIGNING_ORIGIN_KEY)
            .unwrap_or(DEFAULT_MEDIA_ORIGIN)
            .to_string();
        let content = module_host(
            cfg,
            MediaOwnerModule::Content,
            MEDIA_SIGNING_CONTENT_KID_KEY,
            MEDIA_SIGNING_CONTENT_SEED_KEY,
            &origin,
        );
        let messaging = module_host(
            cfg,
            MediaOwnerModule::Messaging,
            MEDIA_SIGNING_MESSAGING_KID_KEY,
            MEDIA_SIGNING_MESSAGING_SEED_KEY,
            &origin,
        );
        Self { content, messaging }
    }
}

fn module_host(
    cfg: &FloraConfig,
    module: MediaOwnerModule,
    kid_key: &str,
    seed_key: &str,
    media_origin: &str,
) -> Option<MediaSigningHost> {
    let raw_kid = match cfg.get_non_empty(kid_key) {
        Some(kid) => kid.to_string(),
        None if cfg.is_development() => DEV_KID_SUFFIX.to_string(),
        None => {
            tracing::error!(
                key = kid_key,
                "media signing: key id не задан — поверхность модуля не монтируется"
            );
            return None;
        }
    };
    if !is_kid_token(&raw_kid) {
        tracing::error!(
            key = kid_key,
            "media signing: key id вне token-алфавита — поверхность модуля не монтируется"
        );
        return None;
    }
    let kid = format!("{}{raw_kid}", module.kid_namespace());
    let keys: Arc<dyn MediaSigningKeyRing> = match cfg.get_non_empty(seed_key) {
        Some(seed) => match InMemoryMediaSigningKeyRing::from_seed_base64(&kid, seed) {
            Ok(ring) => Arc::new(ring),
            Err(error) => {
                tracing::error!(key = seed_key, %error, "media signing: seed невалиден — поверхность модуля не монтируется");
                return None;
            }
        },
        None if cfg.is_development() => match InMemoryMediaSigningKeyRing::random(&kid) {
            Ok(ring) => {
                tracing::warn!(
                    key = seed_key,
                    "media signing: dev-ключ эфемерный — URL перестанут проверяться после рестарта"
                );
                Arc::new(ring)
            }
            Err(error) => {
                tracing::error!(%error, "media signing: не удалось создать dev-ключ");
                return None;
            }
        },
        None => {
            tracing::error!(
                key = seed_key,
                "media signing: KMS-ключ не задан — поверхность модуля не монтируется"
            );
            return None;
        }
    };
    Some(MediaSigningHost::new(keys, media_origin))
}

fn is_kid_token(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

#[cfg(test)]
mod tests;
