//! HTTP `/api/chat-organizer` — FSCP-ORG opaque blob (ChatOrganizer:ServeNative).
//!
//! The route is shared by both wire versions: a `fscporg2:` put is validated by
//! the §13 service (only compiled under `fcs2`), everything else keeps the v1
//! path. Get returns the stored wire untouched; the server never decrypts it.

mod account_block;

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Extension, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use flora_chat_organizer_contracts::PutChatOrganizerRequest;
use flora_shared::rate_limit::FixedWindowLimiter;
use flora_users_contracts::AccountSanctionStatus;
use uuid::Uuid;

use crate::application::{OrganizerService, PutOrganizerError};

/// ~256 KiB (v1) / ~512 KiB (`fcs2`): above `MAX_ORGANIZER_WIRE_CHARS` (~200k)
/// of the v1 validator and the §7 300 000-char v2 wire budget.
#[cfg(feature = "fcs2")]
const ORGANIZER_BODY_LIMIT: usize = 512 * 1024;
#[cfg(not(feature = "fcs2"))]
const ORGANIZER_BODY_LIMIT: usize = 256 * 1024;

/// Organizer writes per user per minute (PUT and POST share the bucket).
pub const ORGANIZER_WRITE_LIMIT_PER_MINUTE: u32 = 60;

#[derive(Clone)]
pub struct OrganizerState {
    pub organizer: Arc<OrganizerService>,
    pub writes: Arc<FixedWindowLimiter>,
}

impl OrganizerState {
    pub fn new(organizer: Arc<OrganizerService>) -> Self {
        Self {
            organizer,
            writes: Arc::new(FixedWindowLimiter::new(
                ORGANIZER_WRITE_LIMIT_PER_MINUTE,
                Duration::from_secs(60),
            )),
        }
    }
}

/// User from JWT (injected by the flora-social middleware).
#[derive(Clone, Copy, Debug)]
pub struct CurrentUser(pub Uuid);

pub fn router(state: OrganizerState, account_status: Arc<dyn AccountSanctionStatus>) -> Router {
    let router = Router::new()
        .route(
            "/api/chat-organizer",
            get(get_blob).put(put_blob).post(put_blob),
        )
        .layer(DefaultBodyLimit::max(ORGANIZER_BODY_LIMIT))
        .with_state(state);
    account_block::write_gate(router, account_status)
}

async fn get_blob(
    State(state): State<OrganizerState>,
    Extension(user): Extension<CurrentUser>,
) -> Response {
    match state.organizer.get(user.0).await {
        Ok(Some(dto)) => Json(dto).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "Chat organizer blob not found." })),
        )
            .into_response(),
        Err(e) => internal(e),
    }
}

async fn put_blob(
    State(state): State<OrganizerState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<PutChatOrganizerRequest>,
) -> Response {
    if !state
        .writes
        .check_and_increment(&format!("organizer-write:{}", user.0))
    {
        let mut response = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({ "error": "Rate limit exceeded." })),
        )
            .into_response();
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, header::HeaderValue::from_static("60"));
        return response;
    }
    match state.organizer.put(user.0, &body.wire).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(PutOrganizerError::BadRequest(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(PutOrganizerError::Conflict(msg)) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(PutOrganizerError::Internal(e)) => internal(e),
        #[cfg(feature = "fcs2")]
        Err(PutOrganizerError::Unavailable(msg)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
    }
}

fn internal(message: String) -> Response {
    tracing::error!(%message, "chat-organizer internal error");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({ "error": "Internal server error." })),
    )
        .into_response()
}

#[cfg(test)]
mod wire_tests {
    use flora_chat_organizer_contracts::{ChatOrganizerBlobDto, PutChatOrganizerRequest};

    #[test]
    fn blob_dto_serializes_camel_case() {
        let dto = ChatOrganizerBlobDto {
            revision: 1,
            wire: "fscporg1:AAAA".into(),
            updated_at: "2026-08-02T00:00:00.000Z".into(),
        };
        let v = serde_json::to_value(&dto).unwrap();
        assert_eq!(v["revision"], 1);
        assert_eq!(v["wire"], "fscporg1:AAAA");
        assert_eq!(v["updatedAt"], "2026-08-02T00:00:00.000Z");
        assert!(v.get("updated_at").is_none());
    }

