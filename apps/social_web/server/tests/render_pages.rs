//! HTTP conformance for the P5-1 SSR pilot routes.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use ed25519_dalek::SigningKey;
use flora_client_api_contracts::{
    CommunityCardDto, NotificationItemDto, NotificationsPageDto, RecommendedCommunitiesDto,
};
use flora_shell::epoch_check::{
    BoxFuture, EpochCheckResponse, EpochCheckUpstream, SessionStore, ShellState, UpstreamError,
};
use flora_shell::policy::ShellPolicy;
use flora_shell::sessions::{MemorySessions, SessionTokens};
use flora_shell::upstream_context::UpstreamKeyRing;
use flora_shell::{
    CommunitiesOutcome, CommunitiesUpstream, CommunitiesUpstreamError, NotificationsOutcome,
    NotificationsUpstream, NotificationsUpstreamError,
};
use social_web_server::{PEOPLE_QUERY_MAX_CHARS, RouteFlags, app, app_with};
use tower::util::ServiceExt;

struct NoSessions;

impl SessionStore for NoSessions {
    fn access_token(&self, _session_id: &str) -> Option<String> {
        None
    }
}

struct NoUpstream;

impl EpochCheckUpstream for NoUpstream {
    fn check<'a>(
        &'a self,
        _access_token: &'a str,
        _body: &'a [u8],
    ) -> BoxFuture<'a, Result<EpochCheckResponse, UpstreamError>> {
        Box::pin(async { Err(UpstreamError::Unavailable) })
    }
}

fn state() -> ShellState {
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    ShellState::new(
        ShellPolicy::social(),
        Arc::new(NoSessions),
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
}

fn router() -> axum::Router {
    app().with_state(state())
}

/// Shell state with a live server-side session for the signed-in chrome tests.
fn state_with_session() -> axum::Router {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    app().with_state(ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    ))
}

async fn request_on(router: &axum::Router, uri: &str, headers: &[(&str, &str)]) -> Response {
    let mut builder = Request::builder().method("GET").uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    router
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn request(method: &str, uri: &str, headers: &[(&str, &str)]) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    router()
        .oneshot(builder.body(Body::empty()).expect("request"))
        .await
        .expect("response")
}

async fn body_text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    String::from_utf8(bytes.to_vec()).expect("utf8")
}

fn header_value(response: &Response, name: axum::http::HeaderName) -> &str {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

#[tokio::test]
async fn feed_renders_server_side_without_javascript() {
    let response = request("GET", "/feed", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    assert!(header_value(&response, header::CONTENT_SECURITY_POLICY).contains("'nonce-"));
    assert!(response.headers().get(header::SET_COOKIE).is_none());

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"en\" dir=\"ltr\">"));
    assert!(html.contains("id=\"flora-main\""));
    assert!(html.contains("class=\"flora-page flora-trellis-web-feed\""));
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains(
        "class=\"flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-feed-title\""
    ));
    assert!(body.contains(
        "class=\"flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-feed-intro\""
    ));
    assert!(body.contains("class=\"flora-ui-list flora-feed__list flora-trellis-web-feed-list\""));
    assert!(body.contains("class=\"flora-trellis-web-feed-post\""));
    assert!(body.contains("class=\"flora-pagination flora-trellis-web-feed-pagination\""));
    assert!(html.contains("class=\"flora-skip-link\""));
    assert!(html.contains("<h1"));
    assert!(html.contains("href=\"/profile/alice\""));
    assert!(html.contains("href=\"/feed?page=2\""));
    assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/feed\">"));
    assert!(html.contains("<meta property=\"og:title\""));
    assert!(html.contains("data-flora-theme=\"dark\""));
    assert!(html.contains("data-flora-payload=\""));
    assert!(html.contains("data-flora-view=\""));
    assert!(html.contains("data-flora-id=\""));
    assert!(!html.contains("__flora_snapshot"));
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains(" onclick="));
}

#[tokio::test]
async fn signed_in_feed_carries_the_trellis_compose_box() {
    let response = request_on(
        &state_with_session(),
        "/feed",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("href=\"/feed/compose\""));
    assert!(
        html.contains("class=\"flora-profile__links flora-trellis-web-feed-compose\""),
        "the signed-in composer link is the compose trellis box"
    );
}

#[tokio::test]
async fn other_routes_stay_outside_the_feed_trellis_scope() {
    for uri in ["/profile/alice", "/people", "/rules"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-feed"), "{uri}");
    }
}

#[tokio::test]
async fn feed_localizes_and_mirrors_rtl() {
    let response = request("GET", "/feed", &[("accept-language", "ru-RU,ru;q=0.9")]).await;
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("Лента"));

    let response = request("GET", "/feed", &[("accept-language", "ar")]).await;
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ar");
    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ar\" dir=\"rtl\">"));
    assert!(html.contains("الخلاصة"));
}

