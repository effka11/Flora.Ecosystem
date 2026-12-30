//! PostgreSQL integration: legacy device migration (`errata-7`).
//!
//! ```powershell
//! $env:FLORA_DEVICE_PG = "1"
//! cargo test -p flora-messaging --test device_registry_pg -- --nocapture --test-threads=1
//! ```
//!
//! Without `FLORA_DEVICE_PG=1` the tests are no-ops (skip), like the franking
//! PostgreSQL suite. `FLORA_DEVICE_PG_URL` overrides the connection string.

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flora_messaging::infrastructure::{
    E2eEpochRepoError, fetch_recovery_envelope, migrate_legacy_device, store_recovery_envelope,
};
use flora_messaging_contracts::MigrateLegacyDeviceRequestDto;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::OffsetDateTime;
use uuid::Uuid;

const EPOCH: Uuid = uuid::uuid!("00000000-0000-4000-8000-000000000001");

fn enabled() -> bool {
    std::env::var("FLORA_DEVICE_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_DEVICE_PG_URL") {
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

fn key(seed: u8) -> String {
    URL_SAFE_NO_PAD.encode([seed; 32])
}

fn request(signing: &str, agreement: &str) -> MigrateLegacyDeviceRequestDto {
    MigrateLegacyDeviceRequestDto {
        signing_public_key_base64_url: signing.to_string(),
        agreement_public_key_base64_url: agreement.to_string(),
        display_name: Some("Shell".into()),
    }
}

async fn set_state(pool: &PgPool, user: Uuid, state: &str, freeze: bool) {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_account_states
            (user_uuid, state, "freeze", created_at, updated_at)
        VALUES ($1, $2, $3, $4, $4)
        "#,
    )
    .bind(user)
    .bind(state)
    .bind(freeze)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .expect("account state");
}

async fn seed_legacy_key(pool: &PgPool, user: Uuid, device_uuid: Uuid, agreement: &str) {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_keys
            (user_uuid, public_key_base64, device_uuid, updated_at)
        VALUES ($1, $2, $3, $4)
        "#,
    )
    .bind(user)
    .bind(agreement)
    .bind(device_uuid)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .expect("legacy key");
}

async fn cleanup(pool: &PgPool, user: Uuid) {
    for statement in [
        "DELETE FROM flora_core.user_device_keys WHERE user_uuid = $1",
        "DELETE FROM flora_core.key_epoch_public_identities WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_keys WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_device_recovery_envelopes WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    ] {
        let _ = sqlx::query(statement).bind(user).execute(pool).await;
    }
}

