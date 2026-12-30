//! PostgreSQL integration for `InboxRepo::insert_broadcast_batch`.
//!
//! ```powershell
//! $env:FLORA_NOTIFICATIONS_BATCH_PG = "1"
//! cargo test -p flora-notifications --test inbox_broadcast_batch_pg -- --nocapture --test-threads=1
//! ```
//! Without `FLORA_NOTIFICATIONS_BATCH_PG=1`, the test is a no-op (skip).

use std::path::PathBuf;

use flora_notifications::infrastructure::InboxRepo;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::OffsetDateTime;
use uuid::Uuid;

fn enabled() -> bool {
    std::env::var("FLORA_NOTIFICATIONS_BATCH_PG")
        .ok()
        .as_deref()
        == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_NOTIFICATIONS_BATCH_PG_URL") {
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

#[derive(sqlx::FromRow)]
struct BroadcastRow {
    notification_uuid: Uuid,
    recipient_user_uuid: Uuid,
    #[sqlx(rename = "type")]
    notification_type: String,
    category: String,
    text: String,
    target_platform: Option<String>,
    is_read: bool,
    actor_user_uuid: Option<Uuid>,
}

#[tokio::test]
async fn batch_insert_writes_each_recipient_row() {
    if !enabled() {
        eprintln!("skip: set FLORA_NOTIFICATIONS_BATCH_PG=1");
        return;
    }

    let pool = connect().await;
    let repo = InboxRepo::new(pool.clone());
    let recipients = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
    let ids = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
    let created_at = OffsetDateTime::now_utc();

    repo.insert_broadcast_batch(
        &ids,
        &recipients,
        "developer",
        "developer",
        "batch body",
        Some("android"),
        created_at,
    )
    .await
    .expect("batch insert with platform");

    let plain_recipient = Uuid::now_v7();
    let plain_id = Uuid::now_v7();
    repo.insert_broadcast_batch(
        &[plain_id],
        &[plain_recipient],
        "developer",
        "developer",
        "plain body",
        None,
        created_at,
    )
    .await
    .expect("batch insert without platform");

    let all_recipients = [recipients[0], recipients[1], recipients[2], plain_recipient];
    let rows: Vec<BroadcastRow> = sqlx::query_as(
        r#"
        SELECT notification_uuid, recipient_user_uuid, type, category, text,
               target_platform, is_read, actor_user_uuid
        FROM flora_core.user_notifications
        WHERE recipient_user_uuid = ANY($1)
        "#,
    )
    .bind(&all_recipients[..])
    .fetch_all(&pool)
    .await
    .expect("read back broadcast rows");

    assert_eq!(rows.len(), 4);
    for (index, recipient) in recipients.iter().enumerate() {
        let row = rows
            .iter()
            .find(|row| row.recipient_user_uuid == *recipient)
            .expect("row per batch recipient");
        assert_eq!(
            row.notification_uuid, ids[index],
            "uuid paired with its recipient"
        );
        assert_eq!(row.notification_type, "developer");
        assert_eq!(row.category, "developer");
        assert_eq!(row.text, "batch body");
        assert_eq!(row.target_platform.as_deref(), Some("android"));
        assert!(!row.is_read, "broadcast rows start unread");
        assert!(
            row.actor_user_uuid.is_none(),
            "broadcast rows have no actor"
        );
    }
    let plain = rows
        .iter()
        .find(|row| row.recipient_user_uuid == plain_recipient)
        .expect("plain row");
    assert_eq!(plain.notification_uuid, plain_id);
    assert_eq!(
        plain.target_platform, None,
        "no platform for audience-less broadcast"
    );

    let mismatch = repo
        .insert_broadcast_batch(
            &ids[..1],
            &recipients,
            "developer",
            "developer",
            "x",
            None,
            created_at,
        )
        .await;
    assert!(mismatch.is_err(), "mismatched array lengths are rejected");

    sqlx::query("DELETE FROM flora_core.user_notifications WHERE recipient_user_uuid = ANY($1)")
        .bind(&all_recipients[..])
        .execute(&pool)
        .await
        .expect("cleanup broadcast rows");
}