#[tokio::test]
async fn feed_pagination_is_crawlable_and_not_indexed_after_page_one() {
    let response = request("GET", "/feed?page=2", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("Feed – page 2 – Flora"));
    assert!(html.contains("https://social.flora-s.net/feed?page=2"));
    assert!(html.contains("<meta name=\"robots\" content=\"noindex,follow\">"));
    assert!(html.contains("href=\"/feed?page=1\""));
}

#[tokio::test]
async fn invalid_and_missing_pages_are_localized_errors() {
    for uri in ["/feed?page=0", "/feed?page=abc", "/feed?page="] {
        let response = request("GET", uri, &[("accept-language", "ru")]).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
        let html = body_text(response).await;
        assert!(html.contains("Неверная страница"), "{uri}");
        assert!(html.contains("noindex,nofollow"), "{uri}");
    }

    let response = request("GET", "/feed?page=99", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn profile_has_dynamic_seo_and_a_localized_not_found() {
    let response = request("GET", "/profile/alice", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("<title>Alice – Flora</title>"));
    assert!(html.contains("Building small tools"));
    assert!(html.contains("https://social.flora-s.net/profile/alice"));

    let response = request("GET", "/profile/nobody", &[]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Profile not found"));
    assert!(html.contains("noindex,nofollow"));
}

#[tokio::test]
async fn profile_carries_the_trellis_profile_username_scope() {
    let response = request("GET", "/profile/alice", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-profile_username\""));
    for class in [
        "flora-trellis-web-profile_username-avatar",
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile_username-title",
        "flora-page__intro flora-trellis-web-profile_username-handle",
        "flora-profile__bio flora-trellis-web-profile_username-bio",
        "flora-ui-text flora-ui-text--primary flora-trellis-web-profile_username-posts_heading",
        "flora-ui-list flora-profile__posts flora-trellis-web-profile_username-list",
        "flora-profile__back flora-trellis-web-profile_username-back",
    ] {
        assert!(html.contains(class), "missing profile class {class}");
    }
    assert_eq!(
        html.matches("class=\"flora-ui-card flora-trellis-web-profile_username-profile_post\"")
            .count(),
        3,
        "one generated box class per Alice post"
    );
}

#[tokio::test]
async fn feed_rules_and_people_stay_outside_the_profile_username_trellis_scope() {
    for uri in ["/feed", "/rules", "/people"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(
            !body.contains("flora-trellis-web-profile_username"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn own_profile_carries_the_trellis_web_profile_scope() {
    let response = request_on(
        &state_with_session(),
        "/profile",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-profile\""));
    for class in [
        "class=\"flora-trellis-web-profile-avatar\"",
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-profile-title",
        "flora-page__intro flora-trellis-web-profile-handle",
        "flora-profile__bio flora-trellis-web-profile-bio",
        "flora-ui-text flora-ui-text--primary flora-trellis-web-profile-posts_heading",
        "flora-ui-list flora-profile__posts flora-trellis-web-profile-list",
        "flora-profile__links flora-trellis-web-profile-links",
        "flora-profile__back flora-trellis-web-profile-back",
    ] {
        assert!(html.contains(class), "missing own profile class {class}");
    }
    assert_eq!(
        html.matches("class=\"flora-ui-card flora-trellis-web-profile-profile_post\"")
            .count(),
        3,
        "one generated box class per viewer post"
    );
}

#[tokio::test]
async fn other_routes_stay_outside_the_own_profile_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/login", "/profile/alice"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(
            !body.contains("flora-trellis-web-profile-"),
            "{uri} carries an own profile box class"
        );
        assert!(
            !body.contains("class=\"flora-page flora-trellis-web-profile\""),
            "{uri} carries the own profile scope"
        );
    }
}

#[tokio::test]
async fn rules_are_static_and_canonical() {
    let response = request("GET", "/rules", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-rules\""));
    assert!(html.contains(
        "class=\"flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-rules-title\""
    ));
    assert!(html.contains(
        "class=\"flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-rules-intro\""
    ));
    assert!(
        html.contains("class=\"flora-ui-list flora-rules__list flora-trellis-web-rules-list\"")
    );
    assert_eq!(
        html.matches("class=\"flora-trellis-web-rules-rule\"")
            .count(),
        5,
        "one generated box class per rule"
    );
    let list_items = html.matches("<li>").count() + html.matches("<li ").count();
    assert_eq!(list_items, 8, "three nav items + five rules");
    assert!(html.contains("Treat people with respect."));
    assert!(html.contains("https://social.flora-s.net/rules"));
    assert!(html.contains("index,follow"));
}

#[tokio::test]
async fn feed_and_people_stay_outside_the_rules_trellis_scope() {
    for uri in ["/feed", "/people", "/profile/alice"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-rules"), "{uri}");
    }
}

#[tokio::test]
async fn download_renders_the_channel_snapshot_with_trellis_scope() {
    let response = request("GET", "/download", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-download\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-download-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-download-intro",
        "flora-download__cta flora-trellis-web-download-cta",
        "flora-download__meta flora-trellis-web-download-meta",
        "flora-download__versions-heading flora-trellis-web-download-versions_heading",
        "flora-download__list flora-trellis-web-download-versions_list",
    ] {
        assert!(html.contains(class), "missing download class {class}");
    }
    assert!(html.contains("Скачать Flora Social"));
    assert!(html.contains("Официальный релиз от Flora."));
    assert!(html.contains("aria-label=\"Скачать для Android\""));
    assert!(html.contains("Версия 0.15.0-alpha · 8 ноября 2026 г. · ~140 МБ"));
    assert!(html.contains("<h2 id=\"other-versions-heading\""));
    assert!(html.contains("aria-labelledby=\"other-versions-heading\""));
    assert!(html.contains("Другие версии"));
    assert_eq!(
        html.matches("class=\"flora-download__row flora-trellis-web-download-version\"")
            .count(),
        17,
        "one generated box class per older release"
    );
    assert!(html.contains("href=\"https://social.flora-s.net/apk/flora-v0.15.0-alpha.apk\""));
    assert!(
        html.contains(
            "href=\"https://social.flora-s.net/apk/flora.social-v0.1.0-alpha-android.apk\""
        )
    );
    assert_eq!(
        html.matches("rel=\"noopener noreferrer\"").count(),
        18,
        "the primary CTA plus one link per older release"
    );
    assert!(html.contains("<link rel=\"canonical\" href=\"https://social.flora-s.net/download\">"));
    assert!(html.contains("<meta name=\"robots\" content=\"index,follow\">"));
    assert!(html.contains("data-flora-theme=\"dark\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn the_download_rollback_flag_unmounts_only_that_route() {
    let router = app_with(RouteFlags {
        download: false,
        ..RouteFlags::all()
    })
    .with_state(state());
    let download = request_on(&router, "/download", &[]).await;
    assert_eq!(download.status(), StatusCode::NOT_FOUND);
    let rules = request_on(&router, "/rules", &[]).await;
    assert_eq!(rules.status(), StatusCode::OK);
}

#[tokio::test]
async fn other_routes_stay_outside_the_download_trellis_scope() {
    for uri in ["/feed", "/rules", "/people", "/profile/alice", "/login"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-download"), "{uri}");
    }
}

#[tokio::test]
async fn people_carries_the_trellis_web_people_scope() {
    let response = request("GET", "/people", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-people\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-people-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-people-intro",
        "class=\"flora-trellis-web-people-search\"",
        "class=\"flora-trellis-web-people-summary\"",
        "class=\"flora-ui-list flora-people__list flora-trellis-web-people-list\"",
    ] {
        assert!(html.contains(class), "missing people class {class}");
    }
    assert_eq!(
        html.matches("class=\"flora-trellis-web-people-person\"")
            .count(),
        3,
        "one generated box class per pilot person"
    );
    let people_body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    let mut cursor = 0;
    for (name, handle, bio, href) in [
        (
            "Alice",
            "@alice",
            "Building small tools and reading too much.",
            "/profile/alice",
        ),
        (
            "Bob",
            "@bob",
            "Coffee, code, and long walks.",
            "/profile/bob",
        ),
        (
            "Carol",
            "@carol",
            "Design systems and typography.",
            "/profile/carol",
        ),
    ] {
        let class_at = people_body[cursor..]
            .find("class=\"flora-trellis-web-people-person\"")
            .map(|at| cursor + at)
            .expect("person list item class");
        let start = people_body[..class_at]
            .rfind("<li ")
            .expect("person list item");
        let end = start + people_body[start..].find("</li>").expect("person item end");
        let item = &people_body[start..end];
        for expected in [
            "class=\"flora-ui-avatar flora-ui-avatar--small\"".to_string(),
            format!("<h2 class=\"flora-post__title\">{name}</h2>"),
            format!("<p class=\"flora-post__meta\">{handle}</p>"),
            format!("<p class=\"flora-post__excerpt\">{bio}</p>"),
            format!("href=\"{href}\""),
            format!("Open profile of {name}</a>"),
        ] {
            assert!(
                item.contains(&expected),
                "{name} keeps {expected} inside the list item"
            );
        }
        cursor = end;
    }
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(!body.contains("flora-trellis-web-feed"));
    assert!(!body.contains("flora-trellis-web-rules"));
    assert!(!body.contains("flora-trellis-web-profile_username"));

    let filtered = request_on(&router(), "/people?q=ali", &[]).await;
    assert_eq!(filtered.status(), StatusCode::OK);
    let filtered_html = body_text(filtered).await;
    let filtered_body = filtered_html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    let form_start = filtered_body.find("<form").expect("search form");
    let form_end = form_start
        + filtered_body[form_start..]
            .find("</form>")
            .expect("form end");
    let clear_at = filtered_body
        .find("flora-people__clear")
        .expect("clear link");
    assert!(
        clear_at > form_start && clear_at < form_end,
        "the clear-search link is inside the search form, not a grid child of main"
    );
}

#[tokio::test]
async fn other_routes_stay_outside_the_people_trellis_scope() {
    for uri in ["/feed", "/rules", "/profile/alice", "/login"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-people"), "{uri}");
    }
}

#[tokio::test]
async fn pilot_pages_carry_no_inline_executable_content() {
    for uri in ["/feed", "/profile/alice", "/rules", "/profile/nobody"] {
        let response = request("GET", uri, &[]).await;
        let csp = header_value(&response, header::CONTENT_SECURITY_POLICY).to_string();
        let html = body_text(response).await;
        assert!(!html.contains("<script"), "{uri}");
        assert!(!html.contains(" style=\""), "{uri}");
        assert!(!html.contains(" onclick="), "{uri}");
        assert!(csp.contains("script-src 'self' 'nonce-"), "{uri}");
        assert!(csp.contains("style-src-attr 'none'"), "{uri}");
    }
}

#[tokio::test]
async fn head_requests_return_no_body() {
    let response = request("HEAD", "/feed", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    assert!(bytes.is_empty());
}

#[tokio::test]
async fn people_lists_filters_and_marks_search_pages_noindex() {
    let response = request("GET", "/people", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    let html = body_text(response).await;
    assert!(html.contains("<title>People – Flora</title>"));
    assert!(html.contains("href=\"https://social.flora-s.net/people\""));
    assert!(html.contains("content=\"index,follow\""));
    assert!(html.contains("action=\"/people\""));
    assert!(html.contains("method=\"get\""));
    assert!(html.contains("name=\"q\""));
    assert!(html.contains("@alice"));
    assert!(html.contains("@bob"));
    assert!(html.contains("@carol"));
    assert!(html.contains("Found: 3"));
    assert!(html.contains("aria-current=\"page\""));
    assert!(!html.contains("Clear search"));

    let filtered = request_on(&router(), "/people?q=typography", &[]).await;
    let html = body_text(filtered).await;
    assert!(html.contains("@carol"));
    assert!(!html.contains("@alice"));
    assert!(html.contains("Found: 1"));
    assert!(html.contains("value=\"typography\""));
    assert!(html.contains("Clear search"));
    assert!(
        html.contains("content=\"noindex,follow\""),
        "a search result page must not be indexed"
    );
}

#[tokio::test]
async fn empty_people_search_renders_the_localized_empty_state() {
    let response = request("GET", "/people?q=nobody", &[("accept-language", "ru")]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("Никого не найдено"));
    assert!(html.contains("Найдено: 0"));
    assert!(!html.contains("@alice"));
}

#[tokio::test]
async fn people_echoes_the_query_escaped() {
    let response = request_on(
        &router(),
        "/people?q=%3Cscript%3Ealert(1)%3C%2Fscript%3E",
        &[],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(
        !html.contains("<script>"),
        "the query must not become markup"
    );
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("@alice"), "the hostile query matches nobody");
}

#[tokio::test]
async fn people_rejects_overlong_and_control_queries() {
    let overlong = format!("/people?q={}", "a".repeat(PEOPLE_QUERY_MAX_CHARS + 1));
    for uri in [
        overlong.as_str(),
        "/people?q=%00broken",
        "/people?q=a%0Ab",
        "/people?q=ali&q=bob",
    ] {
        let response = request("GET", uri, &[("accept-language", "ru")]).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
        let html = body_text(response).await;
        assert!(html.contains("Некорректный запрос"), "{uri}");
        assert!(html.contains("noindex,nofollow"), "{uri}");
    }

    let boundary = format!("/people?q={}", "a".repeat(PEOPLE_QUERY_MAX_CHARS));
    let response = request_on(&router(), &boundary, &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn signed_out_pages_offer_the_sign_in_link() {
    let response = request("GET", "/feed", &[]).await;
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    let html = body_text(response).await;
    assert!(html.contains("href=\"/login\""));
    assert!(!html.contains("action=\"/logout\""));
}

#[tokio::test]
async fn settings_carries_the_trellis_web_settings_scope() {
    let response = request_on(
        &state_with_session(),
        "/settings",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-settings\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-settings-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-settings-intro",
        "class=\"flora-trellis-web-settings-alerts\"",
        "flora-trellis-web-settings-security_heading",
        "flora-page__intro flora-trellis-web-settings-security_intro",
        "flora-settings__section flora-trellis-web-settings-setup",
        "flora-settings__section flora-trellis-web-settings-disable",
        "flora-profile__back flora-trellis-web-settings-back",
    ] {
        assert!(html.contains(class), "missing settings class {class}");
    }
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("action=\"/settings\""));
    assert!(body.contains("name=\"__flora_form_token\""));
    assert!(body.contains("name=\"__flora_csrf\""));
    assert!(body.contains("name=\"__flora_website\" value=\"\""));
    assert!(
        !body.contains("role=\"alert\"") && !body.contains("role=\"status\""),
        "a clean render keeps the alerts box empty"
    );
    assert!(
        !html.contains("data-flora-payload") && !html.contains("data-flora-view"),
        "settings carries single-use tokens and must not invite hydration"
    );
    assert!(!html.contains(" style=\""));
    assert!(!html.contains("<script"));
}

#[tokio::test]
async fn other_routes_stay_outside_the_settings_trellis_scope() {
    for uri in ["/feed", "/people", "/login", "/rules", "/profile/alice"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-settings"), "{uri}");
    }
    for uri in ["/profile", "/feed/compose"] {
        let response = request_on(
            &state_with_session(),
            uri,
            &[(
                "cookie",
                "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
            )],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-settings"), "{uri}");
    }
}

#[tokio::test]
async fn a_live_session_renders_the_logout_form_with_private_caching() {
    let router = state_with_session();
    let response = request_on(
        &router,
        "/feed",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert!(
        response.headers().get(header::SET_COOKIE).is_none(),
        "an existing CSRF cookie is not rotated on page render"
    );
    let html = body_text(response).await;
    assert!(html.contains("action=\"/logout\""));
    assert!(html.contains("method=\"post\""));
    assert!(html.contains("name=\"__flora_csrf\" value=\"csrf-1\""));
    assert!(html.contains(">Log out</button>"));
    assert!(!html.contains("href=\"/login\""));
}

#[tokio::test]
async fn a_session_without_a_csrf_cookie_gets_one_on_the_page() {
    let response = request_on(
        &state_with_session(),
        "/people",
        &[("cookie", "__Host-flora_refresh=session-1")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let cookies: Vec<String> = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok().map(str::to_string))
        .collect();
    assert_eq!(cookies.len(), 1, "{cookies:?}");
    assert!(cookies[0].starts_with("__Host-flora_csrf="), "{cookies:?}");
    let html = body_text(response).await;
    let token = cookies[0]
        .split(';')
        .next()
        .and_then(|pair| pair.split_once('='))
        .map(|(_, value)| value.to_string())
        .expect("token");
    assert!(
        html.contains(&format!("name=\"__flora_csrf\" value=\"{token}\"")),
        "the form posts the token the response cookie carries"
    );
}

#[tokio::test]
async fn login_carries_the_trellis_web_login_scope() {
    let response = request("GET", "/login", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-login\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-login-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-login-intro",
        "class=\"flora-trellis-web-login-form\"",
    ] {
        assert!(html.contains(class), "missing login class {class}");
    }
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("id=\"login-identifier\""));
    assert!(body.contains("id=\"login-password\""));
    assert!(body.contains("action=\"/login\""));
    for other in [
        "flora-trellis-web-feed",
        "flora-trellis-web-rules",
        "flora-trellis-web-profile_username",
        "flora-trellis-web-people",
    ] {
        assert!(!body.contains(other), "login must not carry {other}");
    }
}

#[tokio::test]
async fn other_routes_stay_outside_the_login_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/profile/alice"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-login"), "{uri}");
    }
}

#[tokio::test]
async fn compose_carries_the_trellis_web_feed_compose_scope() {
    let response = request_on(
        &state_with_session(),
        "/feed/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-feed_compose\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-feed_compose-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-feed_compose-intro",
        "class=\"flora-trellis-web-feed_compose-form\"",
        "flora-profile__links flora-trellis-web-feed_compose-cancel",
    ] {
        assert!(html.contains(class), "missing compose class {class}");
    }
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("id=\"compose-content\""));
    assert!(body.contains("name=\"content\""));
    assert!(body.contains("rows=\"8\""));
    assert!(body.contains("required"));
    assert!(body.contains("maxlength=\"5000\""));
    assert!(body.contains("action=\"/feed/compose\""));
    assert!(body.contains("name=\"__flora_form_token\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
}

#[tokio::test]
async fn the_compose_field_error_stays_inside_the_form_box() {
    let response = request_on(
        &state_with_session(),
        "/feed/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    // A successful GET has no error; the error state is produced by the view
    // unit test, which asserts the same containment on the rendered markup.
    assert!(!body.contains("flora-ui-field__error"));
}

#[tokio::test]
async fn other_routes_stay_outside_the_compose_trellis_scope() {
    for uri in ["/feed", "/people", "/login", "/rules"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-feed_compose"), "{uri}");
    }
    let response = request_on(
        &state_with_session(),
        "/profile",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "/profile");
    let html = body_text(response).await;
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(!body.contains("flora-trellis-web-feed_compose"), "/profile");
}

#[tokio::test]
async fn compose_alias_renders_the_same_form_under_the_compose_scope() {
    let response = request_on(
        &state_with_session(),
        "/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-compose\""));
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-compose-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-compose-intro",
        "class=\"flora-trellis-web-compose-form\"",
        "flora-profile__links flora-trellis-web-compose-cancel",
    ] {
        assert!(html.contains(class), "missing compose alias class {class}");
    }
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(body.contains("action=\"/feed/compose\""));
    assert!(body.contains("id=\"compose-content\""));
    assert!(body.contains("name=\"content\""));
    assert!(body.contains("rows=\"8\""));
    assert!(body.contains("required"));
    assert!(body.contains("maxlength=\"5000\""));
    assert!(body.contains("name=\"__flora_form_token\""));
    for label in ["Post text", "Publish", "Back to feed"] {
        assert!(body.contains(label), "missing compose label {label}");
    }
    assert!(!body.contains("flora-trellis-web-feed_compose"));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
}

#[tokio::test]
async fn compose_alias_requires_a_live_session() {
    let response = request("GET", "/compose", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn communities_own_renders_the_empty_surface_with_trellis_scope() {
    let response = request("GET", "/communities/own", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities_own\""));
    assert!(html.contains(
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-communities_own-title"
    ));
    assert!(html.contains("class=\"flora-page__empty flora-trellis-web-communities_own-empty\""));
    assert!(html.contains("Ваши сообщества"));
    assert!(html.contains("Сообщество не найдено."));
    assert!(html.contains("href=\"/communities\""));
    assert!(html.contains(">К списку</a>"));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn other_routes_stay_outside_the_compose_alias_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/communities/own"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-compose"), "{uri}");
    }
    let response = request_on(
        &state_with_session(),
        "/feed/compose",
        &[(
            "cookie",
            "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
        )],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK, "/feed/compose");
    let html = body_text(response).await;
    let body = html
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body");
    assert!(!body.contains("flora-trellis-web-compose"));
}

#[tokio::test]
async fn other_routes_stay_outside_the_communities_own_trellis_scope() {
    for uri in ["/feed", "/people", "/rules", "/profile/alice"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-communities_own"), "{uri}");
    }
    for uri in ["/compose", "/feed/compose"] {
        let response = request_on(
            &state_with_session(),
            uri,
            &[(
                "cookie",
                "__Host-flora_refresh=session-1; __Host-flora_csrf=csrf-1",
            )],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        let body = html
            .split("<body>")
            .nth(1)
            .and_then(|rest| rest.split("</body>").next())
            .expect("body");
        assert!(!body.contains("flora-trellis-web-communities_own"), "{uri}");
    }
}

#[tokio::test]
async fn an_unknown_session_cookie_renders_the_signed_out_header() {
    let response = request_on(
        &state_with_session(),
        "/rules",
        &[("cookie", "__Host-flora_refresh=missing")],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "public, max-age=60"
    );
    let html = body_text(response).await;
    assert!(html.contains("href=\"/login\""));
    assert!(!html.contains("action=\"/logout\""));
}

/// Stub inbox with the measured state: two unread rows and a counter of two.
struct TwoRowInbox;

impl NotificationsUpstream for TwoRowInbox {
    fn page<'a>(
        &'a self,
        _access_token: &'a str,
    ) -> BoxFuture<'a, Result<NotificationsOutcome, NotificationsUpstreamError>> {
        Box::pin(async {
            Ok(NotificationsOutcome::Loaded(NotificationsPageDto {
                items: vec![
                    NotificationItemDto {
                        category: "social".to_string(),
                        comment_uuid: None,
                        created_at: "2026-11-24T10:00:00Z".to_string(),
                        is_read: false,
                        notification_uuid: "44444444-4444-4444-8444-444444444444".to_string(),
                        post_uuid: Some("8e3f8f7c-3a0f-4c12-9d6f-3a8a4f2b1c9d".to_string()),
                        text: "Alice liked your post".to_string(),
                        type_: "like".to_string(),
                    },
                    NotificationItemDto {
                        category: "social".to_string(),
                        comment_uuid: None,
                        created_at: "2026-11-24T09:00:00Z".to_string(),
                        is_read: false,
                        notification_uuid: "55555555-5555-4555-8555-555555555555".to_string(),
                        post_uuid: None,
                        text: "Bob started following you".to_string(),
                        type_: "follow".to_string(),
                    },
                ],
                unread_count: 2,
            }))
        })
    }
}

fn notifications_router() -> axum::Router {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_notifications(Arc::new(TwoRowInbox));
    app_with(RouteFlags::all()).with_state(state)
}

const NOTIFICATIONS_SESSION: &str = "__Host-flora_refresh=session-1";

fn document_body(html: &str) -> &str {
    html.split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body")
}

#[tokio::test]
async fn notifications_carries_the_trellis_web_notifications_scope() {
    let response = request_on(
        &notifications_router(),
        "/notifications",
        &[("cookie", NOTIFICATIONS_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-notifications\""));
    let body = document_body(&html);
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-notifications-title",
        "flora-ui-text flora-ui-text--secondary flora-page__intro flora-trellis-web-notifications-intro",
        "flora-notifications__unread flora-trellis-web-notifications-unread",
        "flora-notifications__list flora-trellis-web-notifications-list",
    ] {
        assert!(body.contains(class), "missing notifications class {class}");
    }
    assert_eq!(
        body.matches(
            "class=\"flora-notifications__item flora-trellis-web-notifications-notification\""
        )
        .count(),
        2,
        "one generated box class per rendered notification"
    );
    for id in [
        "flora-notifications-list",
        "flora-notifications-empty",
        "flora-notifications-unread",
        "flora-notifications-status",
    ] {
        assert!(body.contains(&format!("id=\"{id}\"")), "missing {id}");
    }
    // The live-refresh contract is frozen: ids, row attributes and the list
    // payload hooks keep their names; the hidden conditionals stay unboxed.
    assert!(body.contains("aria-live=\"polite\""));
    assert!(body.contains("data-flora-unread-template=\"Unread: {count}\""));
    assert!(body.contains("data-flora-label-error="));
    assert_eq!(body.matches("data-flora-unread=\"true\"").count(), 2);
    assert!(body.contains("Unread: 2"));
    assert!(!body.contains("flora-trellis-web-notifications-empty"));
    assert!(!body.contains("flora-trellis-web-notifications-status"));
    assert!(
        !html.contains("data-flora-payload=\""),
        "the page is SSR-only and carries no hydration payload"
    );
}

#[test]
fn the_live_refresh_replaces_only_the_list_children() {
    let script = social_web_server::notifications::LIVE_SCRIPT;
    for needle in [
        "var LIST_ID = \"flora-notifications-list\"",
        "var EMPTY_ID = \"flora-notifications-empty\"",
        "var UNREAD_ID = \"flora-notifications-unread\"",
        "var STATUS_ID = \"flora-notifications-status\"",
        "while (list.firstChild) list.removeChild(list.firstChild);",
        "list.appendChild(rows);",
    ] {
        assert!(script.contains(needle), "{needle}");
    }
    // The list element, its id and its row attributes survive a refresh: the
    // script never replaces the list itself and never rewrites outer markup.
    for forbidden in ["replaceChild", "outerHTML", "innerHTML", "parentNode"] {
        assert!(!script.contains(forbidden), "{forbidden}");
    }
}

#[tokio::test]
async fn other_routes_stay_outside_the_notifications_trellis_scope() {
    for uri in ["/feed", "/people", "/login", "/rules"] {
        let response = request("GET", uri, &[]).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-notifications"),
            "{uri}"
        );
    }
    for uri in ["/profile", "/settings", "/feed/compose"] {
        let response = request_on(
            &state_with_session(),
            uri,
            &[("cookie", NOTIFICATIONS_SESSION)],
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let html = body_text(response).await;
        assert!(
            !document_body(&html).contains("flora-trellis-web-notifications"),
            "{uri}"
        );
    }
}

/// Two recommendation cards: the measured repeat state for `/communities`.
struct RecommendedCommunities {
    items: Vec<CommunityCardDto>,
}

impl CommunitiesUpstream for RecommendedCommunities {
    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        let items = self.items.clone();
        Box::pin(async move {
            Ok(CommunitiesOutcome::Loaded(RecommendedCommunitiesDto {
                expires_at: "2026-12-13T10:05:00.000Z".to_string(),
                generated_at: "2026-12-13T10:00:00.000Z".to_string(),
                items,
            }))
        })
    }
}

