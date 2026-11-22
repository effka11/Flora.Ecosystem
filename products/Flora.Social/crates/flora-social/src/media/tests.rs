//! Router-level tests: owner-prefix dispatch, listener surfaces, byte policy.

use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use media_signing_contracts::url::MediaUrl;
use media_signing_contracts::{
    MediaOwnerModule, MediaSignBatchResponse, MediaSignRequest, MediaSignResponse, MediaSignScope,
    MediaUrlClaims,
};
use serde_json::{Value, json};
use tower::util::ServiceExt;
use uuid::Uuid;

use super::*;

const USER: Uuid = Uuid::from_u128(0xc11c_e001);
const OTHER: Uuid = Uuid::from_u128(0xc11c_e002);
const SEED: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

struct StubOwner {
    module: MediaOwnerModule,
    sign_calls: AtomicUsize,
    batch_calls: AtomicUsize,
    fail: Option<MediaSignError>,
    byte: MediaByte,
}

impl StubOwner {
    fn ok(module: MediaOwnerModule, content_type: &str) -> Arc<Self> {
        Arc::new(Self {
            module,
            sign_calls: AtomicUsize::new(0),
            batch_calls: AtomicUsize::new(0),
            fail: None,
            byte: MediaByte {
                data: vec![1, 2, 3, 4],
                content_type: content_type.to_string(),
            },
        })
    }

    fn failing(module: MediaOwnerModule, error: MediaSignError) -> Arc<Self> {
        Arc::new(Self {
            module,
            sign_calls: AtomicUsize::new(0),
            batch_calls: AtomicUsize::new(0),
            fail: Some(error),
            byte: MediaByte {
                data: vec![1],
                content_type: "image/webp".to_string(),
            },
        })
    }

    fn response(&self, media_id: &str) -> MediaSignResponse {
        MediaSignResponse {
            url: format!(
                "https://media.flora-s.net/m/{media_id}?exp=1&kid={}:k&scope=public&uid=&sig=AAAA",
                self.module.as_str()
            ),
            kid: format!("{}:k", self.module.as_str()),
            owner_module: self.module,
            exp: 1,
        }
    }
}

impl MediaOwner for StubOwner {
    fn sign<'a>(
        &'a self,
        _requester: Option<Uuid>,
        request: &'a MediaSignRequest,
        _now: i64,
    ) -> BoxFuture<'a, Result<MediaSignResponse, MediaSignError>> {
        self.sign_calls.fetch_add(1, Ordering::SeqCst);
        let result = match &self.fail {
            Some(error) => Err(error.clone()),
            None => Ok(self.response(&request.media_id)),
        };
        Box::pin(async move { result })
    }

    fn sign_batch<'a>(
        &'a self,
        _requester: Option<Uuid>,
        requests: &'a [MediaSignRequest],
        _now: i64,
    ) -> BoxFuture<'a, Result<MediaSignBatchResponse, MediaSignError>> {
        self.batch_calls.fetch_add(1, Ordering::SeqCst);
        let result = match &self.fail {
            Some(error) => Err(error.clone()),
            None => Ok(MediaSignBatchResponse {
                items: requests
                    .iter()
                    .map(|request| self.response(&request.media_id))
                    .collect(),
            }),
        };
        Box::pin(async move { result })
    }

    fn load<'a>(
        &'a self,
        _url: &'a MediaUrl,
        _now: i64,
    ) -> BoxFuture<'a, Result<Option<MediaByte>, MediaSignError>> {
        let result = match &self.fail {
            Some(error) => Err(error.clone()),
            None => Ok(Some(self.byte.clone())),
        };
        Box::pin(async move { result })
    }
}

fn media_state(content: Option<Arc<StubOwner>>, messaging: Option<Arc<StubOwner>>) -> MediaState {
    MediaState::from_owners(
        content.map(|owner| owner as Arc<dyn MediaOwner>),
        messaging.map(|owner| owner as Arc<dyn MediaOwner>),
    )
    .expect("state")
}

