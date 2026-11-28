//! HTTP conformance for the W8 Gov shell.
//!
//! Covers the recorded route floor, the no-JS civic bodies, the shell cache and
//! security headers, the civic `404` and the per-route rollback flags.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::response::Response;
use ed25519_dalek::SigningKey;
use flora_shell::epoch_check::{
    BoxFuture, EpochCheckResponse, EpochCheckUpstream, SessionStore, ShellState, UpstreamError,
};
use flora_shell::policy::ShellPolicy;
use flora_shell::upstream_context::UpstreamKeyRing;
use gov_web_server::content::{self, Block, CivicPage};
use gov_web_server::{COMMITTED_ROUTES, RouteFlags, RouteStatus, app_with};
use tower::util::ServiceExt;

struct NoSessions;

impl SessionStore for NoSessions {}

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
    ShellState::new(
        ShellPolicy::gov(),
        Arc::new(NoSessions),
        Arc::new(NoUpstream),
        Arc::new(
            UpstreamKeyRing::new("test-kid", SigningKey::from_bytes(&[9_u8; 32])).expect("ring"),
        ),
    )
}

fn router() -> axum::Router {
    app_with(RouteFlags::all()).with_state(state())
}

async fn get(router: &axum::Router, uri: &str) -> Response {
    router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response")
}

fn header_value<'a>(response: &'a Response, name: &str) -> &'a str {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
}

async fn body_text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 1_000_000)
        .await
        .expect("body");
    String::from_utf8(bytes.to_vec()).expect("utf8")
}

/// Every visible text of a civic page: paragraphs, headings and list items.
fn block_texts(page: &CivicPage) -> Vec<&'static str> {
    let mut texts = Vec::new();
    for block in page.blocks {
        match block {
            Block::Paragraph(text) | Block::Heading(text) => texts.push(*text),
            Block::Unordered(items) | Block::Ordered(items) => texts.extend(items.iter().copied()),
        }
    }
    texts
}

#[test]
fn the_committed_route_floor_keeps_all_ten_paths() {
    let paths: Vec<&str> = COMMITTED_ROUTES.iter().map(|route| route.path).collect();
    assert_eq!(
        paths,
        [
            "/",
            "/login",
            "/circles",
            "/constitution",
            "/journal",
            "/moderation",
            "/overview",
            "/proposals",
            "/sortition",
            "/treasury",
        ]
    );

    let mut unique = paths.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), paths.len(), "route paths must be unique");

    let groups: Vec<&str> = COMMITTED_ROUTES
        .iter()
        .map(|route| route.route_group)
        .collect();
    assert_eq!(
        groups,
        [
            "root", "login", "(civic)", "(civic)", "(civic)", "(civic)", "(civic)", "(civic)",
            "(civic)", "(civic)",
        ]
    );

    let mounted: Vec<&str> = COMMITTED_ROUTES
        .iter()
        .filter(|route| route.status == RouteStatus::Mounted)
        .map(|route| route.path)
        .collect();
    assert_eq!(mounted, paths, "the whole floor is mounted, none dropped");

    let remaining: Vec<&str> = COMMITTED_ROUTES
        .iter()
        .filter(|route| route.status == RouteStatus::RemainingNextJs)
        .map(|route| route.path)
        .collect();
    assert!(
        remaining.is_empty(),
        "no Gov route stays on Next.js: {remaining:?}"
    );
}

#[tokio::test]
async fn every_committed_route_is_mounted_exactly_when_the_table_says_so() {
    let app = router();
    for route in COMMITTED_ROUTES {
        let response = get(&app, route.path).await;
        match route.status {
            RouteStatus::Mounted => assert_ne!(
                response.status(),
                StatusCode::NOT_FOUND,
                "{} is recorded as mounted",
                route.path
            ),
            RouteStatus::RemainingNextJs => assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "{} is recorded as remaining",
                route.path
            ),
        }
    }
}

#[tokio::test]
async fn the_entry_route_redirects_to_the_auth_form() {
    let response = get(&router(), content::ENTRY_PATH).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, "location"), content::LOGIN_PATH);
    assert_eq!(header_value(&response, "cache-control"), "no-store");
    assert_eq!(header_value(&response, "vary"), "Cookie");
}

