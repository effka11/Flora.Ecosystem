//! PostgreSQL integration for the fresh account-recovery session store (§3.7, D41).
//!
//! Env-gated: requires a live `flora_core` with the `flora_auth` migrations applied
//! (`password_reset_grants.purpose`). Exercises the repository half of the
//! `AccountRecoverySessionVerifier` port: the one-shot grant promotion, the
//! purpose-scoped lookup and the expiry classification. Also covers the
//! transactional password-reset completion (`PasswordResetService::complete`):
//! grant promotion, password change and security-log write commit together or
//! not at all. The same transactional rule is checked for the direct password
//! change (`AuthRepo::update_password_hash`).
//!
//! Run (PowerShell):
//! ```powershell
//! $env:FLORA_AUTH_RECOVERY_PG = "1"
//! # optional, defaults to backend/appsettings:
//! # $env:FLORA_AUTH_RECOVERY_PG_URL = "Host=localhost;Database=flora_core;Username=...;Password=..."
//! cargo test -p flora-auth --test account_recovery_sessions_pg -- --nocapture --test-threads=1
//! ```
//! Without `FLORA_AUTH_RECOVERY_PG=1` every test returns as a no-op.

use std::path::PathBuf;
use std::sync::Arc;

use flora_auth::application::password_reset::{PasswordResetCompleteError, PasswordResetService};
use flora_auth::infrastructure::password::verify_password;
use flora_auth::infrastructure::recovery_session::classify_account_recovery_session;
use flora_auth::infrastructure::repo::AuthRepo;
use flora_auth_contracts::{AccountRecoverySessionError, VerifiedAccountRecoverySession};
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use flora_verification_contracts::{
    BoxFuture, ChallengeBeginResult, ChallengeValidateResult, VerificationChallengePort,
};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Fixed valid stored Argon2id hash (the golden vector from
/// `infrastructure::password`): the test only needs the old value to differ
/// from the new one.
const OLD_STORED_HASH: &str = "8OHSw7Sllod4aVpLPC0eD0W2OWZGOzFd9mmPwRicJvM8XHz2Y/DIKgTVA6aqL/Hc";
const NEW_PASSWORD: &str = "new-recovery-password-123";

fn enabled() -> bool {
    std::env::var("FLORA_AUTH_RECOVERY_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_AUTH_RECOVERY_PG_URL") {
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
    if let Some(search_path) = &parsed.search_path {
        options = options.options([("search_path", search_path.as_str())]);
    }
    PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .expect("connect postgres")
}

async fn cleanup(pool: &PgPool, user: Uuid) {
    sqlx::query("DELETE FROM flora_core.password_reset_grants WHERE user_uuid = $1")
        .bind(user)
        .execute(pool)
        .await
        .expect("cleanup grants");
}

async fn purpose(pool: &PgPool, token: Uuid) -> String {
    sqlx::query_scalar(
        "SELECT purpose FROM flora_core.password_reset_grants WHERE completion_token = $1",
    )
    .bind(token)
    .fetch_one(pool)
    .await
    .expect("stored purpose")
}

async fn expires_at(pool: &PgPool, token: Uuid) -> OffsetDateTime {
    sqlx::query_scalar(
        "SELECT expires_at FROM flora_core.password_reset_grants WHERE completion_token = $1",
    )
    .bind(token)
    .fetch_one(pool)
    .await
    .expect("stored expiry")
}

/// Minimal account row for the completion flow; username/email/phone are unique
/// per account.
async fn insert_account(pool: &PgPool, password_hash: &str) -> Uuid {
    let user_uuid = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_accounts (
            user_uuid, username, updated_at, password_hash, email, phone,
            phone_verified, status, two_factor_enabled, two_factor_secret
        ) VALUES ($1,$2,now(),$3,$4,$5,false,0,false,NULL)
        "#,
    )
    .bind(user_uuid)
    .bind(format!("recovery-pg-{user_uuid}"))
    .bind(password_hash)
    .bind(format!("{user_uuid}@recovery.test"))
    .bind(format!("78{:09}", user_uuid.as_u128() % 1_000_000_000))
    .execute(pool)
    .await
    .expect("insert account");
    user_uuid
}

async fn password_updated_at(pool: &PgPool, user: Uuid) -> Option<OffsetDateTime> {
    sqlx::query_scalar::<_, Option<OffsetDateTime>>(
        "SELECT password_updated_at FROM flora_core.user_security_logs WHERE user_uuid = $1",
    )
    .bind(user)
    .fetch_optional(pool)
    .await
    .expect("select password_updated_at")
    .flatten()
}

/// `user_security_logs` is keyed by `user_uuid`, so a duplicate row from a
/// repeated write would show up as a count above one.
async fn security_log_count(pool: &PgPool, user: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM flora_core.user_security_logs WHERE user_uuid = $1")
        .bind(user)
        .fetch_one(pool)
        .await
        .expect("count security log rows")
}

async fn cleanup_account(pool: &PgPool, user: Uuid) {
    for statement in [
        "DELETE FROM flora_core.user_security_logs WHERE user_uuid = $1",
        "DELETE FROM flora_core.password_reset_grants WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_accounts WHERE user_uuid = $1",
    ] {
        sqlx::query(statement)
            .bind(user)
            .execute(pool)
            .await
            .expect("cleanup account rows");
    }
}

/// `PasswordResetService::complete` never touches verification; the port exists
/// only to build the service.
struct NoVerification;

impl VerificationChallengePort for NoVerification {
    fn begin(
        &self,
        _kind: i32,
        _target: &str,
        _subject_user_uuid: Option<Uuid>,
    ) -> BoxFuture<'_, Result<ChallengeBeginResult, String>> {
        Box::pin(async { Err("verification is not used in recovery completion tests".into()) })
    }

    fn validate(
        &self,
        _token: Uuid,
        _code_plain: &str,
    ) -> BoxFuture<'_, Result<ChallengeValidateResult, String>> {
        Box::pin(async { Err("verification is not used in recovery completion tests".into()) })
    }

    fn cancel(&self, _token: Uuid) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