/// Recommendation read that fails without touching the transport.
#[derive(Clone, Copy)]
enum CommunityVerdict {
    Unauthenticated,
    Unavailable,
}

struct RejectingCommunities(CommunityVerdict);

impl CommunitiesUpstream for RejectingCommunities {
    fn recommended<'a>(
        &'a self,
        _access_token: &'a str,
        _take: u16,
    ) -> BoxFuture<'a, Result<CommunitiesOutcome, CommunitiesUpstreamError>> {
        Box::pin(async move {
            Ok(match self.0 {
                CommunityVerdict::Unauthenticated => CommunitiesOutcome::Unauthenticated,
                CommunityVerdict::Unavailable => CommunitiesOutcome::Unavailable,
            })
        })
    }
}

fn community_cards() -> Vec<CommunityCardDto> {
    vec![
        CommunityCardDto {
            avatar_uuid: Some("9d7c0f2e-5a3b-4c8d-8e1f-2b3a4c5d6e7f".to_string()),
            community_id: "0b5a1d5e-1f4e-4d59-9f2a-6c1f2a7f4c11".to_string(),
            member_count: 48,
            name: "Rustaceans".to_string(),
            slug: "rustaceans".to_string(),
        },
        CommunityCardDto {
            avatar_uuid: None,
            community_id: "1c6b2e6f-2a5f-4e6a-8f3b-7d2f3b8f5d22".to_string(),
            member_count: 0,
            name: "Quiet Corner".to_string(),
            slug: "quiet-corner".to_string(),
        },
    ]
}