#[tokio::test]
async fn overview_renders_the_civic_content_without_javascript() {
    let response = get(&router(), content::OVERVIEW_PATH).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, "content-type"),
        "text/html; charset=utf-8"
    );
    assert_eq!(
        header_value(&response, "cache-control"),
        "public, max-age=60"
    );
    assert_eq!(header_value(&response, "vary"), "Accept-Language");
    assert_eq!(header_value(&response, "content-language"), "ru");

    let html = body_text(response).await;
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"));
    assert!(html.contains(&format!(
        "<title>Flora Gov{}Обзор</title>",
        content::TITLE_SEPARATOR
    )));
    assert!(html.contains("<link rel=\"canonical\" href=\"https://gov.flora-s.net/overview\">"));
    assert!(html.contains("<meta name=\"robots\" content=\"index,follow\">"));
    assert!(html.contains("<meta property=\"og:locale\" content=\"ru_RU\">"));
    assert!(html.contains("id=\"flora-main\""));
    assert!(html.contains("<h1 class=\"flora-page__title\">Обзор</h1>"));
    assert!(html.contains(
        "<a class=\"flora-nav-link\" href=\"/overview\" aria-current=\"page\">Обзор</a>"
    ));
    assert!(html.contains("<a class=\"flora-nav-link\" href=\"/moderation\">Модерация</a>"));
    // Literal sentinels from the ported source page, not only the content module.
    assert!(html.contains("Текст переписки сервер не видит."));
    assert!(html.contains("Предложения, жребий, казна и круги появятся позже."));
    for text in block_texts(&content::OVERVIEW) {
        assert!(html.contains(text), "missing civic text: {text}");
    }
    assert!(!html.contains("<script"), "civic pages carry no script");
    assert!(!html.contains(" style=\""));
    assert!(!html.contains(" onclick="));
}

#[tokio::test]
async fn constitution_renders_the_structured_civic_content() {
    let response = get(&router(), content::CONSTITUTION_PATH).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_value(&response, "cache-control"),
        "public, max-age=60"
    );

    let html = body_text(response).await;
    assert!(html.contains(&format!(
        "<title>Flora Gov{}Конституция</title>",
        content::TITLE_SEPARATOR
    )));
    assert!(
        html.contains("<link rel=\"canonical\" href=\"https://gov.flora-s.net/constitution\">")
    );
    assert!(html.contains("<h2>Жёсткие права</h2>"));
    assert!(html.contains("<h2>Не-полномочия</h2>"));
    assert!(html.contains("<h2>Идентичность</h2>"));
    assert!(html.contains("<h2>Право на форк</h2>"));
    assert_eq!(
        html.matches("<li>").count(),
        17,
        "two nav items + seven hard rights + eight no-powers"
    );
    assert_eq!(html.matches("<ul>").count(), 1, "hard rights");
    assert_eq!(html.matches("<ol>").count(), 1, "no-powers");
    // Literal sentinels from the ported source page, not only the content module.
    assert!(html.contains("Тайна переписки."));
    assert!(html.contains("приватизировать код или данные"));
    assert!(html.contains("Последний контур конституции это право на выход."));
    for text in block_texts(&content::CONSTITUTION) {
        assert!(html.contains(text), "missing civic text: {text}");
    }
    assert!(!html.contains("<script"));
}

#[tokio::test]
async fn the_remaining_civic_routes_render_ported_no_js_pages() {
    let app = router();
    for (page, sentinel) in [
        (
            &content::CIRCLES,
            "Круг домена служит операционным органом тира T1+",
        ),
        (&content::JOURNAL, "append-only журнал с хеш-цепочкой"),
        (&content::MODERATION, "Открытые заявки"),
        (
            &content::PROPOSALS,
            "Предложение (RFC) проходит конвейер S0–S8",
        ),
        (
            &content::SORTITION,
            "Жребий входит в четыре канала легитимности",
        ),
        (
            &content::TREASURY,
            "Казна Commons оплачивает инфраструктуру",
        ),
    ] {
        let response = get(&app, page.path).await;
        assert_eq!(response.status(), StatusCode::OK, "{}", page.path);
        assert_eq!(
            header_value(&response, "cache-control"),
            "public, max-age=60",
            "{}",
            page.path
        );
        assert_eq!(
            header_value(&response, "content-type"),
            "text/html; charset=utf-8",
            "{}",
            page.path
        );
        let html = body_text(response).await;
        assert!(
            html.contains(&format!(
                "<title>Flora Gov{}{}</title>",
                content::TITLE_SEPARATOR,
                page.label
            )),
            "{}",
            page.path
        );
        assert!(
            html.contains(&format!(
                "<link rel=\"canonical\" href=\"https://gov.flora-s.net{}\">",
                page.path
            )),
            "{}",
            page.path
        );
        assert!(
            html.contains(&format!(
                "<h1 class=\"flora-page__title\">{}</h1>",
                page.label
            )),
            "{}",
            page.path
        );
        assert!(html.contains(sentinel), "{} missing {sentinel}", page.path);
        for text in block_texts(page) {
            assert!(
                html.contains(text),
                "{} missing civic text: {text}",
                page.path
            );
        }
        assert!(!html.contains("<script"), "{}", page.path);
        assert!(!html.contains(" style=\""), "{}", page.path);
        assert!(
            html.contains("class=\"flora-nav-link\" href=\"/overview\""),
            "{} carries the GOV_NAV_ITEMS tabs",
            page.path
        );
        assert!(
            html.contains("class=\"flora-nav-link\" href=\"/moderation\""),
            "{} carries the GOV_NAV_ITEMS tabs",
            page.path
        );
    }
}

