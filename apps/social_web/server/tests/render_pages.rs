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
use flora_shell::upstream_context::UpstreamKeyRing;
use social_web_server::app;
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
    assert_eq!(header_value(&response, header::VARY), "Accept-Language");
    assert_eq!(header_value(&response, header::CONTENT_LANGUAGE), "en");
    assert!(header_value(&response, header::CONTENT_SECURITY_POLICY).contains("'nonce-"));
    assert!(response.headers().get(header::SET_COOKIE).is_none());

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"en\" dir=\"ltr\">"));
    assert!(html.contains("id=\"flora-main\""));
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
async fn rules_are_static_and_canonical() {
    let response = request("GET", "/rules", &[]).await;
    assert_eq!(response.status(), StatusCode::OK);
    let html = body_text(response).await;
    assert!(html.contains("class=\"flora-ui-list flora-rules__list\""));
    let list_items = html.matches("<li>").count() + html.matches("<li ").count();
    assert_eq!(list_items, 7, "two nav items + five rules");
    assert!(html.contains("Treat people with respect."));
    assert!(html.contains("https://social.flora-s.net/rules"));
    assert!(html.contains("index,follow"));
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
