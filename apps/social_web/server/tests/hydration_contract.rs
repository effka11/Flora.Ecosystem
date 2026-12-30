//! Hydration contract: the served `<body>` is exactly the Leptos hydration
//! body, so `hydrate_body` adopts the server-rendered nodes.
//!
//! This is the CI mismatch gate for P5-3. The Leptos hydration cursor needs the
//! `<!>` anchors SSR emits for dynamic regions, so the body has one renderer;
//! this test fails if the server ever re-introduces a second body renderer.
//! A browser E2E run adds the real engine matrix.

use flora_shell::render::{render_document_with_body, stylesheet};
use social_web_view::content::{self, ErrorKind, PageData, Route, Theme};
use social_web_view::hydration;
use social_web_view::i18n::Locale;

fn data(route: Route, locale: Locale) -> PageData {
    PageData {
        route,
        locale,
        origin: "https://social.flora-s.net".to_string(),
        theme: Theme::Dark,
        login: None,
        account: None,
        settings: None,
        compose: None,
        notifications: None,
    }
}

fn ssr_document(data: &PageData) -> String {
    let content = content::resolve(data).expect("content");
    let hydration = hydration::attributes(data).expect("hydration");
    let page = social_web_server::view::page(&content).expect("page");
    let body = social_web_server::view::body(&content, &hydration);
    render_document_with_body(&page, &body, "0123456789abcdef", &stylesheet()).expect("html")
}

fn ssr_body(data: &PageData) -> String {
    ssr_document(data)
        .split("<body>")
        .nth(1)
        .and_then(|rest| rest.split("</body>").next())
        .expect("body")
        .to_string()
}

fn hydration_body(data: &PageData) -> String {
    let content = content::resolve(data).expect("content");
    let hydration = hydration::attributes(data).expect("hydration");
    social_web_view::leptos_view::body_html(content, hydration)
}

fn served_main_inner(data: &PageData) -> String {
    let body = ssr_body(data);
    let start = body.find("<main").expect("main tag");
    let open_end = start + body[start..].find('>').expect("main tag end") + 1;
    let end = body.rfind("</main>").expect("main close");
    body[open_end..end].to_string()
}

fn router_main_inner(data: &PageData) -> String {
    let content = content::resolve(data).expect("content");
    social_web_view::leptos_view::main_body_html(content)
}

#[test]
fn served_body_is_the_hydration_body() {
    let cases = [
        (data(Route::Feed { page: 1 }, Locale::En), "feed page 1 en"),
        (data(Route::Feed { page: 2 }, Locale::En), "feed page 2 en"),
        (
            data(
                Route::Profile {
                    username: "alice".to_string(),
                },
                Locale::En,
            ),
            "profile alice en",
        ),
        (
            data(
                Route::People {
                    query: Some("ali".to_string()),
                },
                Locale::En,
            ),
            "people query en",
        ),
        (data(Route::Rules, Locale::Ar), "rules ar"),
        (
            data(
                Route::Error {
                    kind: ErrorKind::InvalidPage,
                },
                Locale::Ru,
            ),
            "error ru",
        ),
    ];
    for (case, label) in cases {
        assert_eq!(ssr_body(&case), hydration_body(&case), "{label}");
    }
}

#[test]
fn served_main_is_the_router_hydration_root() {
    // The client router swaps `<main>` and hydrates `main_body` against the
    // fetched document; the served main must be exactly that view for every
    // route, including localized error pages.
    for (case, label) in [
        (data(Route::Feed { page: 1 }, Locale::En), "feed page 1 en"),
        (data(Route::Feed { page: 2 }, Locale::Ru), "feed page 2 ru"),
        (
            data(
                Route::Profile {
                    username: "alice".to_string(),
                },
                Locale::En,
            ),
            "profile alice en",
        ),
        (data(Route::People { query: None }, Locale::Ru), "people ru"),
        (data(Route::Rules, Locale::Ar), "rules ar"),
        (
            data(
                Route::Error {
                    kind: ErrorKind::InvalidPage,
                },
                Locale::Ru,
            ),
            "error ru",
        ),
    ] {
        assert_eq!(
            served_main_inner(&case),
            router_main_inner(&case),
            "{label}"
        );
    }
}