#[tokio::test]
async fn the_active_header_tab_follows_the_source_nav() {
    let overview = body_text(get(&router(), content::OVERVIEW_PATH).await).await;
    assert!(overview.contains(
        "<a class=\"flora-nav-link\" href=\"/overview\" aria-current=\"page\">Обзор</a>"
    ));
    let moderation = body_text(get(&router(), content::MODERATION_PATH).await).await;
    assert!(moderation.contains(
        "<a class=\"flora-nav-link\" href=\"/moderation\" aria-current=\"page\">Модерация</a>"
    ));
    for path in [
        content::CONSTITUTION_PATH,
        content::JOURNAL_PATH,
        content::PROPOSALS_PATH,
        content::SORTITION_PATH,
        content::TREASURY_PATH,
        content::CIRCLES_PATH,
    ] {
        let html = body_text(get(&router(), path).await).await;
        assert!(
            !html.contains("aria-current=\"page\">"),
            "{path} is a shell page outside GOV_NAV_ITEMS"
        );
    }
}

#[tokio::test]
async fn civic_pages_carry_the_shell_security_headers() {
    for civic in content::CIVIC_PAGES {
        let response = get(&router(), civic.path).await;
        let uri = civic.path;
        let csp = header_value(&response, "content-security-policy");
        assert!(csp.contains("default-src 'self'"), "{uri}");
        assert!(csp.contains("script-src 'self' 'nonce-"), "{uri}");
        assert!(csp.contains("style-src-attr 'none'"), "{uri}");
        assert!(csp.contains("frame-ancestors 'none'"), "{uri}");
        assert!(csp.contains("form-action 'self'"), "{uri}");
        assert_eq!(
            header_value(&response, "x-content-type-options"),
            "nosniff",
            "{uri}"
        );
        assert_eq!(
            header_value(&response, "referrer-policy"),
            "strict-origin-when-cross-origin",
            "{uri}"
        );
        assert_eq!(
            header_value(&response, "cross-origin-opener-policy"),
            "same-origin",
            "{uri}"
        );
        assert!(
            header_value(&response, "permissions-policy").contains("camera=()"),
            "{uri}"
        );
    }
}

#[tokio::test]
async fn paths_outside_the_floor_answer_a_civic_404() {
    for uri in [
        "/no-such-page",
        "/circles/archive",
        "/login/help",
        "/treasury/2025",
    ] {
        let response = get(&router(), uri).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(
            header_value(&response, "cache-control"),
            "no-store",
            "{uri}"
        );
        assert!(
            header_value(&response, "content-type").starts_with("text/html"),
            "{uri}"
        );
        let html = body_text(response).await;
        assert!(html.contains(content::NOT_FOUND_LABEL), "{uri}");
        assert!(
            html.contains("<meta name=\"robots\" content=\"noindex,nofollow\">"),
            "{uri}"
        );
        assert!(!html.contains("rel=\"canonical\""), "{uri}");
        for civic in content::CIVIC_PAGES {
            assert!(
                html.contains(&format!("href=\"{}\"", civic.path)),
                "{uri} does not list {}",
                civic.path
            );
        }
        assert!(!html.contains("<script"), "{uri}");
    }
}

#[tokio::test]
async fn the_rollback_flags_unmount_only_their_own_route() {
    // (flag, path, neighbour that must stay mounted)
    type RollbackCase = (fn(&mut RouteFlags), &'static str, &'static str);
    let cases: [RollbackCase; 10] = [
        (|f| f.root = false, "/", content::LOGIN_PATH),
        (
            |f| f.login = false,
            content::LOGIN_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.overview = false,
            content::OVERVIEW_PATH,
            content::CONSTITUTION_PATH,
        ),
        (
            |f| f.constitution = false,
            content::CONSTITUTION_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.moderation = false,
            content::MODERATION_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.journal = false,
            content::JOURNAL_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.proposals = false,
            content::PROPOSALS_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.sortition = false,
            content::SORTITION_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.treasury = false,
            content::TREASURY_PATH,
            content::OVERVIEW_PATH,
        ),
        (
            |f| f.circles = false,
            content::CIRCLES_PATH,
            content::OVERVIEW_PATH,
        ),
    ];
    for (disable, unmounted, mounted) in cases {
        let mut flags = RouteFlags::all();
        disable(&mut flags);
        let app = app_with(flags).with_state(state());
        assert_eq!(
            get(&app, unmounted).await.status(),
            StatusCode::NOT_FOUND,
            "{unmounted} must be unmounted"
        );
        assert_ne!(
            get(&app, mounted).await.status(),
            StatusCode::NOT_FOUND,
            "{mounted} must stay mounted when {unmounted} is rolled back"
        );
    }
}
