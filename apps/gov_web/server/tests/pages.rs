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

/// One HTML route of the Gov floor with its expected document head.
struct HtmlRoute {
    path: &'static str,
    title: String,
    h1: &'static str,
    description: &'static str,
    canonical: Option<String>,
    robots: &'static str,
    current_tab: Option<&'static str>,
}

/// Classes of the civic `<h1>`: the plain page title plus the generated box
/// class when the surface has an authored Gov layout.
fn civic_title_class(path: &str) -> String {
    match content::trellis_surface(path) {
        Some(surface) => format!("flora-page__title flora-trellis-gov-{surface}-title"),
        None => "flora-page__title".to_owned(),
    }
}

fn html_routes() -> Vec<HtmlRoute> {
    let mut routes: Vec<HtmlRoute> = content::CIVIC_PAGES
        .iter()
        .map(|page| HtmlRoute {
            path: page.path,
            title: page.title(),
            h1: page.label,
            description: page.description,
            canonical: Some(format!("https://gov.flora-s.net{}", page.path)),
            robots: "index,follow",
            current_tab: content::CIVIC_NAV
                .iter()
                .find(|nav| nav.path == page.path)
                .map(|nav| nav.path),
        })
        .collect();
    routes.push(HtmlRoute {
        path: content::LOGIN_PATH,
        title: content::document_title(content::LOGIN_LABEL),
        h1: content::LOGIN_LABEL,
        description: content::LOGIN_DESCRIPTION,
        canonical: None,
        robots: "noindex,nofollow",
        current_tab: None,
    });
    routes
}

fn between<'a>(html: &'a str, open: &str, close: &str) -> &'a str {
    let start = html.find(open).unwrap_or_else(|| panic!("missing {open}")) + open.len();
    let end = html[start..]
        .find(close)
        .unwrap_or_else(|| panic!("missing {close}"))
        + start;
    &html[start..end]
}

/// Names of the direct child elements of a fragment. The civic article holds
/// no void elements, so a depth counter over the tags is enough.
fn direct_tags(html: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut depth = 0_usize;
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[1..end];
        rest = &rest[end + 1..];
        if tag.starts_with('/') {
            depth = depth.saturating_sub(1);
            continue;
        }
        let name = tag
            .split(|character: char| character.is_whitespace() || character == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if depth == 0 {
            tags.push(name);
        }
        depth += 1;
    }
    tags
}

/// Attribute value from a single rendered start tag.
fn attr_value<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let marker = format!(" {name}=\"");
    let start = tag.find(&marker)? + marker.len();
    let end = tag[start..].find('"')? + start;
    Some(&tag[start..end])
}

/// Every `<tag ...>` start tag in the document.
fn start_tags<'a>(html: &'a str, tag: &str) -> Vec<&'a str> {
    let mut tags = Vec::new();
    let mut rest = html;
    while let Some(index) = find_start_tag(rest, tag) {
        let after = &rest[index..];
        let Some(end) = after.find('>') else { break };
        tags.push(&after[..=end]);
        rest = &after[end + 1..];
    }
    tags
}

/// Offset of the next `<tag` that is the start of a tag and not a prefix of a
/// longer name (`<a` must not match `<article`).
fn find_start_tag(html: &str, tag: &str) -> Option<usize> {
    let open = format!("<{tag}");
    let mut offset = 0;
    while let Some(index) = html[offset..].find(&open) {
        let at = offset + index;
        let boundary = html[at + open.len()..].chars().next();
        if matches!(boundary, Some('>') | Some(' ') | Some('\t') | Some('\n')) {
            return Some(at);
        }
        offset = at + open.len();
    }
    None
}

