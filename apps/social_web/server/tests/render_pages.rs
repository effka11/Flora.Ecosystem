//! HTTP conformance for the P5-1 SSR pilot routes.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::response::Response;
use ed25519_dalek::SigningKey;
use flora_shell::epoch_check::{
    BoxFuture, EpochCheckResponse, EpochCheckUpstream, SessionStore, ShellState, UpstreamError,
};
use flora_shell::policy::ShellPolicy;
use flora_shell::sessions::{MemorySessions, SessionTokens};
use flora_shell::upstream_context::UpstreamKeyRing;
use social_web_server::{PEOPLE_QUERY_MAX_CHARS, app};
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
