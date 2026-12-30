//! PostgreSQL integration for SQL-aggregated `peer_rows` / `peer_user_uuids`.
//!
//! ```powershell
//! $env:FLORA_MESSAGING_PEER_PG = "1"
//! cargo test -p flora-messaging --test peer_rows_pg -- --nocapture --test-threads=1
//! ```
//! Without `FLORA_MESSAGING_PEER_PG=1`, the test is a no-op (skip).

use std::collections::HashSet;
use std::path::PathBuf;

use flora_messaging::infrastructure::MessagingRepo;
use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn enabled() -> bool {
    std::env::var("FLORA_MESSAGING_PEER_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_MESSAGING_PEER_PG_URL") {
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
        .max_connections(3)
        .connect_with(options)
        .await
        .expect("pg")
}

#[allow(clippy::too_many_arguments)]
async fn insert_message(
    pool: &PgPool,
    message_uuid: Uuid,
    sender: Uuid,
    receiver: Uuid,
    content: &str,
    enc_for_receiver: &str,
    enc_for_sender: &str,
    created_at: OffsetDateTime,
    is_read: bool,
) {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_messages
            (message_uuid, sender_user_uuid, receiver_user_uuid, content,
             encrypted_for_receiver, encrypted_for_sender, created_at, is_read)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(message_uuid)
    .bind(sender)
    .bind(receiver)
    .bind(content)
    .bind(enc_for_receiver)
    .bind(enc_for_sender)
    .bind(created_at)
    .bind(is_read)
    .execute(pool)
    .await
    .expect("insert message");
}

#[tokio::test]
async fn peer_rows_aggregate_last_message_and_unread_counts() {
    if !enabled() {
        eprintln!("skip: set FLORA_MESSAGING_PEER_PG=1");
        return;
    }

    let pool = connect().await;
    let repo = MessagingRepo::new(pool.clone());
    let me = Uuid::now_v7();
    let alice = Uuid::now_v7();
    let bob = Uuid::now_v7();
    let carol = Uuid::now_v7();
    let base = OffsetDateTime::now_utc();
    let at = |ms: i64| base + Duration::milliseconds(ms);

    insert_message(
        &pool,
        Uuid::now_v7(),
        alice,
        me,
        "a1",
        "enc-a1-r",
        "enc-a1-s",
        at(1),
        false,
    )
    .await;
    insert_message(
        &pool,
        Uuid::now_v7(),
        me,
        alice,
        "a2",
        "enc-a2-r",
        "enc-a2-s",
        at(2),
        false,
    )
    .await;
    insert_message(
        &pool,
        Uuid::now_v7(),
        alice,
        me,
        "a3",
        "enc-a3-r",
        "enc-a3-s",
        at(3),
        false,
    )
    .await;
    insert_message(
        &pool,
        Uuid::now_v7(),
        bob,
        me,
        "b1",
        "enc-b1-r",
        "enc-b1-s",
        at(4),
        true,
    )
    .await;
    insert_message(
        &pool,
        Uuid::now_v7(),
        me,
        bob,
        "b2",
        "enc-b2-r",
        "enc-b2-s",
        at(5),
        false,
    )
    .await;
    insert_message(
        &pool,
        Uuid::now_v7(),
        carol,
        me,
        "c1",
        "enc-c1-r",
        "enc-c1-s",
        at(6),
        false,
    )
    .await;

    let peers = repo.peer_rows(me).await.expect("peer rows");
    let order: Vec<Uuid> = peers.iter().map(|p| p.other_user_uuid).collect();
    assert_eq!(order, vec![carol, bob, alice], "newest last message first");

    let carol_row = &peers[0];
    assert_eq!(carol_row.last_content.as_deref(), Some("c1"));
    assert_eq!(carol_row.last_encrypted_for_me.as_deref(), Some("enc-c1-r"));
    assert!(!carol_row.last_is_from_me);
    assert!(!carol_row.last_is_read);
    assert_eq!(carol_row.unread_count, 1);

    let bob_row = &peers[1];
    assert_eq!(bob_row.last_content.as_deref(), Some("b2"));
    assert_eq!(bob_row.last_encrypted_for_me.as_deref(), Some("enc-b2-s"));
    assert!(bob_row.last_is_from_me);
    assert!(!bob_row.last_is_read);
    assert_eq!(
        bob_row.unread_count, 0,
        "my outgoing message is not unread for me"
    );

    let alice_row = &peers[2];
    assert_eq!(alice_row.last_content.as_deref(), Some("a3"));
    assert_eq!(alice_row.last_encrypted_for_me.as_deref(), Some("enc-a3-r"));
    assert!(!alice_row.last_is_from_me);
    assert!(!alice_row.last_is_read);
    assert_eq!(alice_row.unread_count, 2, "a1 and a3 are unread");

    let partners: HashSet<Uuid> = repo
        .peer_user_uuids(me)
        .await
        .expect("peer uuids")
        .into_iter()
        .collect();
    assert_eq!(partners, HashSet::from([alice, bob, carol]));

    sqlx::query(
        "DELETE FROM flora_core.user_messages WHERE sender_user_uuid = ANY($1) OR receiver_user_uuid = ANY($1)",
    )
    .bind(&[me, alice, bob, carol][..])
    .execute(&pool)
    .await
    .expect("cleanup messages");
}