fn communities_router(upstream: Arc<dyn CommunitiesUpstream>) -> axum::Router {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_communities(upstream);
    app_with(RouteFlags::all()).with_state(state)
}

const COMMUNITIES_SESSION: &str = "__Host-flora_refresh=session-1";

#[tokio::test]
async fn communities_carries_the_trellis_web_communities_scope_and_cards() {
    let router = communities_router(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(header_value(&response, header::CONTENT_TYPE).starts_with("text/html; charset=utf-8"));
    assert_eq!(
        header_value(&response, header::CACHE_CONTROL),
        "private, no-store"
    );
    assert_eq!(
        header_value(&response, header::VARY),
        "Cookie, Accept-Language"
    );
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities\""));
    let body = document_body(&html);
    for class in [
        "flora-ui-text flora-ui-text--primary flora-page__title flora-trellis-web-communities-title",
        "flora-communities__list flora-trellis-web-communities-list",
        "flora-communities__own flora-trellis-web-communities-own",
        "flora-page__empty flora-communities__empty flora-trellis-web-communities-empty",
    ] {
        assert!(body.contains(class), "missing communities class {class}");
    }
    assert_eq!(
        body.matches("class=\"flora-communities__card flora-trellis-web-communities-card\"")
            .count(),
        2,
        "one generated box class per recommended card"
    );
    for text in [
        "Rustaceans",
        "48 участников",
        "Quiet Corner",
        "0 участников",
        "Пока нет рекомендаций. Загляните позже или создайте своё во вкладке «Ваши сообщества».",
    ] {
        assert!(body.contains(text), "missing communities text {text}");
    }
    assert!(body.contains("href=\"/communities/own\""));
    assert!(body.contains(">Ваши сообщества</a>"));
    assert!(!body.contains("flora-trellis-web-communities_own"));
    assert!(html.contains("name=\"robots\" content=\"noindex,nofollow\""));
    assert!(!html.contains("<link rel=\"canonical\""));
    assert!(!html.contains("data-flora-payload="));
    assert!(!html.contains("data-flora-view="));
    assert!(!html.contains("<script"));
    assert!(!html.contains(" style=\""));
    assert!(!html.contains('\u{2014}'));
}

