//! PostgreSQL integration: FCS2-3a-2b v2 lifecycle store (`FscpV2PgStore`).
//!
//! ```powershell
//! $env:FLORA_FCS2_PG = "1"
//! cargo test -p flora-messaging --features fcs2 --test fscp_v2_pg -- --nocapture --test-threads=1
//! ```
//!
//! Without `FLORA_FCS2_PG=1` the tests are no-ops (skip), like the franking and
//! device-registry PostgreSQL suites; CI runs them with the `FLORA_*` environment.
//! `FLORA_FCS2_PG_URL` overrides the connection string.
//!
//! The application services are covered branch-by-branch on the in-memory store
//! (`application::fscp_v2::tests`); this suite pins the SQL semantics of the real
//! store: revision CAS + watermark, manifest-driven identity upsert (status
//! propagation under the identity-equality guard), pending→approve→active bundles,
//! FSM transition apply/CAS inside `create_epoch`, first-recovery unlock without
//! any epoch row, and the single-envelope D2D slot.

#![cfg(feature = "fcs2")]

use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flora_auth_contracts::TrustedDeviceVerifier as _;
use flora_messaging::application::fscp_v2::EPOCHS_V2_IDEMPOTENCY_SCOPE;
use flora_messaging::application::fscp_v2::types::{
    FscpV2ApproveOutcome, FscpV2ApproveWrite, FscpV2D2dEnvelopeWrite, FscpV2D2dStoreError,
    FscpV2DeviceBundleOutcome, FscpV2DeviceBundleWrite, FscpV2EpochIdentity,
    FscpV2EpochIdentityWrite, FscpV2EpochWrite, FscpV2EpochWriteOutcome, FscpV2GenesisDevice,
    FscpV2Idempotency, FscpV2KeyBackupWrite, FscpV2StateTransition, FscpV2Store, FscpV2UnlockWrite,
    FscpV2UnlockWriteOutcome, FscpV2WriteOutcome,
};
use flora_messaging::infrastructure::{
    FscpV2PgStore, FscpV2TrustedDeviceVerifier, apply_password_reset,
};
use flora_messaging_contracts::EpochStatusV2;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::OffsetDateTime;
use uuid::Uuid;

const EPOCH: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000e1");
const EPOCH_LOCKED: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000e2");
const GENESIS_DEVICE: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000d1");
const GENESIS_DEVICE_KEY: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000f1");
const NEW_DEVICE: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000d2");
const NEW_DEVICE_KEY: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000f2");
/// Signing keys, которые approve привязывает к pending bundle (D30); active
/// bundle обязан нести те же обе половины, иначе store отвечает `ApprovalMissing`.
const APPROVED_ED25519_SEED: u8 = 51;
const APPROVED_ML_DSA_SEED: u8 = 52;
/// Both halves of the approve signature the store keeps for pending-target D2D (G1).
const APPROVED_SIGNATURE_ED25519_SEED: u8 = 53;
const APPROVED_SIGNATURE_ML_DSA_SEED: u8 = 54;

fn enabled() -> bool {
    std::env::var("FLORA_FCS2_PG").ok().as_deref() == Some("1")
}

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

fn key(seed: u8) -> String {
    URL_SAFE_NO_PAD.encode([seed; 32])
}