/// Visible text of every `<tag ...>...</tag>` pair, markup stripped.
fn inner_texts(html: &str, tag: &str) -> Vec<String> {
    let close = format!("</{tag}>");
    let mut texts = Vec::new();
    let mut rest = html;
    while let Some(index) = find_start_tag(rest, tag) {
        let after_open = &rest[index..];
        let Some(start) = after_open.find('>') else {
            break;
        };
        let after = &after_open[start + 1..];
        let Some(end) = after.find(&close) else { break };
        let fragment = &after[..end];
        let mut text = String::new();
        let mut in_tag = false;
        for ch in fragment.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => text.push(ch),
                _ => {}
            }
        }
        texts.push(text.trim().to_string());
        rest = &after[end + close.len()..];
    }
    texts
}

/// Handlers a no-JS document must never carry: they would intercept keys and
/// composition events before the browser's native IME handling.
const KEY_HANDLERS: [&str; 9] = [
    " onkeydown=",
    " onkeyup=",
    " onkeypress=",
    " oninput=",
    " onbeforeinput=",
    " oncompositionstart=",
    " oncompositionend=",
    " oncompositionupdate=",
    " onpaste=",
];

fn assert_no_script_surface(uri: &str, html: &str) {
    assert!(!html.contains("<script"), "{uri} carries a script");
    assert!(
        !html.contains("data-flora-payload"),
        "{uri} carries a hydration payload"
    );
    assert!(
        !html.contains("contenteditable"),
        "{uri} carries a scripted editor surface"
    );
    for handler in KEY_HANDLERS {
        assert!(
            !html.contains(handler),
            "{uri} intercepts input through {handler}"
        );
    }
}

