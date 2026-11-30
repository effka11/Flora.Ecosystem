//! PostgreSQL integration for the fresh account-recovery session store (§3.7, D41).
//!
//! Env-gated: requires a live `flora_core` with the `flora_auth` migrations applied
//! (`password_reset_grants.purpose`). Exercises the repository half of the
//! `AccountRecoverySessionVerifier` port: the one-shot grant promotion, the
//! purpose-scoped lookup and the expiry classification.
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

use flora_auth::infrastructure::recovery_session::classify_account_recovery_session;
use flora_auth::infrastructure::repo::AuthRepo;
use flora_auth_contracts::{AccountRecoverySessionError, VerifiedAccountRecoverySession};
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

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
