//! PostgreSQL integration for SQL-paginated comment listing (roots page, direct replies, reply counts).
//!
//! ```powershell
//! $env:FLORA_CONTENT_COMMENTS_PG = "1"
//! cargo test -p flora-content --test comments_page_pg -- --nocapture --test-threads=1
//! ```
//! Without `FLORA_CONTENT_COMMENTS_PG=1`, the test is a no-op (skip).

use std::path::PathBuf;

use flora_content::infrastructure::repo::ContentRepo;
use flora_shared::config::FloraConfig;
use flora_shared::flora_uuid::new_uuid;
use flora_shared::npgsql::NpgsqlConnectionString;
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

fn enabled() -> bool {
    std::env::var("FLORA_CONTENT_COMMENTS_PG").ok().as_deref() == Some("1")
}

async fn connect() -> PgPool {
    let raw = if let Ok(url) = std::env::var("FLORA_CONTENT_COMMENTS_PG_URL") {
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

#[tokio::test]
async fn roots_page_replies_and_counts_match_thread_shape() {
    if !enabled() {
        eprintln!("skip: set FLORA_CONTENT_COMMENTS_PG=1");
        return;
    }

    let pool = connect().await;
    let author: Uuid = sqlx::query_scalar(
        r#"
        SELECT author_user_uuid
        FROM flora_core.user_posts
        LIMIT 1
        "#,
    )
    .fetch_optional(&pool)
    .await
    .expect("author query")
    .expect("need at least one user_posts row for author uuid");

    let repo = ContentRepo::new(pool.clone());
    let post_uuid = new_uuid();
    repo.insert_post(
        post_uuid,
        author,
        "comments page test post",
        None,
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("insert post");

    let base = OffsetDateTime::now_utc();
    let at = |ms: i64| base + Duration::milliseconds(ms);

    let root1 = new_uuid();
    let root2 = new_uuid();
    let root3 = new_uuid();
    let reply1 = new_uuid();
    let reply2 = new_uuid();
    let reply3 = new_uuid();
    let grandchild = new_uuid();

    for (comment, parent, ms) in [
        (root1, None, 1),
        (root2, None, 2),
        (root3, None, 3),
        (reply1, Some(root1), 4),
        (reply2, Some(root1), 5),
        (reply3, Some(root2), 6),
        (grandchild, Some(reply1), 7),
    ] {
        repo.insert_comment(comment, post_uuid, author, "text", parent, at(ms))
            .await
            .expect("insert comment");
    }

    let page = repo
        .comment_roots_page(post_uuid, 0, 2)
        .await
        .expect("roots page 0..2");
    let ids: Vec<Uuid> = page.iter().map(|c| c.comment_uuid).collect();
    assert_eq!(ids, vec![root1, root2]);

    let page = repo
        .comment_roots_page(post_uuid, 2, 2)
        .await
        .expect("roots page 2..4");
    let ids: Vec<Uuid> = page.iter().map(|c| c.comment_uuid).collect();
    assert_eq!(ids, vec![root3], "offset skips roots in created_at order");

    let replies = repo
        .comment_replies_by_parents(post_uuid, &[root1, root2], 50)
        .await
        .expect("direct replies");
    let ids: Vec<Uuid> = replies.iter().map(|c| c.comment_uuid).collect();
    assert_eq!(ids, vec![reply1, reply2, reply3]);

    let counts = repo
        .comment_reply_counts(post_uuid, &[root1, root2, root3])
        .await
        .expect("reply counts");
    assert_eq!(counts.get(&root1), Some(&2));
    assert_eq!(counts.get(&root2), Some(&1));
    assert_eq!(counts.get(&root3), None, "root without replies has no row");

    let nested = repo
        .comment_replies_by_parents(post_uuid, &[reply1], 50)
        .await
        .expect("replies of a reply");
    let ids: Vec<Uuid> = nested.iter().map(|c| c.comment_uuid).collect();
    assert_eq!(ids, vec![grandchild]);

    let empty = repo
        .comment_roots_page(new_uuid(), 0, 10)
        .await
        .expect("empty page");
    assert!(empty.is_empty());

    sqlx::query("DELETE FROM flora_core.post_comments WHERE post_uuid = $1")
        .bind(post_uuid)
        .execute(&pool)
        .await
        .expect("cleanup comments");
    sqlx::query("DELETE FROM flora_core.user_posts WHERE post_uuid = $1")
        .bind(post_uuid)
        .execute(&pool)
        .await
        .expect("cleanup post");
}