#[tokio::test]
async fn migrates_the_legacy_binding_once() {
    if !enabled() {
        eprintln!("skip: set FLORA_DEVICE_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    let legacy_device = Uuid::now_v7();
    let agreement = key(7);
    let signing = key(8);
    set_state(&pool, user, "ActiveNewEpoch", false).await;
    seed_legacy_key(&pool, user, legacy_device, &agreement).await;

    let created = migrate_legacy_device(&pool, user, EPOCH, &request(&signing, &agreement))
        .await
        .expect("migration");
    assert_eq!(created, legacy_device);

    let row: (String, String, String, String) = sqlx::query_as(
        r#"
        SELECT status, signing_public_key_base64url,
               agreement_public_key_base64url, display_name
        FROM flora_core.user_device_keys
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("device row");
    assert_eq!(
        row,
        (
            "Active".into(),
            signing.clone(),
            agreement.clone(),
            "Shell".into()
        )
    );

    let identity: String = sqlx::query_scalar(
        r#"
        SELECT epoch_account_identity_public_key_base64url
        FROM flora_core.key_epoch_public_identities
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("identity row");
    assert_eq!(identity, signing);

    // The same request is an idempotent replay and does not create a second row.
    assert_eq!(
        migrate_legacy_device(&pool, user, EPOCH, &request(&signing, &agreement))
            .await
            .expect("replay"),
        legacy_device
    );
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_device_keys WHERE user_uuid = $1 AND key_epoch_id = $2",
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("count");
    assert_eq!(rows, 1);

    // The same legacy device with different keys is a conflict, not a rewrite.
    assert!(matches!(
        migrate_legacy_device(&pool, user, EPOCH, &request(&key(9), &agreement)).await,
        Err(E2eEpochRepoError::Conflict(_))
    ));

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn rejects_foreign_or_malformed_migrations() {
    if !enabled() {
        eprintln!("skip: set FLORA_DEVICE_PG=1");
        return;
    }
    let pool = connect().await;

    // No legacy binding at all.
    let no_binding = Uuid::now_v7();
    set_state(&pool, no_binding, "Active", false).await;
    assert!(matches!(
        migrate_legacy_device(&pool, no_binding, EPOCH, &request(&key(1), &key(2))).await,
        Err(E2eEpochRepoError::Forbidden(_))
    ));

    // Binding exists, but the agreement key does not match it.
    let mismatch = Uuid::now_v7();
    set_state(&pool, mismatch, "Active", false).await;
    seed_legacy_key(&pool, mismatch, Uuid::now_v7(), &key(3)).await;
    assert!(matches!(
        migrate_legacy_device(&pool, mismatch, EPOCH, &request(&key(1), &key(4))).await,
        Err(E2eEpochRepoError::Forbidden(_))
    ));

    // Malformed signing key.
    let malformed = Uuid::now_v7();
    set_state(&pool, malformed, "Active", false).await;
    seed_legacy_key(&pool, malformed, Uuid::now_v7(), &key(5)).await;
    assert!(matches!(
        migrate_legacy_device(&pool, malformed, EPOCH, &request("short", &key(5))).await,
        Err(E2eEpochRepoError::InvalidRequest(_))
    ));

    // Locked accounts cannot migrate.
    let locked = Uuid::now_v7();
    set_state(&pool, locked, "Locked", false).await;
    seed_legacy_key(&pool, locked, Uuid::now_v7(), &key(6)).await;
    assert!(matches!(
        migrate_legacy_device(&pool, locked, EPOCH, &request(&key(7), &key(6))).await,
        Err(E2eEpochRepoError::AccountNotInRequiredState(_))
    ));

    // A frozen account cannot migrate even in an otherwise allowed state.
    let frozen = Uuid::now_v7();
    set_state(&pool, frozen, "Active", true).await;
    seed_legacy_key(&pool, frozen, Uuid::now_v7(), &key(13)).await;
    assert!(matches!(
        migrate_legacy_device(&pool, frozen, EPOCH, &request(&key(14), &key(13))).await,
        Err(E2eEpochRepoError::AccountNotInRequiredState(_))
    ));

    // Named epochs are not a migration target.
    let named = Uuid::now_v7();
    set_state(&pool, named, "Active", false).await;
    seed_legacy_key(&pool, named, Uuid::now_v7(), &key(15)).await;
    assert!(matches!(
        migrate_legacy_device(&pool, named, Uuid::now_v7(), &request(&key(16), &key(15))).await,
        Err(E2eEpochRepoError::InvalidRequest(_))
    ));

    // An epoch that already lists another device is not a genesis epoch.
    let taken = Uuid::now_v7();
    set_state(&pool, taken, "Active", false).await;
    seed_legacy_key(&pool, taken, Uuid::now_v7(), &key(10)).await;
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_device_keys
            (device_uuid, user_uuid, key_epoch_id, display_name,
             signing_public_key_base64url, agreement_public_key_base64url,
             status, created_at)
        VALUES ($1, $2, $3, '', $4, $4, 'Active', $5)
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(taken)
    .bind(EPOCH)
    .bind(key(11))
    .bind(OffsetDateTime::now_utc())
    .execute(&pool)
    .await
    .expect("other device");
    assert!(matches!(
        migrate_legacy_device(&pool, taken, EPOCH, &request(&key(12), &key(10))).await,
        Err(E2eEpochRepoError::Conflict(_))
    ));

    for user in [
        no_binding, mismatch, malformed, locked, frozen, named, taken,
    ] {
        cleanup(&pool, user).await;
    }
}

#[tokio::test]
async fn a_new_identity_can_become_the_genesis_device() {
    if !enabled() {
        eprintln!("skip: set FLORA_DEVICE_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    let legacy_device = Uuid::now_v7();
    let agreement = key(20);
    // The shell publishes its identity before any backup exists, so the account
    // is still `NotInitialized` on the first chat unlock.
    set_state(&pool, user, "NotInitialized", false).await;
    seed_legacy_key(&pool, user, legacy_device, &agreement).await;

    assert_eq!(
        migrate_legacy_device(&pool, user, EPOCH, &request(&key(21), &agreement))
            .await
            .expect("genesis migration"),
        legacy_device
    );

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn the_approval_token_is_stored_next_to_the_envelope() {
    if !enabled() {
        eprintln!("skip: set FLORA_DEVICE_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    let target = Uuid::now_v7();
    let source = Uuid::now_v7();
    let request_id = Uuid::now_v7();
    cleanup(&pool, user).await;

    let expires = store_recovery_envelope(
        &pool,
        user,
        EPOCH,
        target,
        source,
        request_id,
        &[EPOCH],
        "{}",
        Some("fet1.token-a"),
    )
    .await
    .expect("store");
    assert!(expires > OffsetDateTime::now_utc());

    let row = fetch_recovery_envelope(&pool, user, EPOCH, target)
        .await
        .expect("fetch")
        .expect("stored row");
    assert_eq!(
        row.trusted_device_approval_token.as_deref(),
        Some("fet1.token-a")
    );

    // A replay of the same envelope with the newer approval keeps the request id
    // and replaces the token.
    let replayed = store_recovery_envelope(
        &pool,
        user,
        EPOCH,
        target,
        source,
        request_id,
        &[EPOCH],
        "{}",
        Some("fet1.token-b"),
    )
    .await
    .expect("replay");
    assert_eq!(replayed, expires);
    let row = fetch_recovery_envelope(&pool, user, EPOCH, target)
        .await
        .expect("fetch")
        .expect("stored row");
    assert_eq!(
        row.trusted_device_approval_token.as_deref(),
        Some("fet1.token-b")
    );

    cleanup(&pool, user).await;
}