fn service(pool: PgPool) -> PasswordResetService {
    PasswordResetService::new(
        Arc::new(AuthRepo::new(pool)),
        Arc::new(NoVerification),
        None,
    )
}

#[tokio::test]
async fn a_completed_grant_becomes_a_recovery_session_for_its_user_only() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let user = Uuid::now_v7();
    let other = Uuid::now_v7();
    cleanup(&pool, user).await;
    cleanup(&pool, other).await;

    // Postgres keeps microseconds; pin the test clock to a whole microsecond so
    // the round-trip equality below compares the same instant.
    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");
    let token = Uuid::now_v7();
    repo.insert_password_reset_grant(token, user, now + Duration::minutes(10), now)
        .await
        .expect("insert grant");
    assert_eq!(purpose(&pool, token).await, "password_reset");

    // Before completion the token is not a recovery session.
    assert_eq!(
        repo.get_account_recovery_session(token, user)
            .await
            .expect("lookup before completion"),
        None
    );

    let recovery_expires = now + Duration::minutes(15);
    assert_eq!(
        repo.promote_password_reset_grant_to_recovery_session(token, recovery_expires, now)
            .await
            .expect("promote"),
        Some(user)
    );
    assert_eq!(purpose(&pool, token).await, "account_recovery");

    let stored = repo
        .get_account_recovery_session(token, user)
        .await
        .expect("lookup")
        .expect("promoted session");
    assert_eq!(stored, recovery_expires);
    assert_eq!(
        classify_account_recovery_session((user, stored), now),
        Ok(VerifiedAccountRecoverySession { user_uuid: user })
    );

    // The token is bound to its account: another user never resolves it.
    assert_eq!(
        repo.get_account_recovery_session(token, other)
            .await
            .expect("foreign lookup"),
        None
    );

    // Promotion is one-shot: the token is no longer a password-reset grant.
    assert_eq!(
        repo.promote_password_reset_grant_to_recovery_session(
            token,
            now + Duration::minutes(15),
            now
        )
        .await
        .expect("second promote"),
        None
    );

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn an_expired_grant_never_promotes_and_a_past_window_is_expired() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let user = Uuid::now_v7();
    cleanup(&pool, user).await;

    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");

    // A grant whose password-reset window already closed cannot be promoted.
    let expired = Uuid::now_v7();
    repo.insert_password_reset_grant(
        expired,
        user,
        now - Duration::seconds(1),
        now - Duration::minutes(5),
    )
    .await
    .expect("insert expired grant");
    assert_eq!(
        repo.promote_password_reset_grant_to_recovery_session(
            expired,
            now + Duration::minutes(15),
            now
        )
        .await
        .expect("promote expired"),
        None
    );
    assert_eq!(
        repo.get_account_recovery_session(expired, user)
            .await
            .expect("lookup expired"),
        None
    );

    // An unknown token resolves nothing.
    assert_eq!(
        repo.get_account_recovery_session(Uuid::now_v7(), user)
            .await
            .expect("lookup unknown"),
        None
    );

    // A promoted session whose recovery window is already past reads as expired.
    let past = Uuid::now_v7();
    repo.insert_password_reset_grant(past, user, now + Duration::minutes(10), now)
        .await
        .expect("insert grant");
    assert_eq!(
        repo.promote_password_reset_grant_to_recovery_session(
            past,
            now - Duration::seconds(1),
            now
        )
        .await
        .expect("promote past window"),
        Some(user)
    );
    let stored = repo
        .get_account_recovery_session(past, user)
        .await
        .expect("lookup past")
        .expect("stored row");
    assert_eq!(
        classify_account_recovery_session((user, stored), now),
        Err(AccountRecoverySessionError::Expired)
    );

    cleanup(&pool, user).await;
}