/// Per-route a11y and SEO contract of a Gov document.
fn assert_document_contract(route: &HtmlRoute, html: &str) {
    let uri = route.path;
    assert!(html.starts_with("<!DOCTYPE html>"), "{uri}");
    assert!(html.contains("<html lang=\"ru\" dir=\"ltr\">"), "{uri}");

    assert_eq!(html.matches("<title>").count(), 1, "{uri}");
    assert_eq!(between(html, "<title>", "</title>"), route.title, "{uri}");
    assert!(
        !route.title.trim().is_empty() && route.title.contains(content::TITLE_SEPARATOR),
        "{uri} title keeps the Gov separator"
    );

    assert!(
        html.contains("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"),
        "{uri} viewport"
    );
    assert!(
        html.contains(&format!(
            "<meta name=\"description\" content=\"{}\">",
            route.description
        )),
        "{uri} description"
    );
    assert!(
        html.contains(&format!(
            "<meta name=\"robots\" content=\"{}\">",
            route.robots
        )),
        "{uri} robots"
    );
    assert!(
        html.contains(&format!(
            "<meta property=\"og:title\" content=\"{}\">",
            route.title
        )),
        "{uri} og:title"
    );
    assert!(
        html.contains(&format!(
            "<meta property=\"og:description\" content=\"{}\">",
            route.description
        )),
        "{uri} og:description"
    );
    match &route.canonical {
        Some(canonical) => {
            assert!(
                html.contains(&format!("<link rel=\"canonical\" href=\"{canonical}\">")),
                "{uri} canonical"
            );
            assert!(
                html.contains(&format!(
                    "<meta property=\"og:url\" content=\"{canonical}\">"
                )),
                "{uri} og:url"
            );
        }
        None => assert!(
            !html.contains("rel=\"canonical\""),
            "{uri} is not canonical"
        ),
    }

    assert_eq!(html.matches("<h1").count(), 1, "{uri} has one <h1>");
    assert_eq!(inner_texts(html, "h1")[0], route.h1, "{uri} <h1> text");
    if route.path == content::LOGIN_PATH {
        // The auth screen has no civic chrome (Next.js source parity): the
        // responsive form is the document, framed by main and footer only.
        assert_eq!(html.matches("<header ").count(), 0, "{uri} has no banner");
        assert_eq!(html.matches("<nav ").count(), 0, "{uri} has no navigation");
        assert_eq!(html.matches("<main ").count(), 1, "{uri} has one <main>");
        assert_eq!(
            html.matches("<footer ").count(),
            1,
            "{uri} has one <footer>"
        );
    } else {
        for landmark in ["header", "nav", "main", "footer"] {
            assert_eq!(
                html.matches(&format!("<{landmark} ")).count(),
                1,
                "{uri} has one <{landmark}> landmark"
            );
        }
        assert!(
            html.contains(&format!("<nav aria-label=\"{}\">", content::NAV_LABEL)),
            "{uri} navigation has an accessible name"
        );
    }
    let main_class = if route.path == content::LOGIN_PATH {
        "flora-page flora-trellis-gov-login".to_owned()
    } else {
        match content::trellis_surface(route.path) {
            Some(surface) => {
                format!("flora-page flora-trellis-gov-{surface} flora-trellis-gov-civic")
            }
            None => "flora-page".to_owned(),
        }
    };
    assert!(
        html.contains(&format!(
            "<main class=\"{main_class}\" id=\"{}\" tabindex=\"-1\">",
            content::MAIN_ID
        )),
        "{uri} main is the skip target"
    );

    let skip = format!(
        "<a class=\"flora-skip-link\" href=\"#{}\">{}</a>",
        content::MAIN_ID,
        content::SKIP_LABEL
    );
    assert!(html.contains(&skip), "{uri} skip link");
    let skip_at = html.find(&skip).expect("skip link");
    if route.path != content::LOGIN_PATH {
        assert!(
            skip_at < html.find("<header ").expect("header"),
            "{uri} skip link comes before the banner"
        );
    }
    assert!(
        skip_at < html.find("<main ").expect("main"),
        "{uri} skip link comes before the skip target"
    );
    assert!(
        html.find("<main ").expect("main") < html.find("<footer ").expect("footer"),
        "{uri} footer closes the reading order"
    );
    assert_eq!(
        html.matches("tabindex").count(),
        1,
        "{uri} tabindex appears only on <main>"
    );
    assert!(!html.contains("autofocus"), "{uri} has no autofocus");

    match route.current_tab {
        Some(tab) => {
            assert_eq!(
                html.matches(&format!("href=\"{tab}\" aria-current=\"page\">"))
                    .count(),
                1,
                "{uri}"
            );
            assert!(
                html.contains(&format!("href=\"{tab}\" aria-current=\"page\">")),
                "{uri} marks the current tab"
            );
            for nav in content::CIVIC_NAV {
                if nav.path != tab {
                    assert!(
                        !html.contains(&format!("href=\"{}\" aria-current=\"page\">", nav.path)),
                        "{uri} marks only one tab"
                    );
                }
            }
        }
        None => assert!(
            !html.contains("aria-current=\"page\">"),
            "{uri} has no current tab"
        ),
    }

    assert_no_script_surface(uri, html);
}

#[tokio::test]
async fn every_html_route_has_one_h1_landmarks_and_a_skip_target() {
    let app = router();
    let routes = html_routes();
    assert_eq!(routes.len(), 9, "eight civic pages plus /login");
    for route in &routes {
        let response = get(&app, route.path).await;
        assert_eq!(response.status(), StatusCode::OK, "{}", route.path);
        let html = body_text(response).await;
        assert_document_contract(route, &html);
    }
}

#[tokio::test]
async fn document_titles_are_unique_across_the_floor() {
    let app = router();
    let mut titles = Vec::new();
    for route in html_routes() {
        let html = body_text(get(&app, route.path).await).await;
        titles.push(between(&html, "<title>", "</title>").to_string());
    }
    let not_found = body_text(get(&app, "/no-such-page").await).await;
    titles.push(between(&not_found, "<title>", "</title>").to_string());
    assert_eq!(titles.len(), 10, "nine documents plus the civic 404");
    let mut unique = titles.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), titles.len(), "duplicate titles: {titles:?}");
    assert!(
        !titles.iter().any(|title| title.contains('\u{2014}')),
        "the long dash is not the Gov title separator"
    );
}