#[tokio::test]
async fn an_empty_communities_page_renders_the_source_hint() {
    let router = communities_router(Arc::new(RecommendedCommunities { items: Vec::new() }));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-page flora-trellis-web-communities\""));
    assert!(html.contains(
        "Пока нет рекомендаций. Загляните позже или создайте своё во вкладке «Ваши сообщества»."
    ));
    assert!(!document_body(&html).contains("flora-trellis-web-communities-card"));
}

#[tokio::test]
async fn anonymous_communities_requests_are_sent_to_the_form() {
    let router = communities_router(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let response = request_on(&router, "/communities", &[]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    assert_eq!(header_value(&response, header::VARY), "Cookie");
}

#[tokio::test]
async fn a_rejected_communities_token_signs_the_session_out() {
    let router = communities_router(Arc::new(RejectingCommunities(
        CommunityVerdict::Unauthenticated,
    )));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, header::LOCATION), "/login");
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn an_unavailable_communities_upstream_renders_the_shell_error_page() {
    let router = communities_router(Arc::new(RejectingCommunities(
        CommunityVerdict::Unavailable,
    )));
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
    let html = body_text(response).await;
    assert!(html.contains("Сообщества недоступны"));
    assert!(!html.contains("flora-trellis-web-communities\""));
}

#[tokio::test]
async fn an_unconfigured_communities_upstream_unmounts_the_page() {
    let response = request_on(
        &state_with_session(),
        "/communities",
        &[("cookie", COMMUNITIES_SESSION)],
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_value(&response, header::CACHE_CONTROL), "no-store");
}

#[tokio::test]
async fn the_communities_rollback_flag_unmounts_only_that_route() {
    let sessions = Arc::new(MemorySessions::new());
    sessions.insert_with_id(
        "session-1",
        SessionTokens {
            access_token: "access-1".to_string(),
            refresh_token: "refresh-1".to_string(),
            expires_at: flora_shell::service_jwt::unix_now() + 600,
        },
    );
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    let state = ShellState::new(
        ShellPolicy::social(),
        sessions,
        Arc::new(NoUpstream),
        Arc::new(UpstreamKeyRing::new("test-kid", key).expect("ring")),
    )
    .with_communities(Arc::new(RecommendedCommunities {
        items: community_cards(),
    }));
    let router = app_with(RouteFlags {
        communities: false,
        ..RouteFlags::all()
    })
    .with_state(state);
    let response = request_on(&router, "/communities", &[("cookie", COMMUNITIES_SESSION)]).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let own = request_on(&router, "/communities/own", &[]).await;
    assert_eq!(own.status(), StatusCode::OK);
}
