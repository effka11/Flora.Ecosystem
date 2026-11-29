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
use flora_messaging::application::fscp_v2::types::{
    FscpV2ApproveOutcome, FscpV2ApproveWrite, FscpV2D2dEnvelopeWrite, FscpV2D2dStoreError,
    FscpV2DeviceBundleOutcome, FscpV2DeviceBundleWrite, FscpV2EpochIdentity,
    FscpV2EpochIdentityWrite, FscpV2EpochWrite, FscpV2EpochWriteOutcome, FscpV2GenesisDevice,
    FscpV2KeyBackupWrite, FscpV2StateTransition, FscpV2Store, FscpV2UnlockWrite,
    FscpV2UnlockWriteOutcome, FscpV2WriteOutcome,
};
use flora_messaging::infrastructure::FscpV2PgStore;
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
        "DELETE FROM flora_core.user_e2e_key_backups_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_recovery_backups_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_key_epochs_v2 WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_device_recovery_envelopes WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_e2e_idempotency_records WHERE user_uuid = $1",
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
    let store = FscpV2PgStore::new(pool.clone());

    let outcome = store
        .unlock_complete(FscpV2UnlockWrite {
            user_uuid: user,
            backup: key_backup_write(user, EPOCH, 1, 1, Vec::new()),
            identities: vec![identity(EPOCH, EpochStatusV2::Active, 61)],
            state_transition: Some(FscpV2StateTransition {
                from: Some("Recovering".into()),
                to: "Active",
            }),
            idempotency_key: Uuid::now_v7(),
            idempotency_body_hash: "bb".repeat(32),
            now: OffsetDateTime::now_utc(),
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
    store
        .store_recovery_envelope_v2(write(r#"{"subsetIndex":0,"x":2}"#, second_id))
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
    assert!(stored.expires_at > OffsetDateTime::now_utc());

    cleanup(&pool, user).await;
}