#[tokio::test]
async fn every_document_has_named_links_and_buttons() {
    let app = router();
    for route in html_routes() {
        let html = body_text(get(&app, route.path).await).await;
        for text in inner_texts(&html, "a") {
            assert!(!text.is_empty(), "{} has an empty link", route.path);
        }
        for text in inner_texts(&html, "button") {
            assert!(!text.is_empty(), "{} has an empty button", route.path);
        }
        let minimum_links = if route.path == content::LOGIN_PATH {
            1
        } else {
            4
        };
        assert!(
            inner_texts(&html, "a").len() >= minimum_links,
            "{} keeps its skip and content links",
            route.path
        );
    }
    let not_found = body_text(get(&app, "/no-such-page").await).await;
    for text in inner_texts(&not_found, "a") {
        assert!(!text.is_empty(), "the 404 has an empty link");
    }
}

#[tokio::test]
async fn the_no_js_document_carries_every_civic_text_and_labelled_field() {
    let app = router();
    for page in content::CIVIC_PAGES {
        let html = body_text(get(&app, page.path).await).await;
        for text in block_texts(page) {
            assert!(
                html.contains(text),
                "{} is missing its SSR text: {text}",
                page.path
            );
        }
        for tab in content::CIVIC_NAV {
            assert!(
                html.contains(&format!("href=\"{}\"", tab.path)),
                "{} is missing the {} tab",
                page.path,
                tab.path
            );
        }
    }

    let login = body_text(get(&app, content::LOGIN_PATH).await).await;
    for id in ["login-identifier", "login-password"] {
        assert!(
            login.contains(&format!("<label for=\"{id}\">")),
            "the login field {id} has a label"
        );
        assert!(
            start_tags(&login, "input")
                .iter()
                .any(|tag| attr_value(tag, "id") == Some(id)),
            "the label for {id} targets a rendered input"
        );
    }
    let labels: Vec<&str> = start_tags(&login, "label")
        .iter()
        .filter_map(|tag| attr_value(tag, "for"))
        .collect();
    let inputs: Vec<&str> = start_tags(&login, "input")
        .iter()
        .filter(|tag| attr_value(tag, "type") != Some("hidden"))
        .filter_map(|tag| attr_value(tag, "id"))
        .collect();
    assert_eq!(
        labels, inputs,
        "every visible input is labelled and every label targets an input"
    );
    assert!(
        login.contains("<form class=\"flora-ui-form\" method=\"post\" action=\"/login\""),
        "the no-JS form posts to its own route"
    );
    assert!(
        login.contains("enctype=\"application/x-www-form-urlencoded\""),
        "a browser can submit the form without script"
    );
    assert!(
        login.contains("<input type=\"text\" id=\"login-identifier\" name=\"identifier\""),
        "free text uses a native input"
    );
    assert!(
        login.contains("<input type=\"password\" id=\"login-password\" name=\"password\""),
        "the password uses a native input"
    );
}