fn page_state() -> (MediaState, Arc<StubOwner>, Arc<StubOwner>) {
    let content = StubOwner::ok(MediaOwnerModule::Content, "image/webp");
    let messaging = StubOwner::ok(MediaOwnerModule::Messaging, "application/octet-stream");
    (
        media_state(Some(content.clone()), Some(messaging.clone())),
        content,
        messaging,
    )
}

fn app(state: MediaState) -> Router {
    Router::new()
        .merge(internal_sign_router(state.clone()))
        .merge(internal_byte_router(state.clone()))
        .merge(native_router(state))
}

fn json_request(method: &str, uri: &str, body: Value, user: Option<Uuid>) -> Request<Body> {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    if let Some(user) = user {
        request
            .extensions_mut()
            .insert(flora_content::http::CurrentUser(user));
    }
    request
}

fn bytes_request(uri: &str, headers: &[(&str, &str)]) -> Request<Body> {
    let mut builder = Request::builder().method("GET").uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder.body(Body::empty()).expect("request")
}

async fn body_json(response: axum::response::Response) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    serde_json::from_slice(&bytes).expect("json")
}

fn media_id(prefix: &str, uuid: Uuid) -> String {
    format!("{prefix}_{}", uuid.hyphenated())
}

fn now() -> i64 {
    unix_now()
}

fn signed_url(media_id: &str, kid: &str, scope: MediaSignScope, exp: i64, uid: &str) -> MediaUrl {
    let claims = MediaUrlClaims::new(media_id, scope, exp, uid).expect("claims");
    let url = MediaUrl::format(claims, kid, "AAAA", "https://media.flora-s.net").expect("format");
    MediaUrl::parse(&url).expect("parse")
}

fn byte_uri(url: &MediaUrl, absolute: &str) -> String {
    let query = absolute.split_once('?').expect("query").1;
    format!(
        "/_internal/media/bytes/{}?{}",
        url.claims().media_id(),
        query
    )
}

