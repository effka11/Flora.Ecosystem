//! PostgreSQL route suite: `POST /api/chat-organizer` over the real
//! `OrganizerRepo` (`FCS2-4c-wiring`).
//!
//! The unit route tests in `src/http/mod.rs` stop at validation (`400`/`503`).
//! The persisting statuses need the store: `204` when the envelope revision is
//! exactly `stored + 1`, `409` otherwise (§13). This suite drives the real
//! router through `tower::ServiceExt`, so it pins the HTTP mapping, not just the
//! service:
//!
//! ```powershell
//! $env:FLORA_FCS2_PG = "1"
//! cargo test -p flora-chat-organizer --features fcs2 --test organizer_v2_routes_pg -- --nocapture --test-threads=1
//! ```
//!
//! Without `FLORA_FCS2_PG=1` both tests are no-ops (skip), like the messaging
//! `fscp_v2_pg` suite; CI sets the variable. `FLORA_FCS2_PG_URL` overrides the
//! connection string.
//!
//! The registry is a test-local `OrganizerDeviceRegistryPort` over the harness
//! golden: the production port stays owned by `flora-messaging`, this suite does
//! not need the v2 device tables.

#![cfg(feature = "fcs2")]

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use flora_chat_organizer::application::OrganizerService;
use flora_chat_organizer::http::{CurrentUser, OrganizerState, router as organizer_router};
use flora_chat_organizer::infrastructure::OrganizerRepo;
use flora_chat_organizer_contracts::{
    BoxFuture, OrganizerDeviceKeysV2, OrganizerDeviceRegistryPort, OrganizerOwnerRegistryV2,
};
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use flora_users_contracts::AccountSanctionStatus;
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tower::util::ServiceExt;
use uuid::Uuid;

const ORGANIZER: &str = "/api/chat-organizer";

const GOLDEN: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../../tools/fscp_harness/goldens/organizer_v2.json"
));

fn enabled() -> bool {
    std::env::var("FLORA_FCS2_PG").ok().as_deref() == Some("1")
}

/// Same connection policy as the messaging `fscp_v2_pg` suite: explicit URL
/// first, then the development `ConnectionStrings:FloraDatabase`.
async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_FCS2_PG_URL") {
        url
    } else {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        for _ in 0..5 {
            path.pop();
        }
        path.push("backend");
        let cfg = FloraConfig::load("Development", &path).expect("backend/appsettings");
        cfg.get_non_empty("ConnectionStrings:FloraDatabase")
            .expect("ConnectionStrings:FloraDatabase")
            .to_string()
    };
    let parsed = NpgsqlConnectionString::parse(&raw).expect("npgsql");
    let mut options = PgConnectOptions::new()
        .host(parsed.host.as_deref().unwrap_or("localhost"))
        .port(parsed.port.unwrap_or(5432));
    if let Some(database) = &parsed.database {
        options = options.database(database);
    }
    if let Some(username) = &parsed.username {
        options = options.username(username);
    }
    if let Some(password) = &parsed.password {
        options = options.password(password);
    }
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .expect("connect")
}

fn golden() -> Value {
    serde_json::from_str(GOLDEN).expect("organizer golden")
}

fn string(value: &Value, pointer: &str) -> String {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing {pointer}"))
        .to_string()
}

fn uuid(value: &Value, pointer: &str) -> Uuid {
    Uuid::parse_str(&string(value, pointer)).expect("uuid")
}