    #[test]
    fn put_request_deserializes_camel_case() {
        let raw = serde_json::json!({ "wire": "fscporg1:BBBB" });
        let req: PutChatOrganizerRequest = serde_json::from_value(raw).unwrap();
        assert_eq!(req.wire, "fscporg1:BBBB");
    }
}

/// HTTP route tests for the `fcs2` organizer branch: `POST /api/chat-organizer`
/// maps §13 rejections onto `400`/`503` and keeps `fscporg1:` on the v1 path.
///
/// The persisting outcomes (`204` on `stored + 1`, `409` on a revision race)
/// need the real store and live in `tests/organizer_v2_routes_pg.rs`.
#[cfg(all(test, feature = "fcs2"))]
mod v2_route_tests {
    use std::sync::Arc;

    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use flora_chat_organizer_contracts::{
        NoopOrganizerDeviceRegistryPort, OrganizerDeviceRegistryPort,
    };
    use flora_users_contracts::{AccountSanctionStatus, BoxFuture};
    use fscp_core::v2::encode_base64url_v2;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use sqlx::PgPool;
    use tower::util::ServiceExt;
    use uuid::Uuid;

    use super::{CurrentUser, OrganizerState, router};
    use crate::application::OrganizerService;
    use crate::application::organizer_v2::test_support::{
        PanicRegistry, StaticRegistry, golden, golden_wire, negative_wire, registry_from_golden,
        uuid,
    };
    use crate::infrastructure::OrganizerRepo;

    const ORGANIZER: &str = "/api/chat-organizer";

    struct UnblockedAccounts;

    impl AccountSanctionStatus for UnblockedAccounts {
        fn is_blocked(&self, _user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async { Ok(false) })
        }