#[tokio::test]
async fn complete_changes_password_and_promotes_the_grant() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let service = service(pool.clone());
    let user = insert_account(&pool, OLD_STORED_HASH).await;

    // Pin the test clock to a whole microsecond (Postgres keeps microseconds)
    // for the grant round-trip; the service reads its own clock.
    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");
    let token = Uuid::now_v7();
    repo.insert_password_reset_grant(token, user, now + Duration::minutes(10), now)
        .await
        .expect("insert grant");

    let response = service
        .complete(token, NEW_PASSWORD, None)
        .await
        .expect("complete password reset");
    assert!(response.ok);

    let stored = repo
        .get_password_hash(user)
        .await
        .expect("read password hash")
        .expect("account row");
    assert_ne!(stored, OLD_STORED_HASH);
    assert!(verify_password(NEW_PASSWORD, &stored));
    assert!(!verify_password("wrong-recovery-password", &stored));

    assert_eq!(purpose(&pool, token).await, "account_recovery");
    let recovery_expires = repo
        .get_account_recovery_session(token, user)
        .await
        .expect("recovery session lookup")
        .expect("promoted grant");
    // The service owns its clock: bound the 15-minute TTL instead of pinning it.
    assert!(recovery_expires > now + Duration::minutes(14));
    assert!(recovery_expires < now + Duration::minutes(16));
    assert_eq!(
        classify_account_recovery_session((user, recovery_expires), now),
        Ok(VerifiedAccountRecoverySession { user_uuid: user })
    );

    let updated_at = password_updated_at(&pool, user).await;
    assert!(
        updated_at.is_some_and(|value| value >= now),
        "security log password_updated_at must be written"
    );

    cleanup_account(&pool, user).await;
}

#[tokio::test]
async fn a_failed_password_write_rolls_the_grant_promotion_back() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let service = service(pool.clone());
    let ghost = Uuid::now_v7();
    cleanup(&pool, ghost).await;

    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");
    let token = Uuid::now_v7();
    let original_expires = now + Duration::minutes(10);
    repo.insert_password_reset_grant(token, ghost, original_expires, now)
        .await
        .expect("insert grant");

    // No `user_accounts` row: the password update touches 0 rows and must roll
    // the grant promotion back instead of burning the one-shot token.
    match service.complete(token, NEW_PASSWORD, None).await {
        Err(PasswordResetCompleteError::Internal(message)) => {
            assert!(!message.is_empty(), "internal error keeps its message");
        }
        other => panic!("expected Internal, got {other:?}"),
    }

    assert_eq!(purpose(&pool, token).await, "password_reset");
    assert_eq!(expires_at(&pool, token).await, original_expires);
    assert_eq!(
        repo.get_account_recovery_session(token, ghost)
            .await
            .expect("recovery session lookup"),
        None
    );
    assert_eq!(
        repo.get_password_hash(ghost)
            .await
            .expect("password lookup"),
        None
    );

    cleanup(&pool, ghost).await;
}