#[tokio::test]
async fn the_entry_route_is_a_redirect_and_not_a_document() {
    let response = get(&router(), content::ENTRY_PATH).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(header_value(&response, "location"), content::LOGIN_PATH);
    assert!(
        header_value(&response, "content-type").is_empty(),
        "the entry route renders no document"
    );
    let html = body_text(response).await;
    assert!(html.is_empty(), "the entry redirect carries no body");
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
    assert!(
        html.contains(
            "<h1 class=\"flora-page__title flora-trellis-gov-overview-title\">Обзор</h1>"
        )
    );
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
    for (index, heading) in [
        (2, "Жёсткие права"),
        (4, "Не-полномочия"),
        (7, "Идентичность"),
        (9, "Право на форк"),
    ] {
        assert!(
            html.contains(&format!(
                "<h2 class=\"flora-trellis-gov-constitution-block{index}\">{heading}</h2>"
            )),
            "missing block heading: {heading}"
        );
    }
    assert_eq!(html.matches("<li>").count(), 2, "two nav items");
    assert_eq!(
        html.matches("class=\"flora-trellis-gov-constitution-block3_item\"")
            .count(),
        7,
        "seven hard rights"
    );
    assert_eq!(
        html.matches("class=\"flora-trellis-gov-constitution-block6_item\"")
            .count(),
        8,
        "eight no-powers"
    );
    assert_eq!(
        html.matches("<ul class=\"flora-trellis-gov-constitution-block3\">")
            .count(),
        1,
        "hard rights"
    );
    assert_eq!(
        html.matches("<ol class=\"flora-trellis-gov-constitution-block6\">")
            .count(),
        1,
        "no-powers"
    );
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
                "<h1 class=\"{}\">{}</h1>",
                civic_title_class(page.path),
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
async fn civic_trellis_pages_carry_their_scope_and_block_classes_in_order() {
    let app = router();
    for (page, surface) in [
        (&content::OVERVIEW, "overview"),
        (&content::JOURNAL, "journal"),
        (&content::PROPOSALS, "proposals"),
        (&content::SORTITION, "sortition"),
        (&content::TREASURY, "treasury"),
        (&content::CIRCLES, "circles"),
        (&content::MODERATION, "moderation"),
    ] {
        let html = body_text(get(&app, page.path).await).await;
        assert!(
            html.contains(&format!(
                "<main class=\"flora-page flora-trellis-gov-{surface} flora-trellis-gov-civic\" id=\"{}\" tabindex=\"-1\">",
                content::MAIN_ID
            )),
            "{}: main carries the civic scope",
            page.path
        );
        assert!(
            html.contains(&format!(
                "<article class=\"flora-trellis-gov-{surface}-content\">"
            )),
            "{}: the article is the content box",
            page.path
        );
        assert!(
            html.contains(&format!(
                "<h1 class=\"flora-page__title flora-trellis-gov-{surface}-title\">{}</h1>",
                page.label
            )),
            "{}: the H1 is the title box",
            page.path
        );
        let mut previous = html
            .find(&format!("flora-trellis-gov-{surface}-title"))
            .expect("title box");
        for index in 1..=page.blocks.len() {
            let class = format!("class=\"flora-trellis-gov-{surface}-block{index}\"");
            let at = html
                .find(&class)
                .unwrap_or_else(|| panic!("{}: missing {class}", page.path));
            assert!(
                previous < at,
                "{}: block classes follow the reading order",
                page.path
            );
            previous = at;
        }
    }

    let constitution = body_text(get(&app, content::CONSTITUTION_PATH).await).await;
    assert!(
        constitution.contains(&format!(
            "<main class=\"flora-page flora-trellis-gov-constitution flora-trellis-gov-civic\" id=\"{}\" tabindex=\"-1\">",
            content::MAIN_ID
        )),
        "constitution: main carries the civic scope"
    );
    assert!(
        constitution.contains(&format!(
            "<h1 class=\"flora-page__title flora-trellis-gov-constitution-title\">{}</h1>",
            content::CONSTITUTION.label
        )),
        "constitution: the H1 is the title box"
    );
    assert!(
        !constitution.contains("flora-trellis-gov-constitution-scroll"),
        "constitution: the article declares no scroll wrapper"
    );
    let article = between(
        &constitution,
        "<article class=\"flora-trellis-gov-constitution-content\">",
        "</article>",
    );
    assert_eq!(
        direct_tags(article),
        ["h1", "p", "h2", "ul", "h2", "p", "ol", "h2", "p", "h2", "p"],
        "constitution: the title and exactly ten block children sit on the article grid in reading order"
    );
    for index in 1..=content::CONSTITUTION.blocks.len() {
        assert!(
            article.contains(&format!("flora-trellis-gov-constitution-block{index}\"")),
            "constitution: missing direct block box {index}"
        );
    }

    let login = body_text(get(&app, content::LOGIN_PATH).await).await;
    assert!(
        !between(&login, "<body>", "</body>").contains("flora-trellis-gov-civic"),
        "the auth screen is not a civic trellis page"
    );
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