        fn blocked_among(&self, _user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    /// Real router over a never-connected pool: every case below decides before
    /// the store is touched, so a lazy pool is enough.
    fn app(registry: Arc<dyn OrganizerDeviceRegistryPort>) -> Router {
        let pool =
            PgPool::connect_lazy("postgres://unused:unused@127.0.0.1:1/unused").expect("lazy pool");
        let organizer = Arc::new(
            OrganizerService::new(Arc::new(OrganizerRepo::new(pool)))
                .with_device_registry(registry),
        );
        router(OrganizerState::new(organizer), Arc::new(UnblockedAccounts))
    }

    async fn post(router: &Router, caller: Uuid, wire: &str) -> (StatusCode, String) {
        let mut request = Request::builder()
            .method("POST")
            .uri(ORGANIZER)
            .header("content-type", "application/json")
            .body(Body::from(serde_json::json!({ "wire": wire }).to_string()))
            .expect("request");
        request.extensions_mut().insert(CurrentUser(caller));
        let response = router.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        (status, String::from_utf8(bytes.to_vec()).expect("utf8"))
    }

    fn golden_registry(golden: &Value) -> Arc<dyn OrganizerDeviceRegistryPort> {
        Arc::new(StaticRegistry(Some(registry_from_golden(golden))))
    }

    /// Structural v1 payload: the v1 validator answers, so the body carries the
    /// v1 `FSCP-ORG wire` prefix and never the v2 `fscporg2` wording.
    fn v1_wire(owner: Uuid) -> String {
        let payload = serde_json::json!({ "version": 1, "ownerUserUuid": owner });
        format!(
            "fscporg1:{}",
            encode_base64url_v2(payload.to_string().as_bytes())
        )
    }

    #[tokio::test]
    async fn foreign_owner_is_rejected_before_the_registry() {
        let golden = golden();
        // PanicRegistry: the owner check runs before the registry is consulted.
        let (status, body) = post(
            &app(Arc::new(PanicRegistry)),
            Uuid::from_u128(0xdead),
            &golden_wire(&golden),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            r#"{"error":"fscporg2 wire: ownerUserUuid does not match the authenticated user"}"#
        );
    }

    #[tokio::test]
    async fn epoch_must_be_the_current_primary() {
        let golden = golden();
        let mut registry = registry_from_golden(&golden);
        registry.key_epoch_id = Uuid::from_u128(0xfeed);
        let (status, body) = post(
            &app(Arc::new(StaticRegistry(Some(registry)))),
            uuid(&golden, "/inputs/ownerUserUuid"),
            &golden_wire(&golden),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            r#"{"error":"fscporg2 wire: keyEpochId is not the current primary epoch"}"#
        );
    }

    #[tokio::test]
    async fn recipient_set_must_equal_the_active_device_set() {
        let golden = golden();
        let mut registry = registry_from_golden(&golden);
        registry.active_devices.pop();
        let (status, body) = post(
            &app(Arc::new(StaticRegistry(Some(registry)))),
            uuid(&golden, "/inputs/ownerUserUuid"),
            &golden_wire(&golden),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            r#"{"error":"fscporg2 wire: recipients are not the active owner devices"}"#
        );
    }

    #[tokio::test]
    async fn structural_negative_is_a_bad_request() {
        // PanicRegistry: §13 structure is checked before the registry.
        let (status, body) = post(
            &app(Arc::new(PanicRegistry)),
            uuid(&golden(), "/inputs/ownerUserUuid"),
            &negative_wire("ephemeralPublicKey 31 B"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body, r#"{"error":"fscporg2 wire rejected: key_length"}"#);
    }

    #[tokio::test]
    async fn signer_must_be_an_active_registry_key() {
        let golden = golden();
        let mut registry = registry_from_golden(&golden);
        let signer = uuid(&golden, "/inputs/signingDeviceUuid");
        for device in &mut registry.active_devices {
            if device.device_uuid == signer {
                device.signing_ed25519_public_key_base64_url = encode_base64url_v2(&[9u8; 32]);
            }
        }
        let (status, body) = post(
            &app(Arc::new(StaticRegistry(Some(registry)))),
            uuid(&golden, "/inputs/ownerUserUuid"),
            &golden_wire(&golden),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            r#"{"error":"fscporg2 wire: senderSigningPublicKey is not an active device key"}"#
        );
    }

    #[tokio::test]
    async fn tampered_signature_is_rejected() {
        let golden = golden();
        let (status, body) = post(
            &app(golden_registry(&golden)),
            uuid(&golden, "/inputs/ownerUserUuid"),
            &negative_wire("tampered ed25519 signature half"),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            body,
            r#"{"error":"fscporg2 wire: signature verification failed"}"#
        );
    }

    #[tokio::test]
    async fn missing_registry_fails_closed_with_503() {
        let golden = golden();
        let owner = uuid(&golden, "/inputs/ownerUserUuid");
        let wire = golden_wire(&golden);
        let expected = r#"{"error":"organizer v2 device registry is unavailable"}"#;

        let noop: Arc<dyn OrganizerDeviceRegistryPort> = Arc::new(NoopOrganizerDeviceRegistryPort);
        let (status, body) = post(&app(noop), owner, &wire).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, expected);

        let no_epoch: Arc<dyn OrganizerDeviceRegistryPort> = Arc::new(StaticRegistry(None));
        let (status, body) = post(&app(no_epoch), owner, &wire).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, expected);
    }

    #[tokio::test]
    async fn v1_wire_keeps_the_v1_path() {
        let golden = golden();
        let owner = uuid(&golden, "/inputs/ownerUserUuid");
        // PanicRegistry: reaching the v2 validator would consult the registry
        // (503/noop or panic), so a clean v1 rejection proves the dispatch.
        let (status, body) = post(&app(Arc::new(PanicRegistry)), owner, &v1_wire(owner)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body.contains("FSCP-ORG wire"),
            "v1 validator must answer, got: {body}"
        );
        assert!(
            !body.contains("fscporg2"),
            "v1 wire must not reach the v2 validator, got: {body}"
        );
    }
}

/// Default profile (no `fcs2`): a `fscporg2:` wire is not recognized by the v1
/// validator and is refused before the store — it is never persisted as a v1
/// blob. This is the pre-cutover behaviour the default profile must keep.
#[cfg(all(test, not(feature = "fcs2")))]
mod v2_wire_default_profile_tests {
    use std::sync::Arc;

    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use flora_users_contracts::{AccountSanctionStatus, BoxFuture};
    use http_body_util::BodyExt;
    use sqlx::PgPool;
    use tower::util::ServiceExt;
    use uuid::Uuid;

