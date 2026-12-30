//! PostgreSQL integration for push-token ownership in `PushTokenRepo::register`.
//!
//! Without `FLORA_NOTIFICATIONS_PUSH_PG=1`, the test is a no-op (skip).

use std::path::PathBuf;

use flora_notifications::infrastructure::PushTokenRepo;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use uuid::Uuid;

fn enabled() -> bool {
    std::env::var("FLORA_NOTIFICATIONS_PUSH_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_NOTIFICATIONS_PUSH_PG_URL") {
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
        .max_connections(5)
        .connect_with(options)
        .await
        .expect("pg")
}

#[tokio::test]
async fn push_token_cannot_be_claimed_by_another_account() {
    if !enabled() {
        eprintln!("skip: set FLORA_NOTIFICATIONS_PUSH_PG=1");
        return;
    }

    let pool = connect().await;
    let repo = PushTokenRepo::new(pool.clone());
    let owner = Uuid::now_v7();
    let intruder = Uuid::now_v7();
    let token = format!("pg-test-push-{}", Uuid::now_v7());

    repo.register(owner, &token, "android", "fcm", None, None, None, None)
        .await
        .expect("owner register");

    let rejected = repo
        .register(intruder, &token, "android", "fcm", None, None, None, None)
        .await
        .expect_err("a foreign account must not claim the token");
    assert!(rejected.contains("another account"), "{rejected}");

    let owner_row: Option<Uuid> = sqlx::query_scalar(
        r#"SELECT "UserUuid" FROM flora_core.user_push_tokens WHERE "Token" = $1"#,
    )
    .bind(&token)
    .fetch_optional(&pool)
    .await
    .expect("select owner");
    assert_eq!(owner_row, Some(owner));

    repo.register(owner, &token, "ios", "apns", None, None, None, None)
        .await
        .expect("owner update");
    let (platform, stored_owner): (String, Uuid) = sqlx::query_as(
        r#"SELECT "Platform", "UserUuid" FROM flora_core.user_push_tokens WHERE "Token" = $1"#,
    )
    .bind(&token)
    .fetch_one(&pool)
    .await
    .expect("stored row");
    assert_eq!(platform, "ios");
    assert_eq!(stored_owner, owner);

    repo.unregister(intruder, &token)
        .await
        .expect("foreign unregister");
    let still_there: bool = sqlx::query_scalar(
        r#"SELECT EXISTS(SELECT 1 FROM flora_core.user_push_tokens WHERE "Token" = $1)"#,
    )
    .bind(&token)
    .fetch_one(&pool)
    .await
    .expect("exists after foreign unregister");
    assert!(still_there, "a foreign unregister must not delete the row");

    repo.unregister(owner, &token)
        .await
        .expect("owner unregister");
    let gone: bool = sqlx::query_scalar(
        r#"SELECT EXISTS(SELECT 1 FROM flora_core.user_push_tokens WHERE "Token" = $1)"#,
    )
    .bind(&token)
    .fetch_one(&pool)
    .await
    .expect("exists after owner unregister");
    assert!(!gone);
}