#[tokio::test]
async fn an_unknown_completion_token_is_unauthorized_and_changes_nothing() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let service = service(pool.clone());
    let control_user = Uuid::now_v7();
    cleanup(&pool, control_user).await;

    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");
    let control_token = Uuid::now_v7();
    let control_expires = now + Duration::minutes(10);
    repo.insert_password_reset_grant(control_token, control_user, control_expires, now)
        .await
        .expect("insert control grant");

    let unknown = Uuid::now_v7();
    match service.complete(unknown, NEW_PASSWORD, None).await {
        Err(PasswordResetCompleteError::Unauthorized { code, .. }) => {
            assert_eq!(code, "auth.password_reset.invalid_token");
        }
        other => panic!("expected Unauthorized, got {other:?}"),
    }

    // Known grants keep their purpose and window; the unknown token stored nothing.
    assert_eq!(purpose(&pool, control_token).await, "password_reset");
    assert_eq!(expires_at(&pool, control_token).await, control_expires);
    let unknown_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.password_reset_grants WHERE completion_token = $1",
    )
    .bind(unknown)
    .fetch_one(&pool)
    .await
    .expect("count unknown grant");
    assert_eq!(unknown_rows, 0);

    cleanup(&pool, control_user).await;
}

#[tokio::test]
async fn update_password_hash_writes_the_account_and_the_security_log_together() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let user = insert_account(&pool, OLD_STORED_HASH).await;
    assert_eq!(
        security_log_count(&pool, user).await,
        0,
        "insert_account seeds no security log row"
    );

    // Postgres keeps microseconds: pin the clock so the stored marker can be
    // compared exactly.
    let first_now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");
    let first_hash = "atomic-password-hash-first";
    repo.update_password_hash(user, first_hash, first_now)
        .await
        .expect("first password change");

    assert_eq!(
        repo.get_password_hash(user)
            .await
            .expect("read password hash"),
        Some(first_hash.to_string())
    );
    assert_eq!(security_log_count(&pool, user).await, 1);
    assert_eq!(
        password_updated_at(&pool, user).await,
        Some(first_now),
        "security log must record the first change instant"
    );

    let second_now = first_now + Duration::minutes(5);
    let second_hash = "atomic-password-hash-second";
    repo.update_password_hash(user, second_hash, second_now)
        .await
        .expect("second password change");

    assert_eq!(
        repo.get_password_hash(user)
            .await
            .expect("read password hash"),
        Some(second_hash.to_string())
    );
    assert_eq!(
        security_log_count(&pool, user).await,
        1,
        "a repeated change updates the existing row instead of inserting a duplicate"
    );
    assert_eq!(
        password_updated_at(&pool, user).await,
        Some(second_now),
        "security log must record the later change instant"
    );

    cleanup_account(&pool, user).await;
}

#[tokio::test]
async fn a_missing_account_rolls_the_security_log_write_back() {
    if !enabled() {
        eprintln!("skip: set FLORA_AUTH_RECOVERY_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let ghost = Uuid::now_v7();
    cleanup_account(&pool, ghost).await;

    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .expect("truncate clock");
    // No `user_accounts` row: the account update touches 0 rows and the whole
    // transaction rolls back before the security-log write can run.
    match repo
        .update_password_hash(ghost, "orphan-password-hash", now)
        .await
    {
        Err(sqlx::Error::RowNotFound) => {}
        other => panic!("expected RowNotFound, got {other:?}"),
    }

    assert_eq!(
        security_log_count(&pool, ghost).await,
        0,
        "a failed account update must not leave a security-log row"
    );
    assert_eq!(
        repo.get_password_hash(ghost)
            .await
            .expect("password lookup"),
        None,
        "the ghost account was never created"
    );

    cleanup_account(&pool, ghost).await;
}
