//! PostgreSQL integration for the batched `OnlineStatusAccess::can_see_online_many`.
//!
//! ```powershell
//! $env:FLORA_USERS_ONLINE_PG = "1"
//! cargo test -p flora-users --test online_access_batch_pg -- --nocapture --test-threads=1
//! ```
//! Without `FLORA_USERS_ONLINE_PG=1`, the test is a no-op (skip).

use std::path::PathBuf;

use flora_shared::config::FloraConfig;
use flora_shared::npgsql::NpgsqlConnectionString;
use flora_users::infrastructure::online_access::SqlOnlineStatusAccess;
use flora_users_contracts::OnlineStatusAccess;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::OffsetDateTime;
use uuid::Uuid;

fn enabled() -> bool {
    std::env::var("FLORA_USERS_ONLINE_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_USERS_ONLINE_PG_URL") {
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

async fn set_privacy(pool: &PgPool, user_uuid: Uuid, online_friends: i32, online_strangers: i32) {
    sqlx::query(
        r#"
        INSERT INTO flora_core.user_privacy_settings (
            user_uuid, friends_visibility, subscriptions_visibility, posts_visibility,
            likes_visibility, reposts_visibility, messages_from, comments_from,
            online_friends, online_strangers, updated_at
        ) VALUES ($1, 0, 0, 0, 0, 0, 0, 0, $2, $3, $4)
        ON CONFLICT (user_uuid) DO UPDATE SET
            online_friends = EXCLUDED.online_friends,
            online_strangers = EXCLUDED.online_strangers,
            updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(user_uuid)
    .bind(online_friends)
    .bind(online_strangers)
    .bind(OffsetDateTime::now_utc())
    .execute(pool)
    .await
    .expect("set privacy");
}

async fn follow(pool: &PgPool, follower: Uuid, following: Uuid) {
    sqlx::query(
        "INSERT INTO flora_core.user_followers (follower_user_uuid, following_user_uuid) VALUES ($1, $2)",
    )
    .bind(follower)
    .bind(following)
    .execute(pool)
    .await
    .expect("follow");
}

async fn cleanup(pool: &PgPool, users: &[Uuid]) {
    for sql in [
        "DELETE FROM flora_core.user_followers WHERE follower_user_uuid = ANY($1) OR following_user_uuid = ANY($1)",
        "DELETE FROM flora_core.user_privacy_settings WHERE user_uuid = ANY($1)",
        "DELETE FROM flora_core.user_blocks WHERE owner_user_uuid = ANY($1) OR blocked_user_uuid = ANY($1)",
    ] {
        sqlx::query(sql)
            .bind(users)
            .execute(pool)
            .await
            .expect("cleanup online access rows");
    }
}

#[tokio::test]
async fn batch_visibility_matches_single_lookups() {
    if !enabled() {
        eprintln!("skip: set FLORA_USERS_ONLINE_PG=1");
        return;
    }

    let pool = connect().await;
    let viewer = Uuid::now_v7();
    let friend = Uuid::now_v7();
    let stranger = Uuid::now_v7();
    let visible_stranger = Uuid::now_v7();
    let blocker = Uuid::now_v7();
    let hidden_friend = Uuid::now_v7();
    let nil = Uuid::nil();
    let users = [
        viewer,
        friend,
        stranger,
        visible_stranger,
        blocker,
        hidden_friend,
    ];

    // friend: friends see online, strangers don't (explicit row).
    set_privacy(&pool, friend, 0, 1).await;
    follow(&pool, viewer, friend).await;
    follow(&pool, friend, viewer).await;
    // stranger: no privacy row at all → defaults (friends visible, strangers hidden).
    // visible_stranger: strangers see online.
    set_privacy(&pool, visible_stranger, 1, 0).await;
    // blocker: would be visible to everyone, but blocks the viewer → hidden.
    set_privacy(&pool, blocker, 0, 0).await;
    sqlx::query(
        "INSERT INTO flora_core.user_blocks (owner_user_uuid, blocked_user_uuid, created_at) VALUES ($1, $2, $3)",
    )
    .bind(blocker)
    .bind(viewer)
    .bind(OffsetDateTime::now_utc())
    .execute(&pool)
    .await
    .expect("block");
    // hidden_friend: friend with friends-visibility hidden, stranger-visible.
    set_privacy(&pool, hidden_friend, 1, 0).await;
    follow(&pool, viewer, hidden_friend).await;
    follow(&pool, hidden_friend, viewer).await;

    let access = SqlOnlineStatusAccess::new(pool.clone());
    let subjects = [
        viewer,
        friend,
        stranger,
        visible_stranger,
        blocker,
        hidden_friend,
        nil,
    ];
    let batch = access
        .can_see_online_many(viewer, &subjects)
        .await
        .expect("batch visibility");

    assert_eq!(batch.get(&viewer), Some(&true), "viewer sees own status");
    assert_eq!(batch.get(&friend), Some(&true), "friend visible");
    assert_eq!(
        batch.get(&stranger),
        Some(&false),
        "stranger hidden by default"
    );
    assert_eq!(
        batch.get(&visible_stranger),
        Some(&true),
        "stranger with visible policy"
    );
    assert_eq!(batch.get(&blocker), Some(&false), "blocked subject hidden");
    assert_eq!(
        batch.get(&hidden_friend),
        Some(&false),
        "friend hidden when friends visibility off"
    );

    // Batch and single lookups must agree for every subject.
    for subject in subjects {
        let single = access
            .can_see_online(viewer, subject)
            .await
            .expect("single visibility");
        let batched = batch.get(&subject).copied().unwrap_or(false);
        assert_eq!(batched, single, "batch vs single mismatch for {subject}");
    }

    // Reverse batch (one subject → many viewers) must match single lookups too.
    for subject in [friend, visible_stranger, blocker] {
        let audience = [viewer, stranger, visible_stranger, blocker, nil];
        let reverse = access
            .can_see_online_for_viewers(subject, &audience)
            .await
            .expect("reverse batch visibility");
        for viewer_id in audience {
            let single = access
                .can_see_online(viewer_id, subject)
                .await
                .expect("single visibility");
            let batched = reverse.get(&viewer_id).copied().unwrap_or(false);
            assert_eq!(
                batched, single,
                "reverse batch mismatch for {viewer_id} -> {subject}"
            );
        }
    }

    cleanup(&pool, &users).await;
}
