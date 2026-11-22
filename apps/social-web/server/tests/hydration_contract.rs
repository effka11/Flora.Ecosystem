//! Hydration contract: the SSR body and the Leptos hydration body are the same
//! DOM tree, so `hydrate_body` can adopt the server-rendered nodes.
//!
//! This is the CI mismatch gate for P5-3. A browser E2E run (P5-4/G2) adds the
//! real engine matrix; here the two renderers consume the same content model,
//! and this test fails as soon as the token sequences diverge.

use flora_shell::render::{HtmlRenderer, stylesheet};
use render_contracts::ViewRenderer;
use social_web_view::content::{self, ErrorKind, PageData, Route, Theme};
use social_web_view::hydration;
use social_web_view::i18n::Locale;

fn data(route: Route, locale: Locale) -> PageData {
    PageData {
        route,
        locale,
        origin: "https://social.flora-s.net".to_string(),
        theme: Theme::Dark,
    }
}

fn ssr_document(data: &PageData) -> String {
    let content = content::resolve(data).expect("content");
    let hydration = hydration::attributes(data).expect("hydration");
    let page = social_web_server::view::page(&content, &hydration).expect("page");
    let mut renderer = HtmlRenderer::new("0123456789abcdef", stylesheet()).expect("renderer");
    renderer.render(&page).expect("html")
}

fn ssr_body(data: &PageData) -> String {
    ssr_document(data)
        .split("<body>\n")
        .nth(1)
        .and_then(|rest| rest.split("\n</body>").next())
        .expect("body")
        .to_string()
}

fn hydration_body(data: &PageData) -> String {
    let content = content::resolve(data).expect("content");
    let hydration = hydration::attributes(data).expect("hydration");
    social_web_view::leptos_view::body_html(content, hydration)
}

fn unescape(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn normalize_tag(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(name) = raw.strip_prefix('/') {
        return format!("</{}>", name.trim().to_ascii_lowercase());
    }
    if raw.starts_with('!') {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut index = 0;
    while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    let name = raw[..index].to_ascii_lowercase();
    let mut attrs = Vec::new();
    while index < bytes.len() {
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let attr_start = index;
        while index < bytes.len() && bytes[index] != b'=' && !bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        let attr_name = raw[attr_start..index].to_ascii_lowercase();
        if attr_name.is_empty() {
            break;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            attrs.push(attr_name);
            continue;
        }
        index += 1;
        let value = if index < bytes.len() && bytes[index] == b'"' {
            index += 1;
            let value_start = index;
            while index < bytes.len() && bytes[index] != b'"' {
                index += 1;
            }
            let value = unescape(&raw[value_start..index]);
            if index < bytes.len() {
                index += 1;
            }
            value
        } else {
            let value_start = index;
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            unescape(&raw[value_start..index])
        };
        attrs.push(format!("{attr_name}={value}"));
    }
    attrs.sort();
    if attrs.is_empty() {
        format!("<{name}>")
    } else {
        format!("<{} {}>", name, attrs.join(" "))
    }
}

fn push_text(tokens: &mut Vec<String>, text: &str) {
    let decoded = unescape(text);
    let collapsed = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if !collapsed.is_empty() {
        tokens.push(format!("#{collapsed}"));
    }
}

fn tokens(html: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        push_text(&mut tokens, &rest[..start]);
        let Some(offset) = rest[start..].find('>') else {
            break;
        };
        let end = start + offset;
        let tag = normalize_tag(&rest[start + 1..end]);
        // Leptos emits `<!>` placeholders for fragment/list tails; the
        // hydration cursor owns them, so the SSR contract ignores them.
        if !tag.starts_with('!') {
            tokens.push(tag);
        }
        rest = &rest[end + 1..];
    }
    push_text(&mut tokens, rest);
    tokens
}

fn assert_same_body(data: &PageData, label: &str) {
    let ssr = tokens(&ssr_body(data));
    let hydration = tokens(&hydration_body(data));
    if ssr == hydration {
        return;
    }
    let at = ssr
        .iter()
        .zip(hydration.iter())
        .position(|(left, right)| left != right)
        .unwrap_or_else(|| ssr.len().min(hydration.len()));
    panic!(
        "{label}: hydration body diverged at token {at}\nssr: {:?}\nhydration: {:?}\nssr context: {:?}\nhydration context: {:?}",
        ssr.get(at),
        hydration.get(at),
        ssr.get(at.saturating_sub(3)..(at + 3).min(ssr.len())),
        hydration.get(at.saturating_sub(3)..(at + 3).min(hydration.len())),
    );
}

#[test]
fn ssr_and_hydration_bodies_match() {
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
        assert_same_body(&case, label);
    }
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