/// Active bundle для store-уровня: signing-ключи обязаны совпадать с approve
/// (`registry_signing_keys` декодирует обе половины до сравнения).
fn active_bundle_json(revision: u64) -> String {
    format!(
        concat!(
            r#"{{"deviceUuid":"new","bundleRevision":{},"active":true,"#,
            r#""signingEd25519PublicKeyBase64Url":"{}","#,
            r#""signingMlDsa65PublicKeyBase64Url":"{}"}}"#
        ),
        revision,
        key(APPROVED_ED25519_SEED),
        key(APPROVED_ML_DSA_SEED)
    )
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

async fn cleanup(pool: &PgPool, user: Uuid) {
    for statement in [
        "DELETE FROM flora_core.user_device_key_bundle_revisions_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_device_approvals_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_trusted_reset_devices_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_recovery_backups_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_device_recovery_envelopes WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_unlock_challenges WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    ] {
        let _ = sqlx::query(statement).bind(user).execute(pool).await;
    }
}

fn identity(epoch: Uuid, status: EpochStatusV2, seed: u8) -> FscpV2EpochIdentityWrite {
    FscpV2EpochIdentityWrite {
        key_epoch_id: epoch,
        status,
        ed25519_public_key_base64_url: key(seed),
        ml_dsa65_public_key_base64_url: key(seed + 1),
    }
}

fn key_backup_write(
    user: Uuid,
    primary: Uuid,
    backup_revision: u64,
    epoch_set_revision: u64,
    identities: Vec<FscpV2EpochIdentityWrite>,
) -> FscpV2KeyBackupWrite {
    FscpV2KeyBackupWrite {
        user_uuid: user,
        primary_key_epoch_id: primary,
        backup_key_id: Uuid::from_u128(0xbacc_0000_0000_0001),
        backup_revision,
        epoch_set_revision,
        epoch_set_hash_base64_url: key(0x90),
        record_canonical_json: format!(r#"{{"backupRevision":{backup_revision}}}"#),
        identities,
        now: OffsetDateTime::now_utc(),
    }
}

fn epoch_write(user: Uuid, epoch: Uuid, identity: FscpV2EpochIdentityWrite) -> FscpV2EpochWrite {
    FscpV2EpochWrite {
        user_uuid: user,
        new_key_epoch_id: epoch,
        new_identity: identity,
        previous_primary: None,
        backup: key_backup_write(user, epoch, 1, 1, Vec::new()),
        genesis_device: FscpV2GenesisDevice {
            device_uuid: GENESIS_DEVICE,
            device_key_id: GENESIS_DEVICE_KEY,
            bundle_canonical_json: r#"{"deviceUuid":"genesis"}"#.into(),
            bundle_revision: 1,
        },
        state_transition: None,
        idempotency_key: Uuid::now_v7(),
        idempotency_body_hash: "aa".repeat(32),
        now: OffsetDateTime::now_utc(),
    }
}

#[tokio::test]
async fn key_backup_revision_cas_and_identity_status_propagation() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    set_state(&pool, user, "Active", false).await;
    let store = FscpV2PgStore::new(pool.clone());

    let created = store
        .create_epoch(epoch_write(
            user,
            EPOCH,
            identity(EPOCH, EpochStatusV2::Active, 11),
        ))
        .await
        .expect("create epoch");
    assert!(matches!(created, FscpV2EpochWriteOutcome::Created));

    // Epoch-set revision 2 вводит locked identity второй epoch.
    let written = store
        .put_key_backup(key_backup_write(
            user,
            EPOCH,
            2,
            2,
            vec![
                identity(EPOCH, EpochStatusV2::Active, 11),
                identity(EPOCH_LOCKED, EpochStatusV2::Locked, 21),
            ],
        ))
        .await
        .expect("backup 2");
    assert!(matches!(written, FscpV2WriteOutcome::Written));

    let below = store
        .put_key_backup(key_backup_write(
            user,
            EPOCH,
            1,
            2,
            vec![identity(EPOCH, EpochStatusV2::Active, 11)],
        ))
        .await
        .expect("below watermark");
    assert!(matches!(below, FscpV2WriteOutcome::RevisionBelowWatermark));

    let gap = store
        .put_key_backup(key_backup_write(
            user,
            EPOCH,
            5,
            2,
            vec![identity(EPOCH, EpochStatusV2::Active, 11)],
        ))
        .await
        .expect("revision gap");
    assert!(matches!(gap, FscpV2WriteOutcome::RevisionConflict));

    // m4: manifest-статус применяется under the identity-equality guard,
    // is_primary существующей строки не сбрасывается.
    let written = store
        .put_key_backup(key_backup_write(
            user,
            EPOCH,
            3,
            3,
            vec![
                identity(EPOCH, EpochStatusV2::Active, 11),
                identity(EPOCH_LOCKED, EpochStatusV2::Active, 21),
            ],
        ))
        .await
        .expect("backup 3");
    assert!(matches!(written, FscpV2WriteOutcome::Written));
    let (status, is_primary): (String, bool) = sqlx::query_as(
        r#"
        SELECT status, is_primary
        FROM flora_core.user_e2e_key_epochs_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH_LOCKED)
    .fetch_one(&pool)
    .await
    .expect("locked epoch row");
    assert_eq!(status, "active", "EXCLUDED.status wins under equality");
    assert!(!is_primary, "OR guard keeps the single primary");

    // Обе половины identity неизменны для того же epoch: смена → IdentityConflict
    // без записи backup.
    let conflict = store
        .put_key_backup(key_backup_write(
            user,
            EPOCH,
            4,
            3,
            vec![
                identity(EPOCH, EpochStatusV2::Active, 11),
                identity(EPOCH_LOCKED, EpochStatusV2::Active, 31),
            ],
        ))
        .await
        .expect("identity conflict");
    assert!(matches!(conflict, FscpV2WriteOutcome::IdentityConflict));

    let stored = store
        .key_backup(user)
        .await
        .expect("key backup")
        .expect("row");
    assert_eq!(stored.backup_revision, 3, "rejected writes leave CAS state");
    let watermark: i64 = sqlx::query_scalar(
        r#"
        SELECT last_backup_revision
        FROM flora_core.user_e2e_key_epochs_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("watermark");
    assert_eq!(watermark, 3);

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn device_bundle_requires_the_approval_row_before_going_active() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    set_state(&pool, user, "Active", false).await;
    let store = FscpV2PgStore::new(pool.clone());
    store
        .create_epoch(epoch_write(
            user,
            EPOCH,
            identity(EPOCH, EpochStatusV2::Active, 41),
        ))
        .await
        .expect("create epoch");
    let now = OffsetDateTime::now_utc();

    let pending_bundle = r#"{"deviceUuid":"new","bundleRevision":1}"#.to_string();
    let pending = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 1,
            bundle_canonical_json: pending_bundle.clone(),
            account_identity: None,
            active: false,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("pending");
    assert!(matches!(pending, FscpV2DeviceBundleOutcome::Written));

    // Active bundle без approve: server-side TOFU отсутствует (D30).
    let active_bundle = active_bundle_json(1);
    let activation_identity = || FscpV2EpochIdentity {
        ed25519_public_key_base64_url: key(41),
        ml_dsa65_public_key_base64_url: key(42),
    };
    let missing = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 1,
            bundle_canonical_json: active_bundle.clone(),
            account_identity: Some(activation_identity()),
            active: true,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("active without approve");
    assert!(matches!(
        missing,
        FscpV2DeviceBundleOutcome::ApprovalMissing
    ));

    let recorded = store
        .approve_device(FscpV2ApproveWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            approving_device_uuid: GENESIS_DEVICE,
            new_device_signing_ed25519_public_key_base64_url: key(APPROVED_ED25519_SEED),
            new_device_signing_ml_dsa65_public_key_base64_url: key(APPROVED_ML_DSA_SEED),
            approval_signature_base64_url: key(APPROVED_SIGNATURE_ED25519_SEED),
            approval_ml_dsa65_signature_base64_url: key(APPROVED_SIGNATURE_ML_DSA_SEED),
            now,
        })
        .await
        .expect("approve");
    assert!(matches!(recorded, FscpV2ApproveOutcome::Recorded));

    // G1: durable approve record is readable by the owner and carries both
    // signature halves, the approved keys and `approvedAt`.
    let approval = store
        .device_approval(user, NEW_DEVICE)
        .await
        .expect("read approval")
        .expect("approval row");
    assert_eq!(approval.key_epoch_id, EPOCH);
    assert_eq!(approval.device_key_id, NEW_DEVICE_KEY);
    assert_eq!(approval.approving_device_uuid, GENESIS_DEVICE);
    assert_eq!(
        approval.new_device_signing_ed25519_public_key_base64_url,
        key(APPROVED_ED25519_SEED)
    );
    assert_eq!(
        approval.new_device_signing_ml_dsa65_public_key_base64_url,
        key(APPROVED_ML_DSA_SEED)
    );
    assert_eq!(
        approval.approval_signature_base64_url,
        key(APPROVED_SIGNATURE_ED25519_SEED)
    );
    assert_eq!(
        approval.approval_ml_dsa65_signature_base64_url,
        key(APPROVED_SIGNATURE_ML_DSA_SEED)
    );
    // Postgres `timestamptz` is microsecond-precision: compare seconds, not nanos.
    assert_eq!(approval.approved_at.unix_timestamp(), now.unix_timestamp());

    let stored_signature: (String, String) = sqlx::query_as(
        r#"
        SELECT approval_signature_base64_url, approval_ml_dsa65_signature_base64_url
        FROM flora_core.user_device_approvals_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .bind(NEW_DEVICE)
    .fetch_one(&pool)
    .await
    .expect("approval row columns");
    assert_eq!(
        stored_signature,
        (
            key(APPROVED_SIGNATURE_ED25519_SEED),
            key(APPROVED_SIGNATURE_ML_DSA_SEED)
        )
    );

    // Cross-account read is not scoped to the caller and returns no row.
    assert!(
        store
            .device_approval(Uuid::now_v7(), NEW_DEVICE)
            .await
            .expect("foreign read")
            .is_none(),
        "no cross-account approval read"
    );

    let written = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 1,
            bundle_canonical_json: active_bundle.clone(),
            account_identity: Some(activation_identity()),
            active: true,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("activation");
    assert!(matches!(written, FscpV2DeviceBundleOutcome::Written));

    let (status, revision, stored_bundle): (String, i64, String) = sqlx::query_as(
        r#"
        SELECT status, bundle_revision, bundle_canonical_json
        FROM flora_core.user_device_keys_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .bind(NEW_DEVICE)
    .fetch_one(&pool)
    .await
    .expect("active row");
    assert_eq!((status.as_str(), revision), ("active", 1));
    assert_eq!(
        stored_bundle, active_bundle,
        "bundle is stored byte-exactly"
    );

    // Active→active update требует stored + 1 и сохраняет предыдущую revision (D42).
    let updated_bundle = active_bundle_json(2);
    let updated = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 2,
            bundle_canonical_json: updated_bundle.clone(),
            account_identity: Some(activation_identity()),
            active: true,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("update");
    assert!(matches!(updated, FscpV2DeviceBundleOutcome::Written));

    let retained: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM flora_core.user_device_key_bundle_revisions_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
          AND bundle_revision = 1
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .bind(NEW_DEVICE)
    .fetch_one(&pool)
    .await
    .expect("retained revision");
    assert_eq!(
        retained, 1,
        "previous active revision retained for in-flight wire"
    );

    cleanup(&pool, user).await;
}

// ── FSM аккаунта в `create_epoch` (`apply_state_transition` + CAS) ──────────

#[tokio::test]
async fn create_epoch_applies_the_not_initialized_to_active_transition() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    let store = FscpV2PgStore::new(pool.clone());

    // Строки FSM ещё нет: `from: None` должен создать её со state = Active.
    let mut write = epoch_write(user, EPOCH, identity(EPOCH, EpochStatusV2::Active, 71));
    write.state_transition = Some(FscpV2StateTransition {
        from: None,
        to: "Active",
    });
    let outcome = store.create_epoch(write).await.expect("create epoch");
    assert!(matches!(outcome, FscpV2EpochWriteOutcome::Created));

    let state: String = sqlx::query_scalar(
        "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("account state row");
    assert_eq!(state, "Active", "not_initialized -> active (D32)");

    let epochs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("epoch count");
    assert_eq!(epochs, 1);
    let backups: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("backup count");
    assert_eq!(backups, 1);

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn expired_idempotency_record_is_not_seen_and_is_replaced_by_a_new_write() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    let store = FscpV2PgStore::new(pool.clone());
    let now = OffsetDateTime::now_utc();
    let key = Uuid::now_v7();
    let new_hash = "cc".repeat(32);
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_idempotency_records
            (idempotency_key, user_uuid, operation, request_body_hash, created_at, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(key)
    .bind(user)
    .bind(EPOCHS_V2_IDEMPOTENCY_SCOPE)
    .bind("aa".repeat(32))
    .bind(now - time::Duration::hours(25))
    .bind(now - time::Duration::hours(1))
    .execute(&pool)
    .await
    .expect("expired idempotency row");

    // The pre-check treats the expired row as absent (U3-005-R1).
    assert_eq!(
        store
            .idempotency(user, key, EPOCHS_V2_IDEMPOTENCY_SCOPE, &new_hash, now)
            .await
            .expect("idempotency pre-check"),
        FscpV2Idempotency::NotSeen,
        "expired row is absent",
    );

    // A write with the same key replaces the expired row instead of leaving it stale.
    let mut write = epoch_write(user, EPOCH, identity(EPOCH, EpochStatusV2::Active, 71));
    write.state_transition = Some(FscpV2StateTransition {
        from: None,
        to: "Active",
    });
    write.idempotency_key = key;
    write.idempotency_body_hash = new_hash.clone();
    write.now = now;
    let outcome = store.create_epoch(write).await.expect("create epoch");
    assert!(matches!(outcome, FscpV2EpochWriteOutcome::Created));

    let (stored_hash, expires_at): (String, OffsetDateTime) = sqlx::query_as(
        r#"
        SELECT request_body_hash, expires_at
        FROM flora_core.user_e2e_idempotency_records
        WHERE idempotency_key = $1
        "#,
    )
    .bind(key)
    .fetch_one(&pool)
    .await
    .expect("replaced idempotency row");
    assert_eq!(
        stored_hash, new_hash,
        "expired row replaced by the new write"
    );
    assert!(
        expires_at > now + time::Duration::hours(23),
        "fresh record carries the 24h TTL"
    );
    assert_eq!(
        store
            .idempotency(user, key, EPOCHS_V2_IDEMPOTENCY_SCOPE, &new_hash, now)
            .await
            .expect("idempotency replay"),
        FscpV2Idempotency::Replay,
    );
    assert_eq!(
        store
            .idempotency(
                user,
                key,
                EPOCHS_V2_IDEMPOTENCY_SCOPE,
                &"dd".repeat(32),
                now,
            )
            .await
            .expect("idempotency conflict"),
        FscpV2Idempotency::Conflict,
    );

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn create_epoch_state_cas_miss_rolls_back_the_epoch_and_backup() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    set_state(&pool, user, "Active", false).await;
    let store = FscpV2PgStore::new(pool.clone());

    // Сервис видел Locked, но конкурентный запрос уже перевёл аккаунт в Active:
    // `WHERE state = $2` не совпадает — транзакция откатывает epoch/device/backup.
    let mut write = epoch_write(user, EPOCH, identity(EPOCH, EpochStatusV2::Active, 81));
    write.state_transition = Some(FscpV2StateTransition {
        from: Some("Locked".into()),
        to: "ActiveNewEpoch",
    });
    let outcome = store.create_epoch(write).await.expect("create epoch");
    assert!(matches!(outcome, FscpV2EpochWriteOutcome::NotAllowed));

    let epochs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("epoch count");
    assert_eq!(epochs, 0, "CAS miss leaves no epoch row");
    let backups: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("backup count");
    assert_eq!(backups, 0, "CAS miss leaves no backup row");
    let devices: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_device_keys_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("device count");
    assert_eq!(devices, 0, "CAS miss leaves no genesis device");
    let idempotency: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("idempotency count");
    assert_eq!(idempotency, 0, "CAS miss records no idempotency key");

    let state: String = sqlx::query_scalar(
        "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("account state row");
    assert_eq!(
        state, "Active",
        "CAS miss leaves the account state unchanged"
    );

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn unlock_complete_without_an_epoch_row_creates_the_primary_and_moves_the_fsm() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    set_state(&pool, user, "Recovering", false).await;
    let challenge_id = Uuid::now_v7();
    let reset_request_id = Uuid::now_v7();
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_e2e_unlock_challenges
            (challenge_id, user_uuid, reset_request_id, canonical_payload_preview,
             expires_at, is_used, created_at)
        VALUES ($1, $2, $3, '', $4, false, $5)
        "#,
    )
    .bind(challenge_id)
    .bind(user)
    .bind(reset_request_id)
    .bind(now + time::Duration::minutes(15))
    .bind(now)
    .execute(&pool)
    .await
    .expect("unlock challenge");
    let store = FscpV2PgStore::new(pool.clone());

    let outcome = store
        .unlock_complete(FscpV2UnlockWrite {
            user_uuid: user,
            challenge_id,
            reset_request_id,
            backup: key_backup_write(user, EPOCH, 1, 1, Vec::new()),
            identities: vec![identity(EPOCH, EpochStatusV2::Active, 61)],
            state_transition: Some(FscpV2StateTransition {
                from: Some("Recovering".into()),
                to: "Active",
            }),
            idempotency_key: Uuid::now_v7(),
            idempotency_body_hash: "bb".repeat(32),
            now,
        })
        .await
        .expect("unlock without epoch row");
    assert!(matches!(outcome, FscpV2UnlockWriteOutcome::Written));

    let (is_primary, last_backup_revision): (bool, i64) = sqlx::query_as(
        r#"
        SELECT is_primary, last_backup_revision
        FROM flora_core.user_e2e_key_epochs_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("identity row created");
    assert!(is_primary);
    assert_eq!(last_backup_revision, 1);

    let state: String = sqlx::query_scalar(
        "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("account state");
    assert_eq!(
        state, "Active",
        "recovering -> active in the same transaction"
    );

    let stored = store
        .key_backup(user)
        .await
        .expect("key backup")
        .expect("row");
    assert_eq!(stored.backup_revision, 1);

    let used: bool = sqlx::query_scalar(
        "SELECT is_used FROM flora_core.user_e2e_unlock_challenges WHERE challenge_id = $1",
    )
    .bind(challenge_id)
    .fetch_one(&pool)
    .await
    .expect("challenge consumed");
    assert!(used, "the challenge is consumed in the unlock transaction");

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn d2d_single_envelope_replay_conflicts_and_keeps_one_slot() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    let target = Uuid::now_v7();
    let source = Uuid::now_v7();
    let request_id = Uuid::now_v7();
    cleanup(&pool, user).await;
    let store = FscpV2PgStore::new(pool.clone());

    let write = |body: &str, request_id: Uuid| FscpV2D2dEnvelopeWrite {
        user_uuid: user,
        key_epoch_id: EPOCH,
        target_device_uuid: target,
        source_device_uuid: source,
        recovery_request_id: request_id,
        transferred_key_epoch_ids: vec![EPOCH],
        envelope_canonical_json: body.to_string(),
        subset_index: 0,
        trusted_device_approval_token: None,
    };

    let first = store
        .store_recovery_envelope_v2(write(r#"{"subsetIndex":0}"#, request_id))
        .await
        .expect("first envelope");
    let replay = store
        .store_recovery_envelope_v2(write(r#"{"subsetIndex":0}"#, request_id))
        .await
        .expect("exact replay");
    assert_eq!(first, replay, "same request id + body keeps expiresAt");

    match store
        .store_recovery_envelope_v2(write(r#"{"subsetIndex":0,"x":1}"#, request_id))
        .await
    {
        Err(FscpV2D2dStoreError::SubsetConflict) => {}
        other => panic!("ожидался SubsetConflict, получено {other:?}"),
    }

    // Один slot на (user, epoch, target): новый request id заменяет конверт.
    let second_id = Uuid::now_v7();
    let mut second = write(r#"{"subsetIndex":0,"x":2}"#, second_id);
    second.trusted_device_approval_token = Some("fet1.relay.token".into());
    store
        .store_recovery_envelope_v2(second)
        .await
        .expect("second envelope");
    let stored = store
        .recovery_envelope_v2(user, EPOCH, target)
        .await
        .expect("fetch")
        .expect("stored envelope");
    assert_eq!(stored.recovery_request_id, second_id);
    assert_eq!(stored.source_device_uuid, source);
    assert_eq!(stored.transferred_key_epoch_ids, vec![EPOCH]);
    assert_eq!(
        stored.trusted_device_approval_token.as_deref(),
        Some("fet1.relay.token")
    );
    assert!(stored.expires_at > OffsetDateTime::now_utc());

    cleanup(&pool, user).await;
}

// ── Normal v2 epoch rotation (§3.7, D41; `FCS2-3a-3`) ──────────────────────

const EPOCH_ROTATED: Uuid = uuid::uuid!("00000000-0000-4000-8000-0000000000e3");

fn rotation_write(
    user: Uuid,
    previous: Uuid,
    new_epoch: Uuid,
    transition: FscpV2StateTransition,
) -> FscpV2EpochWrite {
    let mut write = epoch_write(
        user,
        new_epoch,
        identity(new_epoch, EpochStatusV2::Active, 91),
    );
    write.previous_primary = Some(previous);
    write.state_transition = Some(transition);
    write.idempotency_body_hash = "cc".repeat(32);
    write
}

#[tokio::test]
async fn normal_rotation_locks_the_previous_primary_and_starts_the_new_epoch_at_revision_one() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    set_state(&pool, user, "Locked", false).await;
    let store = FscpV2PgStore::new(pool.clone());

    // Old v2 primary epoch with a backup watermark of 2 and a pending device.
    let created = store
        .create_epoch(epoch_write(
            user,
            EPOCH,
            identity(EPOCH, EpochStatusV2::Active, 71),
        ))
        .await
        .expect("old primary");
    assert!(matches!(created, FscpV2EpochWriteOutcome::Created));
    let written = store
        .put_key_backup(key_backup_write(user, EPOCH, 2, 1, Vec::new()))
        .await
        .expect("old backup");
    assert!(matches!(written, FscpV2WriteOutcome::Written));
    let now = OffsetDateTime::now_utc();
    let pending = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 1,
            bundle_canonical_json: r#"{"deviceUuid":"old-pending"}"#.into(),
            account_identity: None,
            active: false,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("old pending device");
    assert!(matches!(pending, FscpV2DeviceBundleOutcome::Written));

    let rotation = rotation_write(
        user,
        EPOCH,
        EPOCH_ROTATED,
        FscpV2StateTransition {
            from: Some("Locked".into()),
            to: "ActiveNewEpoch",
        },
    );
    let idempotency_key = rotation.idempotency_key;
    let outcome = store
        .create_epoch(rotation.clone())
        .await
        .expect("rotation");
    assert!(matches!(outcome, FscpV2EpochWriteOutcome::Created));

    // Old epoch: locked, no longer primary, its watermark untouched.
    let (old_status, old_primary, old_watermark): (String, bool, i64) = sqlx::query_as(
        r#"
        SELECT status, is_primary, last_backup_revision
        FROM flora_core.user_e2e_key_epochs_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("old epoch row");
    assert_eq!(
        (old_status.as_str(), old_primary, old_watermark),
        ("locked", false, 2)
    );

    // New epoch: active primary, watermark/revision start at 1, recovery at 0.
    let (new_status, new_primary, new_watermark, new_recovery): (String, bool, i64, i64) =
        sqlx::query_as(
            r#"
            SELECT status, is_primary, last_backup_revision, last_recovery_revision
            FROM flora_core.user_e2e_key_epochs_v2
            WHERE user_uuid = $1 AND key_epoch_id = $2
            "#,
        )
        .bind(user)
        .bind(EPOCH_ROTATED)
        .fetch_one(&pool)
        .await
        .expect("new epoch row");
    assert_eq!(
        (
            new_status.as_str(),
            new_primary,
            new_watermark,
            new_recovery
        ),
        ("active", true, 1, 0)
    );

    // Old-epoch devices are revoked in the same transaction; the genesis device
    // of the new epoch is active.
    let old_device: String = sqlx::query_scalar(
        r#"
        SELECT status
        FROM flora_core.user_device_keys_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .bind(NEW_DEVICE)
    .fetch_one(&pool)
    .await
    .expect("old device row");
    assert_eq!(old_device, "revoked");
    let (genesis_status, genesis_revision): (String, i64) = sqlx::query_as(
        r#"
        SELECT status, bundle_revision
        FROM flora_core.user_device_keys_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
        "#,
    )
    .bind(user)
    .bind(EPOCH_ROTATED)
    .bind(GENESIS_DEVICE)
    .fetch_one(&pool)
    .await
    .expect("genesis row");
    assert_eq!((genesis_status.as_str(), genesis_revision), ("active", 1));

    // Both backups stay: the previous record is opaque and not rewritten; the new
    // epoch's record starts at revision 1 with its own commitment.
    let backups: Vec<(Uuid, i64, i64)> = sqlx::query_as(
        r#"
        SELECT primary_key_epoch_id, backup_revision, epoch_set_revision
        FROM flora_core.user_e2e_key_backups_v2
        WHERE user_uuid = $1
        ORDER BY primary_key_epoch_id
        "#,
    )
    .bind(user)
    .fetch_all(&pool)
    .await
    .expect("backup rows");
    assert_eq!(backups.len(), 2);
    let old_backup = backups
        .iter()
        .find(|(epoch, _, _)| *epoch == EPOCH)
        .expect("old backup");
    assert_eq!((old_backup.1, old_backup.2), (2, 1));
    let new_backup = backups
        .iter()
        .find(|(epoch, _, _)| *epoch == EPOCH_ROTATED)
        .expect("new backup");
    assert_eq!((new_backup.1, new_backup.2), (1, 1));

    let state: String = sqlx::query_scalar(
        "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("state");
    assert_eq!(state, "ActiveNewEpoch", "locked -> active_new_epoch");

    // Exact replay is idempotent; a second rotation is refused by the state CAS.
    let replay = store.create_epoch(rotation).await.expect("exact replay");
    assert!(matches!(replay, FscpV2EpochWriteOutcome::Idempotent));
    let idempotency: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_idempotency_records WHERE idempotency_key = $1",
    )
    .bind(idempotency_key)
    .fetch_one(&pool)
    .await
    .expect("idempotency");
    assert_eq!(idempotency, 1);

    let mut second = rotation_write(
        user,
        EPOCH_ROTATED,
        Uuid::now_v7(),
        FscpV2StateTransition {
            from: Some("Locked".into()),
            to: "ActiveNewEpoch",
        },
    );
    second.idempotency_key = Uuid::now_v7();
    let refused = store.create_epoch(second).await.expect("second rotation");
    assert!(matches!(refused, FscpV2EpochWriteOutcome::NotAllowed));

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn normal_rotation_cas_miss_rolls_back_the_lock_and_the_revocation() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    set_state(&pool, user, "Active", false).await;
    let store = FscpV2PgStore::new(pool.clone());

    // Old primary epoch with a pending device; the account is `Active`, not
    // `Locked`, so the transition CAS must reject the rotation after the store
    // already locked the epoch and revoked its devices — the transaction must
    // roll both back.
    let created = store
        .create_epoch(epoch_write(
            user,
            EPOCH,
            identity(EPOCH, EpochStatusV2::Active, 81),
        ))
        .await
        .expect("old primary");
    assert!(matches!(created, FscpV2EpochWriteOutcome::Created));
    let now = OffsetDateTime::now_utc();
    let pending = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 1,
            bundle_canonical_json: r#"{"deviceUuid":"old-pending"}"#.into(),
            account_identity: None,
            active: false,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("pending device");
    assert!(matches!(pending, FscpV2DeviceBundleOutcome::Written));

    let rotation = rotation_write(
        user,
        EPOCH,
        EPOCH_ROTATED,
        FscpV2StateTransition {
            from: Some("Locked".into()),
            to: "ActiveNewEpoch",
        },
    );
    let rotation_idempotency_key = rotation.idempotency_key;
    let outcome = store.create_epoch(rotation).await.expect("rotation");
    assert!(matches!(outcome, FscpV2EpochWriteOutcome::NotAllowed));

    let (status, is_primary): (String, bool) = sqlx::query_as(
        r#"
        SELECT status, is_primary
        FROM flora_core.user_e2e_key_epochs_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_one(&pool)
    .await
    .expect("old epoch row");
    assert_eq!(
        (status.as_str(), is_primary),
        ("active", true),
        "the rolled-back lock leaves the old epoch active and primary"
    );

    let device: String = sqlx::query_scalar(
        r#"
        SELECT status
        FROM flora_core.user_device_keys_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2 AND device_uuid = $3
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .bind(NEW_DEVICE)
    .fetch_one(&pool)
    .await
    .expect("device row");
    assert_eq!(
        device, "pending",
        "the rolled-back revoke leaves the device"
    );

    let epochs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("epoch count");
    assert_eq!(epochs, 1, "no new epoch row");
    let new_devices: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM flora_core.user_device_keys_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH_ROTATED)
    .fetch_one(&pool)
    .await
    .expect("new devices");
    assert_eq!(new_devices, 0, "no genesis device");
    let backups: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*)
        FROM flora_core.user_e2e_key_backups_v2
        WHERE user_uuid = $1 AND primary_key_epoch_id = $2
        "#,
    )
    .bind(user)
    .bind(EPOCH_ROTATED)
    .fetch_one(&pool)
    .await
    .expect("backups");
    assert_eq!(backups, 0, "no new backup row");
    let idempotency: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_e2e_idempotency_records WHERE idempotency_key = $1",
    )
    .bind(rotation_idempotency_key)
    .fetch_one(&pool)
    .await
    .expect("idempotency");
    assert_eq!(
        idempotency, 0,
        "the rolled-back rotation records no idempotency key"
    );

    let state: String = sqlx::query_scalar(
        "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("state");
    assert_eq!(state, "Active");

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn password_reset_revokes_devices_and_trusts_only_the_reset_device_until_rotation() {
    if !enabled() {
        eprintln!("skip: set FLORA_FCS2_PG=1");
        return;
    }
    let pool = connect().await;
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;
    let verifier = FscpV2TrustedDeviceVerifier::new(pool.clone());
    assert!(
        !verifier
            .is_trusted_device(user, GENESIS_DEVICE)
            .await
            .expect("an unknown device is untrusted without a trust row")
    );
    verifier
        .grant_trust(user, GENESIS_DEVICE)
        .await
        .expect("grant trust");
    assert!(
        verifier
            .is_trusted_device(user, GENESIS_DEVICE)
            .await
            .expect("an explicitly trusted device is trusted")
    );
    verifier
        .revoke_trust(user, GENESIS_DEVICE)
        .await
        .expect("revoke trust");
    assert!(
        !verifier
            .is_trusted_device(user, GENESIS_DEVICE)
            .await
            .expect("revoked trust is removed")
    );
    set_state(&pool, user, "Active", false).await;
    let store = FscpV2PgStore::new(pool.clone());
    let created = store
        .create_epoch(epoch_write(
            user,
            EPOCH,
            identity(EPOCH, EpochStatusV2::Active, 101),
        ))
        .await
        .expect("old primary");
    assert!(matches!(created, FscpV2EpochWriteOutcome::Created));

    let now = OffsetDateTime::now_utc();
    let pending = store
        .put_device_bundle(FscpV2DeviceBundleWrite {
            user_uuid: user,
            key_epoch_id: EPOCH,
            device_uuid: NEW_DEVICE,
            device_key_id: NEW_DEVICE_KEY,
            bundle_revision: 1,
            bundle_canonical_json: r#"{"deviceUuid":"reset-device"}"#.into(),
            account_identity: None,
            active: false,
            allow_unapproved_activation: false,
            reap: Vec::new(),
            now,
        })
        .await
        .expect("pending reset device");
    assert!(matches!(pending, FscpV2DeviceBundleOutcome::Written));
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_device_approvals_v2
            (user_uuid, key_epoch_id, device_uuid, device_key_id,
             approving_device_uuid,
             new_device_signing_ed25519_public_key_base64_url,
             new_device_signing_ml_dsa65_public_key_base64_url,
             approval_signature_base64_url,
             approval_ml_dsa65_signature_base64_url, approved_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .bind(NEW_DEVICE)
    .bind(NEW_DEVICE_KEY)
    .bind(GENESIS_DEVICE)
    .bind(key(APPROVED_ED25519_SEED))
    .bind(key(APPROVED_ML_DSA_SEED))
    .bind(key(APPROVED_SIGNATURE_ED25519_SEED))
    .bind(key(APPROVED_SIGNATURE_ML_DSA_SEED))
    .bind(now)
    .execute(&pool)
    .await
    .expect("approval row");

    apply_password_reset(&pool, user, Some(NEW_DEVICE))
        .await
        .expect("password reset hook");

    let state: String = sqlx::query_scalar(
        "SELECT state FROM flora_core.user_e2e_account_states WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("state");
    assert_eq!(state, "Locked");

    let statuses: Vec<(String, Option<OffsetDateTime>)> = sqlx::query_as(
        r#"
        SELECT status, revoked_at
        FROM flora_core.user_device_keys_v2
        WHERE user_uuid = $1 AND key_epoch_id = $2
        ORDER BY device_uuid
        "#,
    )
    .bind(user)
    .bind(EPOCH)
    .fetch_all(&pool)
    .await
    .expect("devices");
    assert_eq!(statuses.len(), 2);
    for (status, revoked_at) in &statuses {
        assert_eq!(status, "revoked");
        assert!(revoked_at.is_some());
    }
    let approvals: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_device_approvals_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("approvals");
    assert_eq!(approvals, 0, "approvals of revoked devices are removed");

    assert!(
        verifier
            .is_trusted_device(user, NEW_DEVICE)
            .await
            .expect("reset device trust")
    );
    assert!(
        !verifier
            .is_trusted_device(user, GENESIS_DEVICE)
            .await
            .expect("old device trust")
    );

    let mut rotation = rotation_write(
        user,
        EPOCH,
        EPOCH_ROTATED,
        FscpV2StateTransition {
            from: Some("Locked".into()),
            to: "ActiveNewEpoch",
        },
    );
    rotation.genesis_device.device_uuid = NEW_DEVICE;
    rotation.genesis_device.device_key_id = NEW_DEVICE_KEY;
    rotation.genesis_device.bundle_canonical_json = r#"{"deviceUuid":"reset-device"}"#.into();
    let rotated = store
        .create_epoch(rotation)
        .await
        .expect("rotation by reset device");
    assert!(matches!(rotated, FscpV2EpochWriteOutcome::Created));

    let markers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.user_trusted_reset_devices_v2 WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_one(&pool)
    .await
    .expect("reset markers");
    assert_eq!(markers, 0, "the marker ends with the new primary epoch");
    assert!(
        verifier
            .is_trusted_device(user, NEW_DEVICE)
            .await
            .expect("genesis trust")
    );
    assert!(
        !verifier
            .is_trusted_device(user, GENESIS_DEVICE)
            .await
            .expect("old genesis is not trusted in the new epoch")
    );

    cleanup(&pool, user).await;
}