    use super::{CurrentUser, OrganizerState, router};
    use crate::application::OrganizerService;
    use crate::infrastructure::OrganizerRepo;

    const GOLDEN: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/fscp_harness/goldens/organizer_v2.json"
    ));

    struct UnblockedAccounts;

    impl AccountSanctionStatus for UnblockedAccounts {
        fn is_blocked(&self, _user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async { Ok(false) })
        }

        fn blocked_among(&self, _user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    fn app() -> Router {
        let pool =
            PgPool::connect_lazy("postgres://unused:unused@127.0.0.1:1/unused").expect("lazy pool");
        let organizer = Arc::new(OrganizerService::new(Arc::new(OrganizerRepo::new(pool))));
        router(OrganizerState::new(organizer), Arc::new(UnblockedAccounts))
    }

    #[tokio::test]
    async fn v2_wire_is_refused_by_the_v1_validator() {
        let golden: serde_json::Value = serde_json::from_str(GOLDEN).expect("organizer golden");
        let owner = Uuid::parse_str(golden["inputs"]["ownerUserUuid"].as_str().expect("owner"))
            .expect("uuid");
        let wire = golden["wire"].as_str().expect("wire");

        let mut request = Request::builder()
            .method("POST")
            .uri("/api/chat-organizer")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::json!({ "wire": wire }).to_string()))
            .expect("request");
        request.extensions_mut().insert(CurrentUser(owner));
        let response = app().oneshot(request).await.expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let body = String::from_utf8(bytes.to_vec()).expect("utf8");
        assert!(
            body.contains("fscporg1"),
            "v1 prefix rule must answer, got: {body}"
        );
    }
}

#[cfg(test)]
mod rate_tests {
    use std::sync::Arc;

    use axum::Router;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use flora_users_contracts::{AccountSanctionStatus, BoxFuture};
    use http_body_util::BodyExt;
    use sqlx::PgPool;
    use tower::util::ServiceExt;
    use uuid::Uuid;

    use super::{CurrentUser, ORGANIZER_WRITE_LIMIT_PER_MINUTE, OrganizerState, router};
    use crate::application::OrganizerService;
    use crate::infrastructure::OrganizerRepo;

    struct UnblockedAccounts;

    impl AccountSanctionStatus for UnblockedAccounts {
        fn is_blocked(&self, _user_uuid: Uuid) -> BoxFuture<'_, Result<bool, String>> {
            Box::pin(async { Ok(false) })
        }

        fn blocked_among(&self, _user_uuids: &[Uuid]) -> BoxFuture<'_, Result<Vec<Uuid>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    fn app() -> Router {
        let pool =
            PgPool::connect_lazy("postgres://unused:unused@127.0.0.1:1/unused").expect("lazy pool");
        let organizer = Arc::new(OrganizerService::new(Arc::new(OrganizerRepo::new(pool))));
        router(OrganizerState::new(organizer), Arc::new(UnblockedAccounts))
    }

    async fn post(router: &Router, caller: Uuid) -> (StatusCode, Option<String>) {
        let mut request = Request::builder()
            .method("POST")
            .uri("/api/chat-organizer")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"wire":"fscporg1:AAAA"}"#))
            .expect("request");
        request.extensions_mut().insert(CurrentUser(caller));
        let response = router.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let retry = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let _ = response.into_body().collect().await;
        (status, retry)
    }

    #[tokio::test]
    async fn writes_are_rate_limited_per_user() {
        let app = app();
        let owner = Uuid::from_u128(0x01);
        for _ in 0..ORGANIZER_WRITE_LIMIT_PER_MINUTE {
            let (status, _) = post(&app, owner).await;
            assert_ne!(status, StatusCode::TOO_MANY_REQUESTS);
        }
        let (status, retry) = post(&app, owner).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(retry.as_deref(), Some("60"));
        let (other, _) = post(&app, Uuid::from_u128(0x02)).await;
        assert_ne!(other, StatusCode::TOO_MANY_REQUESTS);
    }
}