fn registry_from_golden(golden: &Value) -> OrganizerOwnerRegistryV2 {
    let devices = golden["registry"]["activeDevices"]
        .as_array()
        .expect("activeDevices")
        .iter()
        .map(|device| OrganizerDeviceKeysV2 {
            device_uuid: Uuid::parse_str(device["deviceUuid"].as_str().unwrap()).unwrap(),
            device_key_id: Uuid::parse_str(device["deviceKeyId"].as_str().unwrap()).unwrap(),
            signed_pre_key_dh_public_key_base64_url: device["signedPreKeyDhPublicKeyBase64Url"]
                .as_str()
                .unwrap()
                .to_string(),
            signed_pre_key_ml_kem_public_key_base64_url:
                device["signedPreKeyMlKemPublicKeyBase64Url"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            signing_ed25519_public_key_base64_url: device["signingEd25519PublicKeyBase64Url"]
                .as_str()
                .unwrap()
                .to_string(),
            signing_ml_dsa65_public_key_base64_url: device["signingMlDsa65PublicKeyBase64Url"]
                .as_str()
                .unwrap()
                .to_string(),
            account_identity_ed25519_public_key_base64_url:
                device["accountIdentityEd25519PublicKeyBase64Url"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            account_identity_ml_dsa65_public_key_base64_url:
                device["accountIdentityMlDsa65PublicKeyBase64Url"]
                    .as_str()
                    .unwrap()
                    .to_string(),
        })
        .collect();
    OrganizerOwnerRegistryV2 {
        owner_user_uuid: uuid(golden, "/registry/ownerUserUuid"),
        key_epoch_id: uuid(golden, "/registry/keyEpochId"),
        epoch_account_identity_ed25519_public_key_base64_url: string(
            golden,
            "/registry/epochAccountIdentityEd25519PublicKeyBase64Url",
        ),
        epoch_account_identity_ml_dsa65_public_key_base64_url: string(
            golden,
            "/registry/epochAccountIdentityMlDsa65PublicKeyBase64Url",
        ),
        active_devices: devices,
    }
}

struct GoldenRegistry(OrganizerOwnerRegistryV2);

impl OrganizerDeviceRegistryPort for GoldenRegistry {
    fn owner_primary_registry(
        &self,
        _owner_user_uuid: Uuid,
    ) -> BoxFuture<'_, Result<Option<OrganizerOwnerRegistryV2>, String>> {
        let registry = self.0.clone();
        Box::pin(async move { Ok(Some(registry)) })
    }
}

struct UnblockedAccounts;

impl AccountSanctionStatus for UnblockedAccounts {
    fn is_blocked(
        &self,
        _user_uuid: Uuid,
    ) -> flora_users_contracts::BoxFuture<'_, Result<bool, String>> {
        Box::pin(async { Ok(false) })
    }

    fn blocked_among(
        &self,
        _user_uuids: &[Uuid],
    ) -> flora_users_contracts::BoxFuture<'_, Result<Vec<Uuid>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

fn app(pool: &PgPool, golden: &Value) -> Router {
    let organizer = Arc::new(
        OrganizerService::new(Arc::new(OrganizerRepo::new(pool.clone())))
            .with_device_registry(Arc::new(GoldenRegistry(registry_from_golden(golden)))),
    );
    organizer_router(OrganizerState::new(organizer), Arc::new(UnblockedAccounts))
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

async fn get(router: &Router, caller: Uuid) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("GET")
        .uri(ORGANIZER)
        .body(Body::empty())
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
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("json body")
    };
    (status, body)
}

/// Structural v1 payload: the v1 validator answers, so the write is refused
/// before the store is touched.
fn v1_wire(owner: Uuid) -> String {
    let payload = serde_json::json!({ "version": 1, "ownerUserUuid": owner });
    format!(
        "fscporg1:{}",
        fscp_core::v2::encode_base64url_v2(payload.to_string().as_bytes())
    )
}

async fn seed(pool: &PgPool, owner: Uuid, revision: i64, wire: &str) {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_chat_organizer_blobs
            (owner_user_uuid, revision, wire, updated_at)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (owner_user_uuid) DO UPDATE
        SET revision = EXCLUDED.revision,
            wire = EXCLUDED.wire,
            updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(owner)
    .bind(revision)
    .bind(wire)
    .bind(time::OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .expect("seed");
}

async fn cleanup(pool: &PgPool, owner: Uuid) {
    let _ =
        sqlx::query("DELETE FROM flora_core.user_chat_organizer_blobs WHERE owner_user_uuid = $1")
            .bind(owner)
            .execute(pool)
            .await;
}

#[tokio::test]
async fn cas_accepts_stored_plus_one_and_conflicts_otherwise() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let golden = golden();
    let owner = uuid(&golden, "/inputs/ownerUserUuid");
    let wire = string(&golden, "/wire");
    let router = app(&pool, &golden);

    cleanup(&pool, owner).await;

    // Harness serverCase "matching registry and next revision": stored 2 +
    // envelope revision 3 == stored + 1.
    seed(&pool, owner, 2, "fscporg1:stored").await;
    let (status, body) = post(&router, owner, &wire).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "body: {body}");

    // The stored wire stays opaque and readable as submitted.
    let (status, blob) = get(&router, owner).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(blob["revision"], serde_json::json!(3));
    assert_eq!(blob["wire"], serde_json::json!(wire));

    // An exact replay is not stored twice: 3 is already stored, 4 is expected.
    let (status, body) = post(&router, owner, &wire).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        r#"{"error":"Chat organizer revision conflict: expected 4, have 3."}"#
    );

    // No row: the first write must be revision 1.
    cleanup(&pool, owner).await;
    let (status, body) = post(&router, owner, &wire).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        r#"{"error":"Chat organizer revision conflict: expected 1, have 3."}"#
    );

    // Harness serverCase "revision skips a value": stored 1 expects 2.
    seed(&pool, owner, 1, "fscporg1:stored").await;
    let (status, body) = post(&router, owner, &wire).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        r#"{"error":"Chat organizer revision conflict: expected 2, have 3."}"#
    );

    // Harness serverCase "revision equals the stored revision": stored 3.
    seed(&pool, owner, 3, "fscporg1:stored").await;
    let (status, _) = post(&router, owner, &wire).await;
    assert_eq!(status, StatusCode::CONFLICT);

    cleanup(&pool, owner).await;
}

#[tokio::test]
async fn rejected_write_leaves_the_store_empty() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let caller = Uuid::now_v7();
    let router = app(&pool, &golden());

    cleanup(&pool, caller).await;

    let (status, body) = post(&router, caller, &v1_wire(caller)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.contains("FSCP-ORG wire"),
        "v1 validator must answer, got: {body}"
    );

    let (status, _) = get(&router, caller).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no write on rejection");

    cleanup(&pool, caller).await;
}
