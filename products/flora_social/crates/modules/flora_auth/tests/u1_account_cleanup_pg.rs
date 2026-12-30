//! PostgreSQL integration for U1: account deletion must tear down Auth-owned
//! state, and an unverified phone must not act as a login identifier.
//!
//! Env-gated: requires a live `flora_core` with the `flora_auth` migrations
//! applied (`user_devices`, `auth_refresh_replays`).
//!
//! Run (Git Bash):
//! ```sh
//! FLORA_U1_PG=1 cargo test -p flora-auth --test u1_account_cleanup_pg -- --nocapture --test-threads=1
//! ```
//! Without `FLORA_U1_PG=1` every test returns as a no-op.

use std::path::PathBuf;

use flora_auth::infrastructure::repo::AuthRepo;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

const STORED_HASH: &str = "8OHSw7Sllod4aVpLPC0eD0W2OWZGOzFd9mmPwRicJvM8XHz2Y/DIKgTVA6aqL/Hc";

fn enabled() -> bool {
    std::env::var("FLORA_U1_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_U1_PG_URL") {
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
    for statement in [
        "DELETE FROM flora_core.auth_refresh_replays WHERE session_id IN (SELECT session_id FROM flora_core.user_sessions WHERE user_uuid = $1)",
        "DELETE FROM flora_core.user_sessions WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_devices WHERE user_uuid = $1",
        "DELETE FROM flora_core.user_security_logs WHERE user_uuid = $1",
        "DELETE FROM flora_core.pending_password_resets WHERE user_uuid = $1",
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

async fn count(pool: &PgPool, table: &str, user: Uuid) -> i64 {
    let sql = match table {
        "user_accounts" => "SELECT count(*) FROM flora_core.user_accounts WHERE user_uuid = $1",
        "user_sessions" => "SELECT count(*) FROM flora_core.user_sessions WHERE user_uuid = $1",
        "user_devices" => "SELECT count(*) FROM flora_core.user_devices WHERE user_uuid = $1",
        "user_security_logs" => {
            "SELECT count(*) FROM flora_core.user_security_logs WHERE user_uuid = $1"
        }
        "pending_password_resets" => {
            "SELECT count(*) FROM flora_core.pending_password_resets WHERE user_uuid = $1"
        }
        "password_reset_grants" => {
            "SELECT count(*) FROM flora_core.password_reset_grants WHERE user_uuid = $1"
        }
        other => panic!("unexpected table {other}"),
    };
    sqlx::query_scalar(sql)
        .bind(user)
        .fetch_one(pool)
        .await
        .expect("count rows")
}

async fn insert_account(pool: &PgPool) -> (Uuid, String, String) {
    let user_uuid = Uuid::now_v7();
    let email = format!("u1-{user_uuid}@cleanup.test");
    let phone = format!("79{:09}", user_uuid.as_u128() % 1_000_000_000);
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_accounts (
            user_uuid, username, updated_at, password_hash, email, phone,
            phone_verified, status, two_factor_enabled, two_factor_secret
        ) VALUES ($1,$2,now(),$3,$4,$5,false,0,false,NULL)
        "#,
    )
    .bind(user_uuid)
    .bind(format!("u1-pg-{user_uuid}"))
    .bind(STORED_HASH)
    .bind(&email)
    .bind(&phone)
    .execute(pool)
    .await
    .expect("insert account");
    sqlx::query(
        "INSERT INTO flora_core.user_security_logs (user_uuid, created_at, updated_at) VALUES ($1, now(), now())",
    )
    .bind(user_uuid)
    .execute(pool)
    .await
    .expect("insert security log");
    (user_uuid, email, phone)
}

#[tokio::test]
async fn deleting_an_account_removes_sessions_and_auth_state() {
    if !enabled() {
        eprintln!("skip: set FLORA_U1_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let (user_uuid, _email, _phone) = insert_account(&pool).await;
    let now = OffsetDateTime::now_utc();
    let session_id = Uuid::now_v7();
    let jwt_id = format!("u1-jti-{}", Uuid::now_v7().simple());

    sqlx::query(
        r#"
        INSERT INTO flora_core.user_sessions (
            session_id, user_uuid, agent_hash, ip_address, created_at, expires_at,
            last_activity, jwt_id, refresh_token, rotation_id, status, csrf_token, hmac_key
        ) VALUES ($1,$2,'agent','127.0.0.1',$3,$4,$3,$5,'sha256:refresh',0,0,'csrf','hmac')
        "#,
    )
    .bind(session_id)
    .bind(user_uuid)
    .bind(now)
    .bind(now + Duration::hours(1))
    .bind(&jwt_id)
    .execute(&pool)
    .await
    .expect("insert session");

    sqlx::query(
        r#"
        INSERT INTO flora_core.auth_refresh_replays (
            session_id, spent_hash, replacement_hash, replacement_rotation_id,
            refresh_expires_at, valid_until, key_id, nonce, ciphertext, version,
            created_at, updated_at
        ) VALUES ($1,'spent','replacement',1,$2,$2,'k1','\\x00'::bytea,'\\x00'::bytea,1,$3,$3)
        "#,
    )
    .bind(session_id)
    .bind(now + Duration::hours(1))
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert replay");

    sqlx::query(
        r#"
        INSERT INTO flora_core.user_devices (
            user_uuid, device_uuid, device_name, first_seen_at, last_seen_at
        ) VALUES ($1,$2,'probe device',$3,$3)
        "#,
    )
    .bind(user_uuid)
    .bind(Uuid::now_v7())
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert device");

    sqlx::query(
        "INSERT INTO flora_core.pending_password_resets (reset_token, user_uuid, email, expires_at, created_at) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(Uuid::now_v7())
    .bind(user_uuid)
    .bind(format!("{user_uuid}@cleanup.test"))
    .bind(now + Duration::minutes(15))
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert pending reset");

    sqlx::query(
        "INSERT INTO flora_core.password_reset_grants (completion_token, user_uuid, expires_at, created_at) VALUES ($1,$2,$3,$4)",
    )
    .bind(Uuid::now_v7())
    .bind(user_uuid)
    .bind(now + Duration::minutes(10))
    .bind(now)
    .execute(&pool)
    .await
    .expect("insert reset grant");

    let deleted = repo
        .delete_user_account(user_uuid)
        .await
        .expect("delete account");
    assert_eq!(deleted, 1);
    assert_eq!(count(&pool, "user_accounts", user_uuid).await, 0);
    assert_eq!(count(&pool, "user_sessions", user_uuid).await, 0);
    assert_eq!(count(&pool, "user_devices", user_uuid).await, 0);
    assert_eq!(count(&pool, "user_security_logs", user_uuid).await, 0);
    assert_eq!(count(&pool, "pending_password_resets", user_uuid).await, 0);
    assert_eq!(count(&pool, "password_reset_grants", user_uuid).await, 0);
    assert_eq!(
        repo.find_active_session_id_by_jwt(user_uuid, &jwt_id, now)
            .await
            .expect("session lookup"),
        None
    );
    assert!(
        !repo
            .is_active_session(user_uuid, &jwt_id, now)
            .await
            .expect("active session")
    );
    let replays: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM flora_core.auth_refresh_replays WHERE session_id = $1",
    )
    .bind(session_id)
    .fetch_one(&pool)
    .await
    .expect("count replays");
    assert_eq!(replays, 0);

    assert_eq!(
        repo.delete_user_account(user_uuid)
            .await
            .expect("second delete"),
        0
    );
    cleanup(&pool, user_uuid).await;
}

#[tokio::test]
async fn unverified_phone_is_not_a_login_identifier() {
    if !enabled() {
        eprintln!("skip: set FLORA_U1_PG=1");
        return;
    }
    let pool = connect().await;
    let repo = AuthRepo::new(pool.clone());
    let (user_uuid, email, phone) = insert_account(&pool).await;

    assert!(
        repo.find_active_account_by_identifier(&phone)
            .await
            .expect("phone lookup")
            .is_none(),
        "unverified phone must not resolve an account"
    );
    assert!(
        repo.find_active_account_by_identifier(&email)
            .await
            .expect("email lookup")
            .is_some(),
        "email still resolves the account"
    );

    sqlx::query("UPDATE flora_core.user_accounts SET phone_verified = true WHERE user_uuid = $1")
        .bind(user_uuid)
        .execute(&pool)
        .await
        .expect("verify phone");
    assert!(
        repo.find_active_account_by_identifier(&phone)
            .await
            .expect("verified phone lookup")
            .is_some(),
        "verified phone resolves the account"
    );

    cleanup(&pool, user_uuid).await;
}