#[test]
fn body_carries_leptos_hydration_anchors() {
    // A hand-written body has no `<!>` anchors and traps the cursor in
    // release; keeping the assertion here makes that regression loud in CI.
    let feed = ssr_body(&data(Route::Feed { page: 1 }, Locale::En));
    assert!(
        feed.contains("<!>"),
        "feed body must carry the Leptos dynamic-region anchors"
    );
    assert!(
        feed.starts_with("<header"),
        "the hydration cursor starts at the first element"
    );
    assert!(!feed.starts_with('\n'));
}

#[test]
fn ssr_ids_are_unique_per_page() {
    for (case, label) in [
        (data(Route::Feed { page: 1 }, Locale::En), "feed"),
        (
            data(
                Route::Profile {
                    username: "alice".to_string(),
                },
                Locale::En,
            ),
            "profile",
        ),
        (data(Route::People { query: None }, Locale::Ru), "people"),
        (data(Route::Rules, Locale::Ar), "rules"),
    ] {
        let html = ssr_body(&case);
        let mut ids = Vec::new();
        let mut rest = html.as_str();
        while let Some(start) = rest.find("data-flora-id=\"") {
            let after = &rest[start + "data-flora-id=\"".len()..];
            let Some(end) = after.find('"') else { break };
            ids.push(after[..end].to_string());
            rest = &after[end..];
        }
        assert!(!ids.is_empty(), "{label}: no hydration ids");
        let unique: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(
            unique.len(),
            ids.len(),
            "{label}: duplicate data-flora-id values: {ids:?}"
        );
    }
}

#[test]
fn list_detail_back_navigation_is_crawlable_and_hydration_stable() {
    let feed = data(Route::Feed { page: 1 }, Locale::En);
    let profile = data(
        Route::Profile {
            username: "alice".to_string(),
        },
        Locale::En,
    );
    let back = data(Route::Feed { page: 1 }, Locale::En);

    let feed_html = ssr_body(&feed);
    assert!(feed_html.contains("href=\"/profile/alice\""));
    let profile_html = ssr_body(&profile);
    assert!(profile_html.contains("href=\"/feed\""));

    let feed_hydration = hydration_body(&feed);
    assert!(feed_hydration.contains("href=\"/profile/alice\""));
    let profile_hydration = hydration_body(&profile);
    assert!(profile_hydration.contains("href=\"/feed\""));

    let feed_id = hydration::main_node(&feed.route.key()).dom_attr();
    let profile_id = hydration::main_node(&profile.route.key()).dom_attr();
    assert!(feed_html.contains(&format!("data-flora-id=\"{feed_id}\"")));
    assert!(profile_html.contains(&format!("data-flora-id=\"{profile_id}\"")));
    assert_ne!(feed_id, profile_id);
    assert_eq!(
        hydration::signature(&feed).expect("feed signature"),
        hydration::signature(&back).expect("back signature"),
        "returning to the same route must reproduce the same hydration contract"
    );
}

#[test]
fn public_routes_carry_payload_but_no_snapshot_or_scripts() {
    for (case, label) in [
        (data(Route::Feed { page: 1 }, Locale::En), "feed"),
        (data(Route::Rules, Locale::Ru), "rules"),
        (
            data(
                Route::Profile {
                    username: "carol".to_string(),
                },
                Locale::Ar,
            ),
            "profile",
        ),
    ] {
        let html = ssr_body(&case);
        assert!(html.contains("data-flora-payload=\""), "{label}");
        assert!(html.contains("data-flora-view=\""), "{label}");
        assert!(!html.contains("__flora_snapshot"), "{label}");
        assert!(!html.contains("<script"), "{label}");
    }
}

#[test]
fn locale_theme_and_rtl_survive_hydration() {
    let rtl = data(Route::Rules, Locale::Ar);
    let content = content::resolve(&rtl).expect("content");
    assert_eq!(content.dir.as_str(), "rtl");
    let ssr = ssr_document(&rtl);
    assert!(ssr.contains("dir=\"rtl\""));
    assert!(ssr.contains("data-flora-theme=\"dark\""));
    assert!(ssr.contains("&quot;locale&quot;:&quot;ar&quot;"));

    let hydration = hydration_body(&rtl);
    assert!(hydration.contains("data-flora-theme=\"dark\""));
    assert!(hydration.contains("&quot;locale&quot;:&quot;ar&quot;"));
}