#[tokio::test]
async fn internal_sign_dispatches_by_owner_prefix() {
    let (state, content, messaging) = page_state();
    let router = app(state);

    let request = json_request(
        "POST",
        "/_internal/media/sign",
        json!({ "mediaId": media_id("cnt", Uuid::from_u128(1)), "scope": "public", "ttlSeconds": 60 }),
        Some(USER),
    );
    let response = router.clone().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get(header::CACHE_CONTROL)
            .expect("cache"),
        "no-store"
    );
    assert_eq!(body_json(response).await["ownerModule"], "content");

    let request = json_request(
        "POST",
        "/_internal/media/sign",
        json!({ "mediaId": media_id("msg", Uuid::from_u128(2)), "scope": "user", "ttlSeconds": 60 }),
        Some(USER),
    );
    let response = router.clone().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["ownerModule"], "messaging");

    assert_eq!(content.sign_calls.load(Ordering::SeqCst), 1);
    assert_eq!(messaging.sign_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn unknown_prefix_is_not_found_and_batch_has_no_placeholder() {
    let (state, _, messaging) = page_state();
    let router = app(state);

    let request = json_request(
        "POST",
        "/_internal/media/sign",
        json!({ "mediaId": "media_1", "scope": "public", "ttlSeconds": 60 }),
        Some(USER),
    );
    let response = router.clone().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    let request = json_request(
        "POST",
        "/_internal/media/sign/batch",
        json!({
            "items": [
                { "mediaId": media_id("msg", Uuid::from_u128(3)), "scope": "user", "ttlSeconds": 60 },
                { "mediaId": "media_1", "scope": "user", "ttlSeconds": 60 }
            ]
        }),
        Some(USER),
    );
    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = body_json(response).await;
    assert!(body.get("items").is_none(), "batch error carries no items");
    assert_eq!(
        messaging.batch_calls.load(Ordering::SeqCst),
        0,
        "a batch with an unknown prefix never reaches an owner"
    );
}

#[tokio::test]
async fn batch_preserves_request_order_across_owners() {
    let (state, content, messaging) = page_state();
    let router = app(state);

    let first = media_id("msg", Uuid::from_u128(10));
    let second = media_id("cnt", Uuid::from_u128(11));
    let third = media_id("msg", Uuid::from_u128(12));
    let request = json_request(
        "POST",
        "/_internal/media/sign/batch",
        json!({
            "items": [
                { "mediaId": first, "scope": "user", "ttlSeconds": 60 },
                { "mediaId": second, "scope": "public", "ttlSeconds": 60 },
                { "mediaId": third, "scope": "user", "ttlSeconds": 60 }
            ]
        }),
        Some(USER),
    );
    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let urls: Vec<&str> = body["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["url"].as_str().expect("url"))
        .collect();
    assert!(urls[0].contains(&first));
    assert!(urls[1].contains(&second));
    assert!(urls[2].contains(&third));
    assert_eq!(content.batch_calls.load(Ordering::SeqCst), 1);
    assert_eq!(messaging.batch_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_failing_batch_item_fails_the_whole_response() {
    let state = media_state(
        Some(StubOwner::ok(MediaOwnerModule::Content, "image/webp")),
        Some(StubOwner::failing(
            MediaOwnerModule::Messaging,
            MediaSignError::Forbidden,
        )),
    );
    let router = app(state);
    let request = json_request(
        "POST",
        "/_internal/media/sign/batch",
        json!({
            "items": [
                { "mediaId": media_id("cnt", Uuid::from_u128(13)), "scope": "public", "ttlSeconds": 60 },
                { "mediaId": media_id("msg", Uuid::from_u128(14)), "scope": "user", "ttlSeconds": 60 }
            ]
        }),
        Some(USER),
    );
    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    let body = body_json(response).await;
    assert!(body.get("items").is_none());
    assert_eq!(body["error"], "media access denied");
}

#[tokio::test]
async fn native_sign_requires_a_bearer_principal_and_is_rate_limited() {
    let (state, _, _) = page_state();
    let router = app(state);
    let body = json!({ "mediaId": media_id("cnt", Uuid::from_u128(20)), "scope": "public", "ttlSeconds": 60 });

    let response = router
        .clone()
        .oneshot(json_request("POST", "/media/sign", body.clone(), None))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    for _ in 0..NATIVE_SIGN_LIMIT_PER_MINUTE {
        let response = router
            .clone()
            .oneshot(json_request(
                "POST",
                "/media/sign",
                body.clone(),
                Some(USER),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }
    let response = router
        .clone()
        .oneshot(json_request(
            "POST",
            "/media/sign",
            body.clone(),
            Some(USER),
        ))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);

    let response = router
        .oneshot(json_request("POST", "/media/sign", body, Some(OTHER)))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn byte_route_sets_the_response_policy_and_serves_ranges() {
    let (state, _, _) = page_state();
    let router = app(state);
    let media = media_id("cnt", Uuid::from_u128(30));
    let exp = now() + 120;
    let url = signed_url(&media, "content:k1", MediaSignScope::Public, exp, "");
    let absolute = format!(
        "https://media.flora-s.net/m/{media}?exp={exp}&kid=content:k1&scope=public&uid=&sig=AAAA"
    );
    let uri = byte_uri(&url, &absolute);

    let response = router
        .clone()
        .oneshot(bytes_request(&uri, &[]))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers.get(header::CONTENT_TYPE).expect("ct"), "image/webp");
    assert_eq!(
        headers.get(header::CONTENT_DISPOSITION).expect("cd"),
        "inline"
    );
    assert_eq!(
        headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .expect("nosniff"),
        "nosniff"
    );
    assert_eq!(
        headers.get(header::REFERRER_POLICY).expect("referrer"),
        "no-referrer"
    );
    assert_eq!(
        headers.get("cross-origin-resource-policy").expect("corp"),
        "cross-origin"
    );
    assert!(headers.get(header::SET_COOKIE).is_none());
    assert!(
        headers
            .get(header::CACHE_CONTROL)
            .expect("cache")
            .to_str()
            .expect("ascii")
            .starts_with("public, max-age=")
    );

    let response = router
        .oneshot(bytes_request(&uri, &[("range", "bytes=0-1")]))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        response
            .headers()
            .get(header::CONTENT_RANGE)
            .expect("range"),
        "bytes 0-1/4"
    );
}

#[tokio::test]
async fn non_inline_types_are_served_as_attachments() {
    let state = media_state(
        Some(StubOwner::ok(MediaOwnerModule::Content, "image/svg+xml")),
        None,
    );
    let router = app(state);
    let media = media_id("cnt", Uuid::from_u128(31));
    let exp = now() + 120;
    let url = signed_url(&media, "content:k1", MediaSignScope::Public, exp, "");
    let absolute = format!("/m/{media}?exp={exp}&kid=content:k1&scope=public&uid=&sig=AAAA");
    let response = router
        .oneshot(bytes_request(&byte_uri(&url, &absolute), &[]))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).expect("ct"),
        "application/octet-stream"
    );
    assert!(
        response
            .headers()
            .get(header::CONTENT_DISPOSITION)
            .expect("cd")
            .to_str()
            .expect("ascii")
            .starts_with("attachment;")
    );
}

#[tokio::test]
async fn byte_route_rejects_expired_tampered_and_foreign_urls() {
    let (state, _, _) = page_state();
    let router = app(state);
    let media = media_id("cnt", Uuid::from_u128(40));

    let expired = now() - 120;
    let url = signed_url(&media, "content:k1", MediaSignScope::Public, expired, "");
    let absolute = format!("/m/{media}?exp={expired}&kid=content:k1&scope=public&uid=&sig=AAAA");
    let response = router
        .clone()
        .oneshot(bytes_request(&byte_uri(&url, &absolute), &[]))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = router
        .clone()
        .oneshot(bytes_request(
            &format!("/_internal/media/bytes/{media}?exp=not-a-number"),
            &[],
        ))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = router
        .clone()
        .oneshot(bytes_request(
            &format!("/_internal/media/bytes/{media}"),
            &[],
        ))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let orphan_state = media_state(
        Some(StubOwner::ok(MediaOwnerModule::Content, "image/webp")),
        None,
    );
    let router = app(orphan_state);
    let orphan = media_id("msg", Uuid::from_u128(41));
    let exp = now() + 60;
    let url = signed_url(
        &orphan,
        "messaging:k1",
        MediaSignScope::User,
        exp,
        &USER.to_string(),
    );
    let absolute = format!(
        "/m/{orphan}?exp={exp}&kid=messaging:k1&scope=user&uid={}&sig=AAAA",
        USER
    );
    let response = router
        .oneshot(bytes_request(&byte_uri(&url, &absolute), &[]))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[test]
fn production_without_keys_does_not_mount_the_surface() {
    let cfg = FloraConfig::from_layers(
        "Production",
        &[json!({
            "Api": { "Internal": { "Enabled": true } },
            "Media": { "Signing": { "Enabled": true, "ContentKid": "primary" } }
        })],
        &[],
    );
    let config = MediaSigningConfig::from_config(&cfg);
    assert!(
        config.content.is_none(),
        "seed is required outside Development"
    );
    assert!(config.messaging.is_none());
}

#[test]
fn production_without_the_internal_guard_does_not_mount_the_surface() {
    let cfg = FloraConfig::from_layers(
        "Production",
        &[json!({
            "Media": {
                "Signing": {
                    "Enabled": true,
                    "ContentKid": "primary",
                    "ContentSeed": SEED,
                    "MessagingKid": "primary",
                    "MessagingSeed": SEED,
                }
            }
        })],
        &[],
    );
    let config = MediaSigningConfig::from_config(&cfg);
    assert!(config.content.is_none());
    assert!(config.messaging.is_none());
}

#[test]
fn development_gets_ephemeral_keys() {
    let cfg = FloraConfig::from_layers("Development", &[], &[]);
    let config = MediaSigningConfig::from_config(&cfg);
    assert_eq!(
        config.content.expect("content").keys().active_kid(),
        "content:dev-1"
    );
    assert_eq!(
        config.messaging.expect("messaging").keys().active_kid(),
        "messaging:dev-1"
    );
}

#[test]
fn configured_seed_and_kid_are_namespaced() {
    let cfg = FloraConfig::from_layers(
        "Production",
        &[json!({
            "Api": { "Internal": { "Enabled": true } },
            "Media": {
                "Signing": {
                    "Enabled": true,
                    "MediaOrigin": "https://media.example",
                    "ContentKid": "primary",
                    "ContentSeed": SEED,
                    "MessagingKid": "primary",
                    "MessagingSeed": SEED,
                }
            }
        })],
        &[],
    );
    let config = MediaSigningConfig::from_config(&cfg);
    let content = config.content.expect("content");
    assert_eq!(content.keys().active_kid(), "content:primary");
    assert_eq!(content.media_origin(), "https://media.example");
    assert_eq!(
        config.messaging.expect("messaging").keys().active_kid(),
        "messaging:primary"
    );
}

#[test]
fn an_invalid_seed_disables_that_module() {
    let cfg = FloraConfig::from_layers(
        "Production",
        &[json!({
            "Api": { "Internal": { "Enabled": true } },
            "Media": {
                "Signing": {
                    "Enabled": true,
                    "ContentKid": "primary",
                    "ContentSeed": "not-base64url!",
                    "MessagingKid": "primary",
                    "MessagingSeed": SEED,
                }
            }
        })],
        &[],
    );
    let config = MediaSigningConfig::from_config(&cfg);
    assert!(config.content.is_none());
    assert!(config.messaging.is_some());
}

struct AllowSessions;

impl flora_auth_contracts::AccessSessionValidator for AllowSessions {
    fn resolve_active_session(
        &self,
        _user_uuid: Uuid,
        _jwt_id: &str,
    ) -> flora_auth_contracts::BoxFuture<'_, Result<Option<Uuid>, String>> {
        Box::pin(async { Ok(Some(Uuid::now_v7())) })
    }
}

#[tokio::test]
async fn native_router_accepts_a_real_bearer_and_rejects_anonymous() {
    let cfg = FloraConfig::from_layers(
        "Production",
        &[json!({
            "Jwt": {
                "Secret": "0123456789abcdef0123456789abcdef",
                "Issuer": "Flora.Auth",
                "Audience": "Flora.Ecosystem",
            }
        })],
        &[],
    );
    let options = flora_auth::infrastructure::jwt::JwtOptions::from_config(&cfg);
    let token = flora_auth::infrastructure::jwt::issue_access_token(
        &options,
        &flora_auth::infrastructure::jwt::AccessTokenClaims {
            sub: USER.to_string(),
            email: "user@example.test".to_string(),
            jti: "session-1".to_string(),
            expires_at: now() + 600,
        },
    );

    let (state, content, _) = page_state();
    let router = crate::with_jwt(&cfg, Some(Arc::new(AllowSessions)), native_router(state));
    let body = json!({ "mediaId": media_id("cnt", Uuid::from_u128(50)), "scope": "public", "ttlSeconds": 60 });

    let request = Request::builder()
        .method("POST")
        .uri("/media/sign")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body.clone().to_string()))
        .expect("request");
    let response = router.clone().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(content.sign_calls.load(Ordering::SeqCst), 1);

    let request = Request::builder()
        .method("POST")
        .uri("/media/sign")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = router.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[test]
fn sign_limiter_is_per_key_and_rejects_after_the_cap() {
    let limiter = NativeSignLimiter::new(2, std::time::Duration::from_secs(60));
    assert!(limiter.check(USER));
    assert!(limiter.check(USER));
    assert!(!limiter.check(USER));
    assert!(limiter.check(OTHER), "each principal has its own bucket");
}
